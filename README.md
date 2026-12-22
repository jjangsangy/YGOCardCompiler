<p align="center">
  <img src="web/public/logo.svg" alt="YGOCardCompiler" width="96" height="96" />
</p>

<h1 align="center">YGOCardCompiler</h1>

<p align="center">
  Interactive Yu-Gi-Oh! card effect analyzer, ruling query engine, 2D duel mechanic visualizer, archetype explorer, and Duelist Bootcamp built in Rust &amp; WebAssembly.
</p>

<div align="center">

[![Live Site: ygocardcompiler.site](https://badgen.net/static/Live%20Site/ygocardcompiler.site/0ea5e9)](https://ygocardcompiler.site)
[![CI](https://github.com/jjangsangy/YGOCardCompiler/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/jjangsangy/YGOCardCompiler/actions/workflows/ci.yml)
[![Sync Cards & Deploy to GitHub Pages](https://github.com/jjangsangy/YGOCardCompiler/actions/workflows/sync-cards.yml/badge.svg?branch=main)](https://github.com/jjangsangy/YGOCardCompiler/actions/workflows/sync-cards.yml)
[![License: AGPL-3.0-only](https://badgen.net/static/License/AGPL-3.0-only/2563eb)](./LICENSE)
[![Rust 1.100.1](https://badgen.net/static/Rust/1.100.1/f74c00)](./rust-toolchain.toml)
[![WASM: Dioxus 0.7](https://badgen.net/static/WASM/Dioxus%200.7/654ff0)](./crates/ygo-psct-wasm)
[![Cards: 14,139 · 730 archetypes](https://badgen.net/static/Cards/14,139%20%C2%B7%20730%20archetypes/10b981)](https://ygocardcompiler.site/)

</div>

<p align="center">
  <a href="https://ygocardcompiler.site">
    <img src="web/public/images/home/dragoon/effect-breakdown.webp" alt="YGOCardCompiler PSCT Effect Breakdown" width="900" />
  </a>
</p>

---

## Features

- **PSCT Syntax Highlighting & OCG Formatting** — Compiles dense English Problem-Solving Card Text (PSCT) into structured blocks: Summoning Materials, Summoning Conditions, OCG-style numbered effects (`①`, `②`, `③`), modal bullet choices (`●`), Once-Per-Turn (OPT/HOPT) restrictions, and a dedicated Lingering Effects summary. Color-codes Activation Conditions (`:`), Costs & Targeting (`;`), Resolution sub-clauses, and PSCT conjunctions (`, and if you do,`, `, then`, `, also`, `, also, after that`).
- **Closed-World NER & Ruling-Accurate Card Matches** — Uses an `aho-corasick` leftmost-longest automaton with contextual token lookahead to distinguish specific card mentions (`"Dark Magician"`), archetypes (`"Dark Magician" monster`), tokens, counters, zones, actions, and stat filters. Click any card mention, type, or requirement phrase to resolve every legal match across **14,139 cards** while respecting official Konami rulings (such as *The Eye of Timaeus* archetype-vs-card mention rules).
- **Interactive 2D Duel Board Playthrough** — Extracts semantic action frames (`VisualStep`) from every Cost and Resolution clause and plays them back on an animated two-player SVG duel board complete with LP gauges, phase tracker, zone transitions (`Hand → GY`, `Deck → Hand`, `Field → Banished`, `Extra Deck → Monster Zone`), continuous auras/floodgates, and effect/modal branch switching.
- **Card Browser & Master Duel Metadata** — Full-bleed fuzzy search powered by `rapidfuzz`, multi-facet filtering, sorting, hover effect summaries, Master Duel rarity emblems (`UR` / `SR` / `R` / `N`), banlist badges, and TCG/Master Duel popularity rankings.
- **Archetype Explorer** — Browse all **730 archetypes and card series** with interactive member and support card grids.
- **Vector SVG Card Renderer & Custom Card Studio** — Renders high-resolution Series-10 vector Yu-Gi-Oh! cards (`viewBox="0 0 813 1185"`) with `yugilife` color-grading across every frame type (Normal, Effect, Ritual, Fusion, Synchro, Xyz, Pendulum, Link, Spell, Trap). Draft or tweak custom card text in real time with instant PSCT breakdown and 2D board previews.
- **Duelist Bootcamp** — Guided interactive learning hub organized into **6 modules** (*Anatomy*, *Chains & Timing*, *Board & Phases*, *Extra Deck & Pendulum*, *Rulings & Limits*, and *Glossary*) with **38 visual lessons** and **140 searchable glossary terms**.
- **Keyboard-First Navigation & Offline Caching** — Global shortcuts (`/`, `?`, `Esc`), 2D grid navigation, workspace tab switching, board playback controls, release-aware Service Worker Cache Storage for the shell, data, WASM, static assets, Home themes, and full offline Bootcamp, browser HTTP-cached YGOPro artwork with placeholder fallback, and a legacy IndexedDB fallback bridge.

## Visual Tour

<table>
  <tr>
    <td width="50%" align="center">
      <img src="web/public/images/home/dragoon/board-playthrough-800w.webp" alt="2D Duel Board Playthrough" />
      <br /><sub><strong>Interactive 2D Duel Board Playthrough</strong></sub>
    </td>
    <td width="50%" align="center">
      <img src="web/public/images/home/dragoon/card-matches-800w.webp" alt="Ruling-Accurate Card Matches" />
      <br /><sub><strong>Ruling-Accurate Card Matches</strong></sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="web/public/images/home/dragoon/archetype-explorer-800w.webp" alt="Archetype Explorer" />
      <br /><sub><strong>Archetype Explorer (730 Archetypes)</strong></sub>
    </td>
    <td width="50%" align="center">
      <img src="web/public/images/home/dragoon/card-browser-800w.webp" alt="Card Browser with Rarity & Banlist Badges" />
      <br /><sub><strong>Card Browser &amp; Master Duel Metadata</strong></sub>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="web/public/images/home/custom-studio-800w.webp" alt="Custom Card Studio" />
      <br /><sub><strong>Vector SVG Renderer &amp; Custom Card Studio</strong></sub>
    </td>
    <td width="50%" align="center">
      <img src="web/public/images/home/duelist-bootcamp-800w.webp" alt="Duelist Bootcamp" />
      <br /><sub><strong>Duelist Bootcamp (6 Modules · 38 Lessons · 140 Terms)</strong></sub>
    </td>
  </tr>
</table>

## Architecture & Compiler Pipeline

All card-effect semantics are computed exclusively in the pure-Rust compiler (`ygo-psct-core`), while the WebAssembly frontend (`ygo-psct-wasm`) strictly renders the emitted structured IR with zero card-text re-parsing:

1. **Pass 1 — Structural Splitter (`splitter.rs`)**: Segments raw card lore into Pendulum/Monster boxes, Summoning Materials, Summoning Conditions, OCG numbered effects, modal bullet branches, and OPT/HOPT clauses.
2. **Pass 2 — PSCT Clause Parser (`lexer.rs`, `parser.rs`)**: Lexes (`logos`) and parses (`winnow`) each effect into Activation Conditions (`:`), Costs & Targets (`;`), Resolution clauses, PSCT conjunctions, and lingering restrictions.
3. **Pass 3A — Closed-World NER & Requirement Query (`ner.rs`, `query.rs`, `entity_query.rs`)**: Disambiguates card names, archetypes, stats, zones, and filters, then compiles clickable requirement queries against the in-memory `CardIndex`.
4. **Pass 3B & Pass 4 — Visualizer IR & Gist (`visualizer.rs`, `board_route.rs`, `board_aura.rs`, `gist.rs`)**: Emits deterministic 2D board transitions, zone routes, continuous aura/floodgate scopes, and concise plain-language card gists.

### Workspace Structure

```text
YGOCardCompiler/
├── crates/
│   ├── ygo-psct-core/    # Pure-Rust 4-pass PSCT compiler, NER, query engine, visualizer, gist & SVG renderer
│   ├── ygo-psct-wasm/    # Dioxus 0.7 WebAssembly UI application & client-side router
│   ├── sync-assets/      # CLI builder for BabelCDB/strings.conf ingestion, popularity ranks & parser gates
│   └── oracle-report/    # 32-bit CDB & Lua 5.4 AST oracle compliance evaluator and HTML dashboard CLI
├── web/                  # Vite 5 + TypeScript 5.6 shell, generated Service Worker Cache Storage & browser-cached artwork
└── tests/                # Core unit, archetype, gist, golden ruling, visual similarity & oracle corpus tests
```

### Tech Stack

| Layer | Technologies |
| --- | --- |
| **Compiler & Core** | Rust `1.100.1`, `logos`, `winnow`, `aho-corasick`, `rapidfuzz`, `bincode`, `bitflags` |
| **Frontend & WASM** | Dioxus `0.7.10`, `wasm-bindgen`, `wasm-opt` (`-Oz`), Zstandard WASM sidecar, Vite `5.4`, TypeScript `5.6`, Bun |
| **Verification & Tooling** | `oracle-report`, `full_moon` (Lua 5.4 AST), `cargo-nextest`, `insta`, `proptest`, Biome `2.5.15` |
| **Data & Deployment** | ProjectIgnis (`BabelCDB`, `Distribution`, `DeltaBagooska`, `CardScripts`), GitHub Actions → GitHub Pages (`ygocardcompiler.site`) |

## Oracle Compliance Verification (`oracle-report`)

`crates/oracle-report` validates compiler accuracy across the Modern PSCT corpus against two independent upstream oracles, enforced via ratchet watermarks:

- **32-bit CDB `EngineCategory` Oracle**: Checks compiler passes 1–4 against EDOPro `cards.cdb` category bitmasks plus cross-pass and structural invariants.
- **9-Dimension Lua 5.4 AST Zone & Controller Oracle**: Parses official EDOPro Lua scripts (`ProjectIgnis/CardScripts` via `full_moon`) to cross-check activation ranges, aura scopes, cost/target/resolution zones, target controllers, and directed board transitions.

```bash
# 32-bit CDB oracle executive summary & pattern clusters
cargo run --release --bin oracle-report -- --summary
cargo run --release --bin oracle-report -- --cluster

# Generate self-contained interactive HTML dashboards
cargo run --release --bin oracle-report -- --html target/oracle-report/index.html

# 9-dimension Lua 5.4 AST zone & controller oracle (requires data/card-scripts)
git clone --depth 1 https://github.com/ProjectIgnis/CardScripts.git data/card-scripts
cargo run --release --bin oracle-report -- --lua-zone
cargo run --release --bin oracle-report -- --lua-zone --html target/oracle-report/lua-zone.html
```

## Quick Start

### Prerequisites

- **Rust `1.100.1`** with `rustfmt`, `clippy`, and the `wasm32-unknown-unknown` target (managed automatically via `rust-toolchain.toml`)
- **`wasm-bindgen-cli`** matching the `wasm-bindgen` version in `Cargo.lock`
- **`wasm-opt`** (from [Binaryen](https://github.com/WebAssembly/binaryen))
- **`cargo-nextest`** (for Rust test runs) and **`biome`** (`2.5.15`)
- **[Bun](https://bun.sh)** (used for all frontend scripts and tests; Node/npm are not required)

### 1. Bootstrap Card Database Assets

Upstream ProjectIgnis databases (`data/`) and compiled binary snapshots (`web/public/data/*.bin`) are not committed to Git. Download the upstream files and build the local binary index:

```bash
mkdir -p data
curl -fsSL https://raw.githubusercontent.com/ProjectIgnis/BabelCDB/master/cards.cdb -o data/cards.cdb
curl -fsSL https://raw.githubusercontent.com/ProjectIgnis/Distribution/master/config/strings.conf -o data/strings.conf
curl -fsSL https://raw.githubusercontent.com/ProjectIgnis/DeltaBagooska/master/strings.conf -o data/strings-delta.conf

cargo run --release --bin sync-assets -- \
  --cdb data/cards.cdb \
  --strings-conf data/strings.conf \
  --strings-delta data/strings-delta.conf \
  --output-dir web/public/data
```

### 2. Build WebAssembly & Run the Dev Server

```bash
cd web
bun install
bun run build:wasm
bun run dev
```

Open `http://localhost:8080` in your browser. To produce a full static production bundle (including generated WASM third-party license notices):

```bash
cd web
bun run licenses:wasm
bun run build
bun run pwa:check
bun run preview
```

The Vite dev server (`bun run dev`) serves a self-unregistering `/sw.js` stub; the generated Service Worker, release catalog, and offline caching take effect in the production build (`web/dist`) served by preview/GitHub Pages.

### 3. Run Tests & Quality Checks

```bash
# Rust workspace test suite (via cargo-nextest)
cargo nextest run --workspace --cargo-quiet --status-level fail --final-status-level fail

# Frontend test suite
bun test web/tests/

# PWA dist gate (requires a prior web build)
(cd web && bun run pwa:check)

# Full pre-commit gate (formatting, native & wasm32 Clippy, Biome, TypeScript)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p ygo-psct-wasm --target wasm32-unknown-unknown -- -D warnings
biome lint --error-on-warnings .
(cd web && bunx tsc --noEmit)
```

## License & Notices

YGOCardCompiler is licensed under the GNU Affero General Public License v3.0 (`AGPL-3.0-only`). See [`LICENSE`](./LICENSE) and [`THIRD_PARTY_NOTICES.md`](./THIRD_PARTY_NOTICES.md).

YGOCardCompiler is an independent, fan-made tool and is not affiliated with Konami Digital Entertainment. Yu-Gi-Oh! and all related card names, artwork, and trademarks are the property of Studio Dice / SHUEISHA, TV TOKYO, KONAMI.


---

<a href="https://www.buymeacoffee.com/sanghan">
  <img src="https://cdn.buymeacoffee.com/buttons/v2/default-yellow.png" width="200" height="50" alt="Buy Me A Coffee">
</a>
