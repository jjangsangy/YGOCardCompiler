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

## Web Tooling (`bun`), CLI Tools (`cli-web-search`, `agent-browser`), & Filesystem Boundaries

- **`node` and `npm` do NOT exist on this system**: You cannot run `node`, `npm`, or `npx`. Always use `bun` and `bunx` (e.g., `bun run build`, `bunx vite`) for all frontend package management, scripts, and builds.
- **Web searches & browser automation on `PATH`**:
  - Always use `cli-web-search` (e.g., `cli-web-search "your search query"`) to perform web searches.
  - Both `cli-web-search` and `agent-browser` are installed on `PATH`—run them directly as commands rather than searching for their binary locations.
- **Never search the host file tree** (e.g., `find /Users ...`, `find /opt ...`, `find /usr/local ...`) for `node` or other external binaries, and never traverse directories outside the project root.

## External & Generated Data Assets (`data/`)

- **Do NOT manually edit files in `data/`** (`data/cards.cdb`, `data/strings.conf`, `data/strings-delta.conf`, etc.). These are external upstream files fetched from ProjectIgnis/EDOPro (`ProjectIgnis/BabelCDB`, `ProjectIgnis/Distribution`, `ProjectIgnis/DeltaBagooska`) and are strictly off-limits for hand editing. Any data normalization or reconciliation must be implemented in Rust ingestion code (`crates/ygo-psct-core` / `crates/sync-assets`).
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
