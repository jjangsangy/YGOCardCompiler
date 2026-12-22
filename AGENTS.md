# Agent Instructions

This project uses **bd** (beads) for issue tracking. Run `bd prime` for full workflow context.

> **Architecture in one line:** Issues live in a local Dolt database
> (`.beads/dolt/`); cross-machine sync uses `bd dolt push/pull` (a
> git-compatible protocol), stored under `refs/dolt/data` on your git
> remote — separate from `refs/heads/*` where your code lives.
> `.beads/issues.jsonl` is a passive export, not the wire protocol.
>
> See [sync-concepts](https://github.com/gastownhall/beads/blob/main/docs/core-concepts/sync-concepts.md)
> for the one-screen overview and anti-patterns (don't treat JSONL as the
> source of truth; don't `bd import` during normal operation; don't
> reach for third-party Dolt hosting before trying the default).

## Quick Reference

```bash
bd ready              # Find available work
bd show <id>          # View issue details
bd update <id> --claim  # Claim work atomically
bd close <id>         # Complete work
bd dolt push          # Push beads data to remote
```

### Mandatory Beads Ticket Authoring Rule (`--body-file` Only)

- **FORBIDDEN — Inline Terminal Ticket Descriptions (`-d` / `--description`)**: Never write or update Beads ticket descriptions inline in shell commands (e.g., `bd create ... -d '...'` or `bd update ... -d '...'`). Inline shell strings cause quoting/escaping corruption, truncate or mangle code snippets and Markdown, and produce shallow, low-detail tickets.
- **REQUIRED — Write Markdown to a Gitignored Directory + Pass `--body-file`**: Always author the full, comprehensive ticket specification as a Markdown file inside a gitignored directory (such as `target/beads-tickets/<slug>.md`) using `write_file`, and then pass that file to `bd` via `--body-file`:
  ```bash
  bd create "Ticket Title" -t feature -p 1 --body-file target/beads-tickets/ticket-1.md
  bd update <id> --body-file target/beads-tickets/ticket-1.md
  ```
- Similarly, when attaching separate design specs, write them to `target/beads-tickets/` and pass `--design-file`.
- When reading large tickets, avoid letting `bd show` truncate output in stdout; export to a Markdown file in `target/beads-tickets/` (`bd show <id> --no-color > target/beads-tickets/<id>.md`) and read the entire file paged via `read_file`.

## Non-Interactive Shell Commands

**ALWAYS use non-interactive flags** with file operations to avoid hanging on confirmation prompts.

Shell commands like `cp`, `mv`, and `rm` may be aliased to include `-i` (interactive) mode on some systems, causing the agent to hang indefinitely waiting for y/n input.

**Use these forms instead:**
```bash
# Force overwrite without prompting
cp -f source dest           # NOT: cp source dest
mv -f source dest           # NOT: mv source dest
rm -f file                  # NOT: rm file

# For recursive operations
rm -rf directory            # NOT: rm -r directory
cp -rf source dest          # NOT: cp -r source dest
```

**Other commands that may prompt:**
- `scp` - use `-o BatchMode=yes` for non-interactive
- `ssh` - use `-o BatchMode=yes` to fail instead of prompting
- `apt-get` - use `-y` flag
- `brew` - use `HOMEBREW_NO_AUTO_UPDATE=1` env var

**Forbidden Shell Heredoc File Writes (`cat <<EOF`)**:
- **Never use `cat <<'EOF' > ...` or `cat <<EOF > ...` heredoc patterns** in terminal commands to create or overwrite files (e.g., `cat <<'EOF' > Cargo.toml`). Always use dedicated file tools (`write_file`, `edit_file`, `create_directory`) instead of shell heredoc redirection.

## Context Hygiene: Be Careful With Large Files & Command Output

- **Match extraction effort to output size (don't reflexively `tail`/`head`/`grep`)**: Tool output is capped at about 16k, but that does NOT mean every command or file should be truncated through `tail`, `head`, `sed`, or `rg`. If the output or file is small—e.g. a 10-line command result, a ~100-line Beads ticket, or a relevant source/CSS/config section—read it in full. Populating context with the complete small output/file is usually what lets you actually get the job done and avoids missing important details. Reserve truncation/piping for genuinely large output (hundreds of lines/kilobytes, generated/binary assets, full logs/reports). Avoid `cat`, `sed -n '1,$p'`, or similar on large files; when output might be huge, bound it first.
- **Use `rg`/`grep` only when surrounding context is irrelevant**: Use `rg`/`grep` to locate a specific symbol, string, error message, or line range inside a large file when you only need the match and nearby lines. Do NOT grep/sed-chop a small file, or a section whose surrounding context matters, just to save tokens. When context is relevant to the task, read the whole file (if small) or the complete relevant section (e.g. the whole function/component/section—not just the matched line and two neighbors). The distinction: search for a needle in a haystack; read the haystack when the haystack is small or the surrounding context is needed to understand it.
- **Large files may be read only when genuinely necessary**: Avoid loading huge source, generated, vendored, or binary artifacts into context by default. Known huge files include `web/styles.css` (~478 KB), `web/index.html` (~62 KB), `web/src/storage-cache.ts` (~4,287 lines), `web/src/main.ts` (~1,602 lines), `web/src/art-pointer.ts` (~1,382 lines), `web/src/pkg/*` (generated wasm-bindgen/WASM), `web/public/data/*`, `web/dist/*`, `data/*`, large Cargo artifacts under `target/`, `Cargo.lock`, `web/bun.lock`, minified bundles, and large logs/reports. Reading an entire file is permitted when you truly need the full context, but understand the context and output limits and prefer targeted access.
- **Size and locate first**: When you do not know whether a file is small or huge, use `ls -lh` / `wc -l` / `rg -c` to gauge size, then read it in full if small or use `rg`/line ranges if large to locate the exact symbols or line ranges you need.
- **Navigate with outlines and bounded reads**: When `read_file` returns a file outline for a large file, use it and read only the targeted `start_line`/`end_line` ranges; do not retry without line bounds. Use `read_file` with line ranges when only specific areas matter; for small files, read the complete file.
- **Bound command output only when it is actually large**: When output is genuinely large, prefer `head_lines`/`tail_lines`, `rg -n ... | head`, `--limit <N>`, `--summary`, or nextest fail-only flags. For large Beads tickets and reports, export to a gitignored file (`target/beads-tickets/<id>.md`) and read relevant sections; for small tickets (~100 lines), read the full file rather than `sed`/`rg`-chopping it.
- **Never dump generated or binary assets**: Do not print `cards-index.bin`, `popularity.bin`, `manifest.json`, `.pack` files, `.wasm`, `.zst`, HTML reports, or screenshots as text. Inspect metadata/headers/selected byte ranges only if strictly necessary.
- **Distinguish vendor/build trees from scratch space**: Avoid casually traversing vendor/build trees (`web/node_modules/`, `web/dist/`, `web/src/pkg/`). `target/` is intentionally used as a gitignored scratch disk for uncommitted work (reports, tickets, visual checks, backups, build artifacts), so target specific paths inside it rather than scanning or dumping its huge Cargo artifacts.

## Language Understanding & Forbidden Brittle `contains` Patterns

- **Never Write Brittle Keyword-Presence (`contains`) Heuristics**: Code in both `crates/` and `tests/` must **never** use `.contains(...)` / `!lower.contains(...)` chains—or any pattern in the same category (unanchored keyword-bag checks, substring exclusion sieves over sentences/clauses, or scanning a whole sentence for a word and hoping it carries a specific role)—to infer meaning, clause roles, or domain constraints.
- **Text Matching vs. Language Understanding**: Text matching in general is *not* forbidden (for example, lexing bounded tokens at a cursor, matching exact syntax delimiters, or user text-search filtering). What is strictly forbidden is treating language as a flat bag of substrings and hoping that the presence or absence of certain keywords somewhere inside a sentence means a specific thing. Natural language and PSCT are nuanced: meaning depends on syntactic structure, clause boundaries, verb-argument attachment, negation, modifiers, and scope. Always model and test language through structured lexing, grammatical relationships, and AST representations rather than keyword-presence assumptions.

## Card Corpus Scope: Modern PSCT Only (Do Not Spend Time on Pre-PSCT Cards)

- **Target `PsctCohort::ModernPsct` Only**: Do **not** spend time on pre-PSCT / Legacy cards. Compiler rules, visualizer mechanics, regression tests, and adversarial audits must target **Modern PSCT (`PsctCohort::ModernPsct`)** cards—matching `oracle-report`'s default cohort.
- **Do Not Chase Legacy Wordings**: Do not add special-case parser branches, visualizers, tests, or audit defects for outdated pre-PSCT phrasing (such as `"Life Points"`, `"points of damage"`, `"Battle Damage"`, `"Equip Spell Card"`, `"Graveyard"` without modern PSCT colon/semicolon structure, etc.). When querying `data/cards.cdb` for examples or edge cases, filter to Modern PSCT cards only.

## Strict Compiler vs. Visualizer Separation (Non-Negotiable)

- **All Card-Effect Semantics Belong Exclusively in the Compiler**: Determining what happens to cards—parsing PSCT text, inferring mechanics, resolving zones, controllers, targets, LP amounts, phases, declarations, modifiers, and transitions—**must happen exclusively in the compiler** (`crates/ygo-psct-core`). Compiler work must never leak into the visualizer.
- **No String Matching in the Visualizer**: The visualizer (`crates/ygo-psct-wasm`, e.g., `duel_board.rs` and any UI rendering component) must **never** perform string matching, regex matching, or text re-parsing on card text or clause strings to determine what a card does. It must strictly render the structured IR/data types emitted by the compiler.
- **Keep Visualizer Tasks Scoped Strictly to the Visualizer**: When working on visualizer tasks or auditing visualizer changes, **do not perform compiler work**. If issues are discovered during visualizer work or audits that are actually problems in the compiler (e.g., wrong parsed `ActionKind`, `TargetController`, zone, or missing/misclassified step from card text), **leave the compiler alone**—do not patch compiler parsing logic or block visualizer sign-off on compiler bugs. Only fix visualizer bugs (rendering, SVG animations, layout, geometry, and visual mapping of what the compiler provides).

## Rust Testing (`cargo nextest`)

- **Always use `cargo nextest` instead of `cargo test`**, configured so that only failures/errors are propagated to stdout/stderr (preventing passing-test output from flooding the context window):
  ```bash
  # Run the entire workspace test suite (only errors/failures + 1-line summary printed)
  cargo nextest run --cargo-quiet --status-level fail --final-status-level fail

  # Run a specific crate or test filter
  cargo nextest run -p ygo-psct-core --cargo-quiet --status-level fail --final-status-level fail -E 'test(gist)'
  ```
- **Terminal Timeouts**: Always pass a generous timeout (e.g., `timeout_ms: 300000`) when invoking `cargo nextest`, `cargo check`, or `cargo clippy` so incremental Rust compilation and linking are never killed mid-build.
- **Keep Tests Fast**: Never write `#[test]` functions that loop over all 14,139 cards in debug mode or repeatedly deserialize `web/public/data/cards-index.bin` without `OnceLock` caching.

## Mandatory Pre-Commit Checks (`.git/hooks/pre-commit`)

- **Always run the pre-commit checks before completing any work**: Agents **must** execute `.git/hooks/pre-commit` (or all of its constituent commands below) and ensure 100% pass with zero warnings or errors before finishing a task or handoff:
  ```bash
  # Run the full pre-commit hook script from the repository root
  .git/hooks/pre-commit

  # Exact commands executed by .git/hooks/pre-commit:
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo clippy -p ygo-psct-wasm --target wasm32-unknown-unknown -- -D warnings
  biome lint --error-on-warnings .
  (cd web && bunx tsc --noEmit)
  ```

## Mandatory WASM Build, Frontend Build & Visual Verification

- **Always build WASM and the frontend bundle after UI/WASM/web changes**: Whenever you modify `crates/ygo-psct-wasm`, `crates/ygo-psct-core` behavior rendered in the browser, or `web/`, you **must** rebuild both the WASM package and the production frontend bundle (never rely on `cargo check`/`clippy` alone):
  ```bash
  # From web/
  bun run build:wasm
  bun run build
  ```
- **Always visually verify your changes in a real browser against `http://localhost:8080`**: After building, run `agent-browser` CLI commands directly against the existing dev/preview server on `http://localhost:8080`, capture screenshot(s) into a gitignored directory (such as `target/visual-check/`), and inspect them directly with `read_file` to confirm that the change renders cleanly, actually fixes the issue, and introduces no layout/alignment regressions (checking both desktop and narrow/mobile viewports when layout or navigation changes).
- **Reuse ONE `agent-browser` session and ALWAYS close it before finishing (mandatory)**: Pass a single explicit session name (e.g. `agent-browser --session <task-name> ...`) on every command and reuse that same session for the entire task. Never let `agent-browser` create a new/default session per command, never spawn multiple sessions for parallel or sequential checks, and never leave a session running. Before yielding, close your session (`agent-browser --session <task-name> close`) and verify with `agent-browser session list` that no session you created remains. Lingering sessions bog down the host machine and are forbidden; do not close sessions that belong to someone else unless explicitly told to.
- **FORBIDDEN — Creating, Destroying, or Modifying Host Servers/Processes, or Wrapping `agent-browser` in Scripts**: Agents are **never** allowed to start, stop, kill, or modify servers or background processes on the host machine (e.g., never spawn `vite`, `bun run dev`, `bun run preview`, or `kill`/`pkill` host servers), and must **never** wrap `agent-browser` inside a Node/Bun/shell script. Always invoke `agent-browser` directly as CLI commands against the server already running on port `8080`.

## Oracle Compliance Reporting & Ratchet Workflow (`oracle-report`)

The compiler's 32-bit CDB `EngineCategory` oracle, Cross-Pass internal sync invariants, and Structural/Prompt checks are shared between `tests/oracle_corpus.rs` and the dedicated `oracle-report` crate (`crates/oracle-report/src/{lib,main,watermarks,cdb,lua_oracle,masks,evaluator,render}.rs` and Askama templates in `crates/oracle-report/templates/`). Normal `cargo nextest` runs enforce ratchet watermarks in memory and **never** write report files to disk.

When improving compiler compliance or diagnosing oracle regressions, **always follow this context-window-safe workflow**:

1. **Start with the Executive Summary & Pattern Clusters (Never Dump All Cards)**:
   ```bash
   # Print ~35-line executive summary (5 Headline KPIs, Pass 1..4 FN counts, non-zero FN bits, and top ROI targets)
   cargo run --release --bin oracle-report -- --summary

   # Include all 32 EngineCategory bits in the summary table
   cargo run --release --bin oracle-report -- --summary --all-bits

   # Group remaining Actionable FNs and Cross-Pass/Structural gaps into high-leverage pattern clusters
   cargo run --release --bin oracle-report -- --cluster
   ```
2. **Pull Surgical Card Work-Slices (`--pass`, `--bit`, `--gap`, `--limit`)**:
   - Always bound output with `--limit <N>` (default `10`) so card descriptions and multi-pass AST summaries do not flood your context window:
   ```bash
   # Inspect Actionable FNs attributed to a specific compiler pass (1 | 2 | 3a | 3b | 4) and category bit
   cargo run --release --bin oracle-report -- --pass 3b --bit SEND_TO_DECK --limit 5
   cargo run --release --bin oracle-report -- --pass 2 --bit 1117 --limit 5

   # Inspect Cross-Pass internal sync gaps or Structural/Prompt gaps (clause | cost | step | extra-deck | pendulum | spsummon | prompt | all)
   cargo run --release --bin oracle-report -- --gap step --limit 5
   cargo run --release --bin oracle-report -- --gap cost --limit 5

   # Evaluate an alternate PsctCohort (modern | early | legacy | all) or audit uncorroborated CDB noise tags
   cargo run --release --bin oracle-report -- --cohort early --summary
   cargo run --release --bin oracle-report -- --bit DESTROY_HAND --include-uncorroborated --limit 5
   ```
3. **Verify Fixes & Tighten Ratchet Watermarks**:
   - After fixing a compiler pattern in `splitter.rs` (Pass 1), `parser.rs` (Pass 2), `ner.rs`/`query.rs` (Pass 3A), `visualizer.rs` (Pass 3B), or `gist.rs` (Pass 4), run `cargo nextest`:
   ```bash
   cargo nextest run -p oracle-report --cargo-quiet --status-level fail --final-status-level fail -E 'binary(oracle_corpus)'
   ```
   - When `oracle-report --summary` or `cargo nextest` reports a `[RATCHET TIGHTEN HINT]`, generate calibrated Rust watermark tables and update `crates/oracle-report/src/watermarks.rs`:
   ```bash
   cargo run --release -p oracle-report -- --print-updated-watermarks
   ```
4. **Generate Customizable Human HTML Dashboards (`--html <PATH>`)**:
   - To produce a self-contained single-file interactive HTML dashboard (with inline CSS/JS, KPI progress bars, sortable 32-bit + coarse-family matrix, pattern cluster cards, and expandable side-by-side Card Diff Inspector rows):
   ```bash
   # Default ModernPsct interactive HTML report
   cargo run --release --bin oracle-report -- --html target/oracle-report/index.html

   # Customized HTML report (e.g., all cohorts + uncorroborated CDB noise tags + custom card cap)
   cargo run --release --bin oracle-report -- --cohort all --include-uncorroborated --max-cards 800 --html target/oracle-report/full-audit.html
   ```

## Lua 5.4 AST Zone & Controller Oracle (`oracle-report --lua-zone`)

Alongside the CDB bit oracle, `oracle-report` includes a 9-dimension Lua 5.4 AST Zone & Controller Oracle (`crates/oracle-report/src/lua_oracle.rs` and `crates/oracle-report/templates/lua_zone_*.{txt,html}`) that parses official EDOPro card scripts (`ProjectIgnis/CardScripts` via `full_moon`) plus global library helpers (`utility.lua`, `proc_*.lua`, etc.) and compares extracted zone, controller, and directed transition sets against `ygo-psct-core` across 9 dimensions (`LUA_ZONE_DIM_WATERMARKS`) and 48 per-item ratchets (`LUA_ZONE_ITEM_WATERMARKS`).

**Prerequisite (`data/card-scripts`)**: By default, `oracle-report` loads scripts from `data/card-scripts` (requiring `data/card-scripts/official`), or accepts `--lua-dir <PATH>`. Because `data/card-scripts/` is gitignored, clone it once if missing locally:
```bash
git clone --depth 1 https://github.com/ProjectIgnis/CardScripts.git data/card-scripts
```

When diagnosing zone, controller, or visual-transition disagreements against Lua scripts, **follow the same context-window-safe workflow**:

1. **Start with the 9-Dimension Executive Summary (Never Dump All Cards)**:
   ```bash
   # Print the 9-dimension & 48-item ratchet matrix summary (ModernPsct default)
   cargo run --release --bin oracle-report -- --lua-zone

   # Evaluate an alternate PsctCohort (modern | early | legacy | all) or custom scripts path
   cargo run --release --bin oracle-report -- --lua-zone --cohort early
   cargo run --release --bin oracle-report -- --lua-zone --lua-dir data/card-scripts
   ```
2. **Pull Surgical Disagreement Work-Slices (`--lua-dim`, `--limit`)**:
   - Passing `--lua-dim <DIM>` automatically enables Lua Zone mode and prints only the disagreeing cards for that dimension (combine with `--summary` to print both). Always bound output with `--limit <N>` (default `10`):
   - Supported dimensions: `all` (All Zones), `self` (Self Activation Range), `aura` (Aura / Floodgate Scope), `cost` (Cost Zones), `target` (Target Zones), `ctrl` (Target Controller), `from` (Resolution From Zones), `to` (Resolution To Zones), `edges` (Directed Transitions).
   ```bash
   # Inspect disagreeing cards for a specific dimension with target-file hints
   cargo run --release --bin oracle-report -- --lua-dim target --limit 5
   cargo run --release --bin oracle-report -- --lua-dim edges --limit 5
   ```
3. **Verify Fixes & Tighten Lua Ratchet Watermarks**:
   - Run the Lua 5.4 AST unit, normalization, corpus-slice, and watermark tests in `tests/oracle_corpus.rs`:
   ```bash
   cargo nextest run -p oracle-report --cargo-quiet --status-level fail --final-status-level fail -E 'binary(oracle_corpus) & test(lua54)'
   ```
   - When `oracle-report --lua-zone` or `cargo nextest` reports a `[RATCHET TIGHTEN HINT]`, generate calibrated `LUA_ZONE_DIM_WATERMARKS` and `LUA_ZONE_ITEM_WATERMARKS` tables for `crates/oracle-report/src/watermarks.rs` (note: `--print-updated-watermarks` without `--lua-zone` prints both CDB and Lua Zone watermarks when `data/card-scripts/official` exists):
   ```bash
   cargo run --release -p oracle-report -- --lua-zone --print-updated-watermarks
   ```
4. **Generate Interactive Lua Zone HTML Dashboards (`--lua-zone --html <PATH>`)**:
   ```bash
   # Default ModernPsct interactive Lua Zone & Controller HTML dashboard
   cargo run --release --bin oracle-report -- --lua-zone --html target/oracle-report/lua-zone.html

   # Dimension-focused or custom-cohort HTML dashboard
   cargo run --release --bin oracle-report -- --lua-zone --lua-dim target --max-cards 800 --html target/oracle-report/lua-target.html
   ```

## Web Tooling (`bun`), CLI Tools (`cli-web-search`, `agent-browser`), & Filesystem Boundaries

- **`node` and `npm` do NOT exist on this system**: You cannot run `node`, `npm`, or `npx`. Always use `bun` and `bunx` (e.g., `bun run build`, `bunx vite`) for all frontend package management, scripts, and builds.
- **Web searches & browser automation on `PATH`**:
  - Always use `cli-web-search` (e.g., `cli-web-search "your search query"`) to perform web searches.
  - Both `cli-web-search` and `agent-browser` are installed on `PATH`—run them directly as commands rather than searching for their binary locations.
- **`agent-browser` session hygiene**: Always reuse ONE explicitly named session for the whole task and close it before finishing; verify with `agent-browser session list` that none of your sessions linger. Never leave sessions open (they accumulate and bog down the machine).
- **Never search the host file tree** (e.g., `find /Users ...`, `find /opt ...`, `find /usr/local ...`) for `node` or other external binaries, and never traverse directories outside the project root.

## External & Generated Data Assets (`data/`)

- **Do NOT manually edit files in `data/`** (`data/cards.cdb`, `data/strings.conf`, `data/strings-delta.conf`, `data/card-scripts/`, etc.). These are external upstream files fetched from ProjectIgnis/EDOPro (`ProjectIgnis/BabelCDB`, `ProjectIgnis/Distribution`, `ProjectIgnis/DeltaBagooska`, `ProjectIgnis/CardScripts`) and are strictly off-limits for hand editing. Any data normalization or reconciliation must be implemented in Rust ingestion or oracle code (`crates/ygo-psct-core` / `crates/sync-assets` / `crates/oracle-report`).
- **Do NOT hand-edit generated assets in `web/public/data/`** (`cards-index.bin`, `manifest.json`, `art-*.pack`). Always regenerate them via `cargo run --release -p sync-assets`.

<!-- BEGIN BEADS INTEGRATION v:1 profile:minimal hash:1105d646 -->
## Beads Issue Tracker

This project uses **bd (beads)** for issue tracking. Run `bd prime` to see full workflow context and commands.

### Quick Reference

```bash
bd ready              # Find available work
bd show <id>          # View issue details
bd update <id> --claim  # Claim work
bd close <id>         # Complete work
```

### Rules

- Use `bd` for ALL task tracking — do NOT use TodoWrite, TaskCreate, or markdown TODO lists
- Run `bd prime` for detailed command reference and session close protocol
- Use `bd remember` for persistent knowledge — do NOT use MEMORY.md files

**Architecture in one line:** issues live in a local Dolt DB; sync uses `refs/dolt/data` on your git remote; `.beads/issues.jsonl` is a passive export. See https://github.com/gastownhall/beads/blob/main/docs/core-concepts/sync-concepts.md for details and anti-patterns.

## Agent Context Profiles

The managed Beads block is task-tracking guidance, not permission to override repository, user, or orchestrator instructions.

- **Conservative (default)**: Use `bd` for task tracking. Do not run git commits, git pushes, or Dolt remote sync unless explicitly asked. At handoff, report changed files, validation, and suggested next commands.
- **Minimal**: Keep tool instruction files as pointers to `bd prime`; use the same conservative git policy unless active instructions say otherwise.
- **Team-maintainer**: Only when the repository explicitly opts in, agents may close beads, run quality gates, commit, and push as part of session close. A current "do not commit" or "do not push" instruction still wins.

## Session Completion

This protocol applies when ending a Beads implementation workflow. It is subordinate to explicit user, repository, and orchestrator instructions.

1. **File issues for remaining work** - Create beads for anything that needs follow-up
2. **Run quality gates** (if code changed) - Tests, linters, builds
3. **Update issue status** - Close finished work, update in-progress items
4. **Handle git/sync by active profile**:
   ```bash
   # Conservative/minimal/default: report status and proposed commands; wait for approval.
   git status

   # Team-maintainer opt-in only, unless current instructions forbid it:
   git pull --rebase
   git push
   git status
   ```
5. **Hand off** - Summarize changes, validation, issue status, and any blocked sync/commit/push step

**Critical rules:**
- Explicit user or orchestrator instructions override this Beads block.
- Do not commit or push without clear authority from the active profile or the current user request.
- If a required sync or push is blocked, stop and report the exact command and error.
<!-- END BEADS INTEGRATION -->

<!-- BEGIN BEADS CODEX SETUP: generated by bd setup codex -->
## Beads Issue Tracker

Use Beads (`bd`) for durable task tracking in repositories that include it. Use the `beads` skill at `.agents/skills/beads/SKILL.md` (project install) or `~/.agents/skills/beads/SKILL.md` (global install) for Beads workflow guidance, then use the `bd` CLI for issue operations.

### Quick Reference

```bash
bd ready                # Find available work
bd show <id>            # View issue details
bd update <id> --claim  # Claim work
bd close <id>           # Complete work
bd prime                # Refresh Beads context
```

### Rules

- Use `bd` for all task tracking; do not create markdown TODO lists.
- Run `bd prime` when Beads context is missing or stale. Codex 0.129.0+ can load Beads context automatically through native hooks; use `/hooks` to inspect or toggle them.
- Keep persistent project memory in Beads via `bd remember`; do not create ad hoc memory files.

**Architecture in one line:** issues live in a local Dolt DB; sync uses `refs/dolt/data` on your git remote; `.beads/issues.jsonl` is a passive export. See https://github.com/gastownhall/beads/blob/main/docs/core-concepts/sync-concepts.md for details and anti-patterns.
<!-- END BEADS CODEX SETUP -->
