<p align="center">
  <img src="web/public/logo.svg" alt="YGOCardCompiler" width="96" height="96" />
</p>

<h1 align="center">YGOCardCompiler</h1>

<p align="center">
  Interactive Yu-Gi-Oh! card effect analyzer, ruling query engine, 2D mechanic visualizer, and Duelist Bootcamp built in Rust &amp; WebAssembly.
</p>

<p align="center">
  <a href="https://ygocardcompiler.site"><strong>Live Site: ygocardcompiler.site</strong></a>
  &nbsp;·&nbsp;
  <a href="https://github.com/jjangsangy/YGOCardCompiler/actions/workflows/ci.yml">CI Status</a>
  &nbsp;·&nbsp;
  <a href="https://github.com/jjangsangy/YGOCardCompiler/actions/workflows/sync-cards.yml">Pages Deployment</a>
</p>

---

## Features

- **PSCT Syntax Highlighting & OCG Formatting** — Parses dense English card lore into structured blocks: Summoning Materials, Summoning Conditions, OCG-style numbered effects (`①`, `②`, `③`), modal bullet choices (`●`), and Once-Per-Turn (OPT) restrictions. Highlights Activation Conditions (`:`), Costs & Targeting (`;`), and Resolution sub-clauses connected by PSCT conjunctions (`, and if you do,`, `, then`, `, also`, `, also, after that`).
- **Closed-World NER & Entity Disambiguation** — Uses an `aho-corasick` leftmost-longest automaton with contextual token lookahead to distinguish specific card mentions (`"Dark Magician"`), archetypes (`"Dark Magician" monster`), tokens, counters, zones, actions, and stat filters.
- **Ruling-Accurate Card Requirement Resolver** — Evaluates card requirement spans against an in-memory database of 14,000+ cards while respecting official Konami rulings (such as *The Eye of Timaeus* archetype-vs-card mention distinction).
- **Interactive 2D Mechanic Visualizer** — Extracts semantic action frames (`VisualStep`) from each Cost and Resolution clause to animate zone transitions (`Hand → GY`, `Deck → Hand`, `Field → Banished`, `Extra Deck → Monster Zone`) on an interactive 2D SVG duel board.
- **Vector SVG Card Renderer & Custom Card Studio** — Generates high-resolution Series-10 vector Yu-Gi-Oh! cards (`viewBox="0 0 813 1185"`) across all frame types (Normal, Effect, Ritual, Fusion, Synchro, Xyz, Pendulum, Link, Spell, Trap) with live custom card text testing and Service Worker-cached artwork.
- **Duelist Bootcamp** — Guided interactive modules covering PSCT punctuation, chains, timing windows, summoning mechanics, and card anatomy.

## Workspace Structure

```text
YGOCardCompiler/
├── crates/
│   ├── ygo-psct-core/    # Pure-Rust 4-pass PSCT compiler, NER, query engine, visualizer, gist & SVG layout
│   ├── ygo-psct-wasm/    # Dioxus 0.7 WebAssembly UI application
│   ├── sync-assets/      # CLI builder for BabelCDB/strings.conf ingestion, popularity ranks & parser gates
│   └── oracle-report/    # 32-bit CDB & Lua 5.4 AST oracle compliance evaluator and HTML report CLI
├── web/                  # Vite static shell, Service Worker artwork cache & IndexedDB snapshot bridge
└── tests/                # Golden ruling snapshot tests & full-corpus oracle verification
```

## Quick Start

### 1. Bootstrap Card Database Assets

Upstream ProjectIgnis databases (`data/`) and compiled binary snapshots (`web/public/data/*.bin`) are not committed to Git. Fetch them and build the local binary index:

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

### 2. Build the WebAssembly Application & Run the Dev Server

Prerequisites: Rust (`wasm32-unknown-unknown` target), `wasm-bindgen-cli` (matching `Cargo.lock`), `wasm-opt` (Binaryen), and [Bun](https://bun.sh).

```bash
cd web
bun install
bun run build:wasm
bun run dev
```

Then open `http://localhost:8080` in your browser.

### 3. Run Tests & Linters

```bash
# Rust workspace tests (via cargo-nextest)
cargo nextest run --workspace

# Frontend tests
bun test web/tests/

# Formatting, Clippy (native + wasm32), Biome, and TypeScript checks
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p ygo-psct-wasm --target wasm32-unknown-unknown -- -D warnings
biome lint --error-on-warnings .
(cd web && bunx tsc --noEmit)
```

## License & Notices

YGOCardCompiler is licensed under the GNU Affero General Public License v3.0 (`AGPL-3.0-only`). See [`LICENSE`](./LICENSE) and [`THIRD_PARTY_NOTICES.md`](./THIRD_PARTY_NOTICES.md).

YGOCardCompiler is an independent, fan-made tool and is not affiliated with Konami Digital Entertainment. Yu-Gi-Oh! and all related card names, artwork, and trademarks are the property of Studio Dice / SHUEISHA, TV TOKYO, KONAMI.
