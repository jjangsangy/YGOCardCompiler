<p align="center">
  <img src="web/public/logo.svg" alt="YGOCardCompiler" width="96" height="96" />
</p>

<h1 align="center">YGOCardCompiler</h1>

<p align="center">
  Interactive Yu-Gi-Oh! card text explorer, ruling query engine, and 2D mechanic visualizer in Rust &amp; WebAssembly.
</p>

---

## Features

- **PSCT Syntax Highlighting & OCG Formatting** — Parses dense English card lore into structured blocks: Summoning Materials, Summoning Conditions, OCG-style numbered effects (`①`, `②`, `③`), modal bullet choices (`●`), and Once-Per-Turn (OPT) restrictions. Highlights Activation Conditions (`:`), Costs & Targeting (`;`), and Resolution sub-clauses connected by PSCT conjunctions (`, and if you do,`, `, then`, `, also`, `, also, after that`).
- **Closed-World NER & Entity Disambiguation** — Uses an `aho-corasick` leftmost-longest automaton with contextual token lookahead to distinguish specific card mentions (`"Dark Magician"`), archetypes (`"Dark Magician" monster`), tokens, counters, zones, actions, and stat filters.
- **Ruling-Accurate Card Requirement Resolver** — Evaluates card requirement spans against an in-memory corpus of ~13,500 cards while respecting official Konami rulings (such as *The Eye of Timaeus* archetype-vs-card mention distinction).
- **Interactive 2D Mechanic Visualizer** — Extracts semantic action frames (`VisualStep`) from each Cost and Resolution clause to animate zone transitions (`Hand → GY`, `Deck → Hand`, `Field → Banished`, `Extra Deck → Monster Zone`) on an interactive 2D SVG duel board.
- **Vector SVG Card Renderer** — Generates high-resolution Series-10 vector Yu-Gi-Oh! cards (`viewBox="0 0 813 1185"`) across all frame types (Normal, Effect, Ritual, Fusion, Synchro, Xyz, Pendulum, Link, Spell, Trap) with HTTP `Range`-streamed cropped WebP artwork.

## Workspace Structure

```text
YGOCardCompiler/
├── crates/
│   ├── ygo-psct-core/    # Pure-Rust 3-pass PSCT compiler, NER, query engine, visualizer & SVG layout
│   ├── ygo-psct-wasm/    # Dioxus 0.7 WebAssembly UI application
│   └── sync-assets/      # CLI builder for BabelCDB ingestion, WebP art pack slicing & oracle gates
├── web/                  # Vite static shell, Service Worker HTTP 206 Range cache & IndexedDB bridge
└── tests/                # Golden ruling snapshot tests & full-corpus oracle verification
```

## Quick Start

### 1. Run the Rust Test Suite

```bash
cargo test --workspace
```

### 2. Build the WebAssembly Application & Run the Dev Server

```bash
cd web
bun install
bun run build:wasm
bun run dev
```

Then open `http://localhost:8080` in your browser.

## License & Notices

YGOCardCompiler is licensed under the GNU Affero General Public License v3.0 (`AGPL-3.0-only`). See [`LICENSE`](./LICENSE) and [`THIRD_PARTY_NOTICES.md`](./THIRD_PARTY_NOTICES.md).

YGOCardCompiler is an independent, fan-made tool and is not affiliated with Konami Digital Entertainment. Yu-Gi-Oh! and all related card names, artwork, and trademarks are the property of Studio Dice / SHUEISHA, TV TOKYO, KONAMI.
