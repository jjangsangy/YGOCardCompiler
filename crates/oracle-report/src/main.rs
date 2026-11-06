use clap::Parser;
use oracle_report::{
    evaluate_corpus_oracle_report, filter_card_records, load_cached_cdb_oracle,
    render_card_slices_markdown, render_cluster_markdown, render_summary_markdown,
    render_updated_watermarks_rust, write_html_dashboard, ReportCliArgs,
};
use ygo_psct_core::db::CardIndex;

fn main() {
    let mut args = ReportCliArgs::parse();
    let has_slice_filters = args.has_slice_filters();
    if !args.summary
        && !args.cluster
        && !args.print_updated_watermarks
        && args.html_path.is_none()
        && !has_slice_filters
    {
        args.summary = true;
    }

    let index = CardIndex::try_cached_full_corpus_index()
        .expect("Failed to load web/public/data/cards-index.bin");
    let cdb_oracle = load_cached_cdb_oracle();
    let report = evaluate_corpus_oracle_report(index, cdb_oracle, &args.eval_options());

    if args.print_updated_watermarks {
        print!("{}", render_updated_watermarks_rust(&report));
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
