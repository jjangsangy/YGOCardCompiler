use clap::Parser;
use oracle_report::{
    evaluate_corpus_oracle_report, evaluate_lua_zone_oracle_report, filter_card_records,
    load_cached_cdb_oracle, render_card_slices_markdown, render_cluster_markdown,
    render_lua_zone_slices_markdown, render_lua_zone_summary_markdown, render_summary_markdown,
    render_updated_lua_zone_watermarks_rust, render_updated_watermarks_rust, write_html_dashboard,
    write_lua_zone_html_dashboard, ReportCliArgs,
};
use ygo_psct_core::db::CardIndex;

fn main() {
    let mut args = ReportCliArgs::parse();
    let index = CardIndex::try_cached_full_corpus_index()
        .expect("Failed to load web/public/data/cards-index.bin");

    if args.is_lua_zone_mode() {
        let scripts_dir = args.resolved_lua_scripts_dir();
        if !scripts_dir.join("official").exists() {
            eprintln!(
                "Lua scripts directory not found at {}. Clone ProjectIgnis/CardScripts to data/card-scripts or pass --lua-dir <PATH>.",
                scripts_dir.display()
            );
            std::process::exit(1);
        }
        let lua_report = evaluate_lua_zone_oracle_report(index, &scripts_dir, &args.eval_options());

        if args.print_updated_watermarks {
            print!("{}", render_updated_lua_zone_watermarks_rust(&lua_report));
            return;
        }

        let print_summary =
            args.summary || (args.lua_dim_filter.is_none() && args.html_path.is_none());
        if print_summary {
            print!("{}", render_lua_zone_summary_markdown(&lua_report));
        }

        if let Some(dim) = args.lua_dim_filter {
            if args.html_path.is_none() {
                if print_summary {
                    println!();
                }
                print!(
                    "{}",
                    render_lua_zone_slices_markdown(&lua_report, dim, args.limit)
                );
            }
        }

        if let Some(ref html_path) = args.html_path {
            write_lua_zone_html_dashboard(&lua_report, &args, html_path).unwrap_or_else(|err| {
                eprintln!(
                    "Failed to write Lua Zone HTML dashboard to {}: {err}",
                    html_path.display()
                );
                std::process::exit(1);
            });
            eprintln!(
                "Wrote self-contained Lua Zone & Controller HTML compliance report to {}",
                html_path.display()
            );
        }
        return;
    }

    let has_slice_filters = args.has_slice_filters();
    if !args.summary
        && !args.cluster
        && !args.print_updated_watermarks
        && args.html_path.is_none()
        && !has_slice_filters
    {
        args.summary = true;
    }

    let cdb_oracle = load_cached_cdb_oracle();
    let report = evaluate_corpus_oracle_report(index, cdb_oracle, &args.eval_options());

    if args.print_updated_watermarks {
        print!("{}", render_updated_watermarks_rust(&report));
        let scripts_dir = args.resolved_lua_scripts_dir();
        if scripts_dir.join("official").exists() {
            let lua_report =
                evaluate_lua_zone_oracle_report(index, &scripts_dir, &args.eval_options());
            println!();
            print!("{}", render_updated_lua_zone_watermarks_rust(&lua_report));
        }
        return;
    }

    if args.summary {
        print!("{}", render_summary_markdown(&report, args.all_bits));
    }

    if args.cluster {
        if args.summary {
            println!();
        }
        print!(
            "{}",
            render_cluster_markdown(&report, args.pass_filter, args.bit_filter, args.gap_filter)
        );
    }

    let should_print_slices = !args.cluster && args.html_path.is_none() && args.has_slice_filters();
    if should_print_slices {
        if args.summary {
            println!();
        }
        let matching = filter_card_records(&report, &args);
        print!(
            "{}",
            render_card_slices_markdown(&matching, args.limit, args.include_uncorroborated)
        );
    }

    if let Some(ref html_path) = args.html_path {
        write_html_dashboard(&report, &args, html_path).unwrap_or_else(|err| {
            eprintln!(
                "Failed to write HTML dashboard to {}: {err}",
                html_path.display()
            );
            std::process::exit(1);
        });
        eprintln!(
            "Wrote self-contained HTML compliance report to {}",
            html_path.display()
        );
    }
}
