# YGOCardCompiler — Architecture & Design Specification

## 1. Overview & Goals

**YGOCardCompiler** is a pure-Rust compiler, formatter, Named Entity Recognizer (NER), requirement query engine, interactive mechanic visualizer, and SVG card renderer for Yu-Gi-Oh! **Problem-Solving Card Text (PSCT)**.

It compiles to **WebAssembly (WASM)** to run as a **zero-cost, static frontend web application hosted on GitHub Pages**.

### Core Capabilities
1. **PSCT Syntax Highlighting & OCG Formatting**:
   - Breaks dense English card text into structured blocks: Summoning Materials, Summoning Conditions, OCG-style numbered effects (`①`, `②`, `③`), modal bullet choices (`●`), and Once-Per-Turn (OPT) restrictions.
   - Highlights **Activation Conditions (`:`)**, **Costs & Targeting (`;`)**, and **Resolution Sub-clauses** connected by PSCT conjunctions (`, and if you do,`, `, then`, `, also`, `, also, after that`).
2. **Closed-World NER & Entity Disambiguation**:
   - Uses an `aho-corasick` automaton (`MatchKind::LeftmostLongest`) + contextual token lookahead to distinguish specific cards (`"Dark Magician"`), archetypes (`"Dark Magician" monster`), tokens (`"Kuriboh Token"`), counters (`Spell Counter`), zones, actions, and stat filters.
3. **Ruling-Accurate Card Requirement Resolver**:
   - Evaluates card requirement spans (e.g., *"1 Spell/Trap that mentions 'Dark Magician'"* or *"1 Level 4 or lower DARK Spellcaster monster"*) against an in-memory index of all ~13,500 cards, respecting official Konami rulings (such as *The Eye of Timaeus* archetype-vs-card mention distinction).
4. **Interactive Mechanic Visualizer**:
   - Extracts semantic action frames (`VisualStep`) from each Cost and Resolution clause to animate card movements (`Hand -> GY`, `Deck -> Hand`, `Field -> Banished`, `Extra Deck -> Monster Zone`) on an interactive 2D SVG duel board.
5. **Vector SVG Card Renderer with Rate-Limited Remote Art**:
   - Generates scalable vector Yu-Gi-Oh! cards (`viewBox="0 0 813 1185"`) for every card frame type (Normal, Effect, Ritual, Fusion, Synchro, Xyz, Pendulum, Link, Spell, Trap), combining priority-gated cropped artwork fetched from `images.ygoprodeck.com` (rate-limited to 15 cards/s and cached by the Service Worker) with an interactive HTML/CSS `<foreignObject>` lore box.

### Non-Goals
- Full duel simulation or compiling 13,500 Lua scripts into Rust binaries (avoids the ~12 GB RAM build cost of `ygo-cards`).
- Any backend server or paid cloud storage (100% static hosting on GitHub Pages).

---

## 2. High-Level System Architecture

```mermaid
graph TD
    subgraph CI["Weekly CI Ingestion Pipeline (sync-assets Rust CLI)"]
        CDB["ProjectIgnis BabelCDB: cards.cdb + strings.conf"] --> Sync["sync-assets Builder"]
        Oracle["ProjectIgnis CardScripts & OCG Texts"] --> Gate["Automated Ruling & Parser Gate"]
        Sync --> Gate
        Gate --> IndexBin["cards-index.bin (~5.4 MB raw; snapshot header v3)"]
        Gate --> PopBin["popularity.bin (~111 KB, YPOP v1 + M2-B)"]
        Gate --> Manifest["manifest.json (~824 KB build/CI metadata)"]
    end

    subgraph Pages["GitHub Pages Static Hosting (Fastly CDN, $0 Cost)"]
        IndexBin --> GH_Index["/data/cards-index.bin + build-time .zst (~765 KB)"]
        PopBin --> GH_Pop["/data/popularity.bin"]
        Manifest --> GH_Manifest["/data/manifest.json (not fetched at runtime)"]
        Vite["Vite build: inline critical Home CSS, hashed /assets/*"] --> GH_Assets["/index.html, /404.html, /assets/*, /fonts/*, /s10/*, /bootcamp/*, /images/home/*"]
        WASM_Build["ygo-psct-wasm (wasm-opt -Oz)"] --> GH_WASM["/assets/ygo_psct_wasm_bg-*.wasm (~4.6 MB) + .wasm.zst (~1.3 MB)"]
    end

    subgraph Browser["Browser Client (Dioxus 0.7 + dioxus-web VirtualDOM)"]
        GH_WASM --> Engine["Dioxus Rust WASM App & 3-Pass Compiler"]
        GH_Index -->|"fetch .zst -> IndexedDB (24h TTL + ETag)"| Engine
        GH_Pop -->|"fetch -> IndexedDB (24h TTL)"| Engine
        Art["images.ygoprodeck.com cropped/full artwork"] -->|"15 cards/s rate limit + Service Worker CacheStorage"| ArtLoader["YgoProDeckRateLimiter / artwork loader"]
        ArtLoader --> SVGRenderer
        Engine --> SVGRenderer["CardSvgView RSX + <foreignObject> PsctBlocksView"]
        Engine --> Inspector["PsctInspectorView RSX (OCG ①②③ & Conjunction Matrix)"]
        Engine --> Drawer["RequirementDrawerView RSX + CardQueryTreeView"]
        Engine --> Board["DuelBoardView RSX (2D SVG Board & Live Zone Counters)"]
    end
```

---

## 3. Workspace & Crate Layout

```text
YGOCardCompiler/
├── Cargo.toml
├── DESIGN.md
├── crates/
│   ├── ygo-psct-core/         # Pure-Rust compiler, NER, query engine, visualizer, SVG layout engine
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── types.rs       # CardData, CardType bitflags, Attribute, Race, LinkMarkers
│   │       ├── db.rs          # In-memory CardIndex & inverted mentions/archetype indices
│   │       ├── lexer.rs       # Quote/paren-safe tokenizer & lossless span tracker
│   │       ├── splitter.rs    # Structural block & OCG ① ② ③ effect splitter
│   │       ├── parser.rs      # PSCT Clause parser (: Condition, ; Cost, Conjunctions)
│   │       ├── ner.rs         # Aho-Corasick + token lookahead entity disambiguator
│   │       ├── query.rs       # CardQuery AST builder & evaluator ("mentions X", stats)
│   │       ├── visualizer.rs  # Semantic frame extractor -> VisualStep & PlaybackFrame
│   │       ├── svg_card.rs    # CardSvgLayout geometry & Matrix Small-Caps model
│   │       └── visual_audit.rs # RgbImage pixel buffer & 6-metric SSIM visual similarity auditor
│   ├── ygo-psct-wasm/         # Declarative Dioxus (dioxus + dioxus-web) WASM Web Application
│   │   └── src/
│   │       ├── lib.rs         # mount_dioxus_app() entry point & crate re-exports
│   │       ├── app.rs         # Root Dioxus App, Corpus Filter, Live PSCT Editor & Signals
│   │       ├── bridge.rs      # wasm-bindgen async bridge to IndexedDB (cards-index.bin)
│   │       ├── bootcamp_data.rs # Duelist Bootcamp curriculum & diagram data (33 /bootcamp/*.svg)
│   │       ├── requirements.rs # ResolvedRequirementSet & CardSummary requirement builder
│   │       └── components/
│   │           ├── mod.rs
│   │           ├── card_svg.rs           # CardSvgView RSX component (viewBox="0 0 813 1185")
│   │           ├── card_tile.rs          # Shared CardTileView RSX component for corpus & requirement grids
│   │           ├── psct_inspector.rs     # PsctInspectorView, PsctBlocksView, PsctLeavesView RSX
│   │           ├── duel_board.rs         # DuelBoardView RSX (2D SVG board, scrubber & counters)
│   │           └── requirement_drawer.rs # RequirementDrawerView & CardQueryTreeView RSX
│   └── sync-assets/           # CLI tool for ingesting BabelCDB, release dates, popularity sidecar & oracle checks
│       └── src/
│           ├── main.rs        # CLI entry point & parser/manifest verification gate
│           ├── cdb.rs         # SQLite BabelCDB loader
│           └── pack.rs        # Incremental release dates, popularity.bin sidecar, content hash diffing, optional legacy art packs
├── web/                       # Vite static bootstrap, Service Worker & browser storage bridge
│   ├── index.html             # HTML-first landing page (inline critical Home CSS) + Dioxus mount
│   ├── styles.css             # Lazy-loaded workspace styles & @font-face (app route only)
│   ├── public/
│   │   ├── sw.js              # Artwork + /s10/ Cache Storage Service Worker (copied verbatim by Vite)
│   │   ├── data/              # Generated canonical data (cards-index.bin, popularity.bin, manifest.json; dist adds .zst sidecar)
│   │   ├── fonts/             # Local WOFF2 font subsets (~504 KB, 22 files)
│   │   ├── s10/               # Series-10 card frame/orb/star/icon assets (53 files, ~568 KB)
│   │   ├── bootcamp/          # Bootcamp conceptual SVG diagrams (33 files, ~328 KB)
│   │   └── images/home/       # 13 Home theme screenshot sets (299 files, ~38 MB)
│   └── src/
│       ├── main.ts            # Boot pipeline, staged WASM/index preload, Home theme/loader wiring
│       ├── art-pointer.ts     # YGOPRODeck URL resolver, rate limiter, priority & CacheStorage cache-hit fast path
│       ├── sw-client.ts       # Service Worker registration (/sw.js) & telemetry client
│       ├── index-idb-cache.ts # IndexedDB cards-index.bin / popularity.bin 24h TTL cache layer
│       ├── streaming-progress.ts # Zstd/gzip streaming decompression & loader progress
│       ├── storage-cache.ts   # Storage bridge assembler, grid/hover/s10 preload helpers
│       ├── home-themes.ts     # Home theme selection & responsive <picture> attributes
│       └── home-bridge.ts     # Home image pipeline & fallback helpers
└── tests/
    ├── golden_rulings.rs      # Snapshot tests ("Judge's Hall of Shame" edge cases)
    └── oracle_corpus.rs       # Full-corpus lossless round-trip & CardScripts/OCG oracle validation
```

---

## 4. The 3-Pass PSCT Compiler Pipeline

Every token and AST node stores its exact byte range (`Span { start: usize, end: usize }`) in the original card text. **Invariants**:
- **Lossless Round-Trip**: Concatenating all leaf spans in order reproduces the exact input string byte-for-byte.
- **UTF-8 Safety**: All slicing operates on verified UTF-8 character boundaries (`●`, `①`–`⑩`, `★`, `☆`).

```mermaid
graph TD
    Raw[Raw Card Text] --> Pass1[Pass 1: Quote/Paren-Aware Structural Splitter]
    Pass1 --> Pass2[Pass 2: PSCT Clause & Conjunction Parser]
    Pass2 --> Pass3[Pass 3: Gazetteer NER + Query & Visual Frame Extractor]
    Pass3 --> AST[Typed CardDocument AST]
```

### Pass 1: Structural & OCG Effect Splitter (`splitter.rs`)
1. **Atomic Masking of Quotes and Parentheses**:
   - Scans `"..."` and `(...)` first as atomic regions so internal periods (`.`), colons (`:`), and semicolons (`;`)—such as in `"D.D. Crow"`, `"B.E.S. Big Core"`, `"U.A. Stadium"`, or `"Number 39: Utopia"`—never trigger false sentence or clause splits.
2. **Pendulum Dual-Box Separation**:
   - Splits Pendulum cards into `pendulum_blocks` and `monster_blocks` (either from separate `BabelCDB` fields or `[ Pendulum Effect ]` / `[ Monster Effect ]` markers), numbering effects independently (`Pendulum ①` and `Monster ①, ②`).
3. **Block Classification**:
   - `MaterialLine`: First line of Fusion/Synchro/Xyz/Link monsters (e.g., `"Dark Magician" + 1 Dragon monster`).
   - `SummonCondition`: Non-activated summoning constraints (`Must be Special Summoned...`, `Cannot be Normal Summoned/Set.`).
   - `InherentSummon`: Unclassified summoning procedure (`You can Special Summon this card (from your hand)...` with no `:` or `;`).
   - `NumberedEffect { index: u8, sentences: Vec<ParsedSentence>, bullets: Vec<ModalBullet> }`:
     - Assigns OCG circled numbers (`①`, `②`, `③`...).
     - **Continuation Sentence Grouping**: Sentences starting with continuation markers (`"If you do,"`, `"Their effects are negated"`, `"It cannot attack this turn"`, `"For the rest of this turn..."`, `"Also, after that..."`) are attached to the preceding `NumberedEffect` rather than starting a new effect number.
     - **Modal Bullet Grouping**: Lines starting with `●` attach as child `ModalBullet` branches of the preceding effect header.
   - `RestrictionBlock`: Trailing once-per-turn or once-per-duel clauses (`You can only use this effect of "..." once per turn.`, `You can only activate 1 "..." per turn.`).

### Pass 2: PSCT Clause & Conjunction Parser (`parser.rs`)
For each sentence inside an effect:
1. **Top-Level `:` and `;` Split** (ignoring `:` and `;` inside quotes or parentheses):
   - **`ConditionClause`** (before `:`): Activation condition, trigger timing (`When ... is activated:`, `If this card is Normal or Special Summoned:`), or soft OPT (`Once per turn:`).
   - **`CostOrTargetClause`** (between `:` and `;`, or before `;` if no `:`): Actions paid before the chain link resolves, plus targeting declarations and `(Quick Effect)` badges.
   - **`ResolutionClause`** (after `:` / `;`, or the whole sentence for continuous/unclassified effects).
2. **Resolution Conjunction Segmentation**:
   Splits the `ResolutionClause` on official PSCT conjunctions into a sequence of `ResolutionSubClause` nodes, each tagged with its exact ruling semantics:

| PSCT Conjunction | Timeline | Causal Dependency |
| :--- | :--- | :--- |
| `", and if you do, "` | `Simultaneous` | `ARequiredForB` (If A fails to happen, B does not happen) |
| `", then "` | `Sequential` | `ARequiredForB` (A happens, then B happens if A succeeded) |
| `", also "` | `Simultaneous` | `Independent` (Neither requires the other to succeed) |
| `", also, after that, "` | `Sequential` | `Independent` (A happens, then B happens regardless of A) |
| `" and "` *(within a single verb phrase)* | `Simultaneous` | `AllRequired` (Both required) |

### Pass 3: Gazetteer NER & Disambiguation (`ner.rs`)
1. **Automaton Construction**:
   - Builds an `aho-corasick` automaton with `MatchKind::LeftmostLongest` from all card names in `cards.cdb` and all archetype names (`!setname`) in `strings.conf`.
   - `LeftmostLongest` guarantees `"Toon Dark Magician Girl"` matches as a single span rather than `"Toon"`, `"Dark Magician"`, or `"Dark Magician Girl"`.
2. **Contextual Lookahead Disambiguation (Inside & Outside Quotes)**:
   When a quoted span `"X"` is encountered, the NER engine inspects the tokens immediately before and after `"X"`:

| Context Pattern | Resolved Entity Variant | Ruling Impact |
| :--- | :--- | :--- |
| `"X"` followed by `monster(s)`, `Spell(s)`, `Trap(s)`, `card(s)`, `Fusion Monster`, `Tuner`, etc. | `EntitySpan::Archetype { name, setcode, category_filter }` | Matches archetype members by name/setcode. **Does NOT** count as mentioning card `"X"`. |
| `"X"` ending in `" Token"` | `EntitySpan::Token { name }` | Displays token stats parsed from the surrounding clause. |
| `"X"` ending in `" Counter"` or unquoted `Spell Counter`, `Predator Counter`, etc. | `EntitySpan::Counter { name }` | Tagged as counter entity. |
| `"X"` followed by anything else (e.g., `you control`, `in your GY`, `,`, `.`, `+`, or preceded by `mentions`) | `EntitySpan::Card { id, name }` | Links directly to canonical 8-digit Passcode `id`. Counts as a true card mention! |

---

## 5. Semantic Feature 1: Card Requirement Query Engine (`query.rs`)

### Composable `CardQuery` AST
When Pass 3 encounters a requirement phrase (e.g., `1 Spell/Trap that mentions "Dark Magician"` or `1 Level 4 or lower DARK Spellcaster monster, except "Magician's Rod"`), it builds a serializable `CardQuery`:

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardQuery {
    NamedCard(u32),                          // Exact passcode match (including "always treated as")
    Archetype { name: String, setcode: Option<u16> },
    MentionsCard(u32),                       // Card text contains EntitySpan::Card(id)
    Category(CardCategoryFilter),            // Monster, Spell, Trap, SpellOrTrap, Fusion, Synchro, Xyz, Link, Tuner...
    Attribute(u32),                          // ATTRIBUTE_DARK, ATTRIBUTE_LIGHT, etc.
    Race(u64),                               // RACE_SPELLCASTER, RACE_DRAGON, etc.
    LevelRankLink { op: CmpOp, value: u8 },
    Stat { kind: StatKind, op: CmpOp, value: u32 },
    And(Vec<CardQuery>),
    Or(Vec<CardQuery>),
    Except(Box<CardQuery>, Box<CardQuery>),
}
```

### Official Ruling Rules Enforced by `CardIndex`:
1. **"The Eye of Timaeus" Rule (`MentionsCard` vs. `Archetype`)**:
   - `MentionsCard(46986414)` only returns cards whose parsed AST contains `EntitySpan::Card { id: 46986414 }` (or whose material line explicitly names `"Dark Magician"`).
   - Cards whose text only contains `EntitySpan::Archetype { name: "Dark Magician" }` (such as *The Eye of Timaeus*: `Target 1 "Dark Magician" monster you control`) are **excluded** from `MentionsCard(46986414)`, matching official Konami rulings.
2. **Self-Exclusion When Prompted (`except "..."`)**:
   - Parses `, except "..."` suffixes into `CardQuery::Except(base, NamedCard(excluded_id))`.
3. **Name Replacement Rules**:
   - Cards with unconditional name replacement (`(This card's name is always treated as "Umi".)` / `datas.alias` rule) resolve to the canonical target ID everywhere.
   - Cards with zone-conditional name replacement (`This card's name becomes "Cyber Dragon" while on the field or in the GY`) are indexed separately as `conditional_alias` so UI tooltips can note that they only match on-field/GY queries, not Deck searches.

---

## 6. Semantic Feature 2: Interactive Visual Mechanic Extractor (`visualizer.rs`)

Each `CostOrTargetClause` and `ResolutionSubClause` is analyzed by a semantic frame extractor that maps `[Action Verb] + [Subject / Count] + [Source Zone] + [Destination Zone]` into a sequence of `VisualStep` animations:

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualStep {
    pub timing: StepTiming,               // Condition, Cost, Target, Resolution
    pub conjunction: Option<ConjunctionKind>, // Simultaneous / Sequential
    pub action: ActionKind,               // Move, Negate, ChangeStat, PayLP,Roll/Coin
    pub move_reason: Option<MoveReason>,  // Send, Discard, Tribute, Destroy, Banish, Return, AddToHand, Draw, SpecialSummon, NormalSummon, Set, Attach, Detach
    pub subject_label: String,            // e.g. "Up to 2 Spells/Traps" or "\"Dark Magician\""
    pub query: Option<CardQuery>,         // Optional link to matching cards
    pub count: CountSpec,                 // Exact(1), UpTo(2), All
    pub from_zones: Vec<DuelZone>,        // Hand, Deck, ExtraDeck, MonsterZone, SpellTrapZone, Field, GY, Banished, XyzMaterial
    pub to_zone: Option<DuelZone>,
}
```

### Interactive 2D SVG Duel Board
When a user clicks or hovers over a clause or effect on the card:
- The 2D Duel Board highlights `from_zones` and `to_zone`.
- A card token animates along a bezier path from `from_zones` to `to_zone` with a visual badge indicating `StepTiming` (**COST** vs. **EFFECT**) and `MoveReason` (e.g., `Discard` vs. `Send` vs. `Destroy` vs. `Banish`).
- Conjunctions control playback cadence: `", and if you do, "` plays two transitions simultaneously with a causal link badge; `", then "` plays Step 1 followed sequentially by Step 2.

---

## 7. Declarative Dioxus RSX Component Architecture & Vector SVG Card Renderer (`svg_card.rs` & `ygo-psct-wasm`)

Instead of shipping static raster scans or imperative `innerHTML` string concatenation, the frontend is implemented as a declarative **Dioxus** (`dioxus` + `dioxus-web`) Rust WebAssembly application mounted on `#app`. `svg_card.rs` computes a strongly-typed `CardSvgLayout` model consumed directly by `CardSvgView` (`viewBox="0 0 813 1185"`):

1. **Reactive Dioxus Signals (`app.rs`)**:
   - `card_index: Signal<Rc<CardIndex>>`: In-memory card & archetype index upgraded asynchronously from `IndexedDB` (`/data/cards-index.bin` / `.zst` 24h TTL cache).
   - `editor_card: Signal<CardData>`: Live-editable card metadata (Name, Frame Type, Attribute, Race, Level/Rank/Link Rating, ATK/DEF, Pendulum Scales, Link Markers, Raw PSCT Textarea) recompiled on every edit.
   - `active_step_idx: Signal<Option<usize>>` & `active_step_range: Signal<(usize, usize)>`: Synchronizes clause highlighting between `CardSvgView`, `PsctInspectorView`, and `DuelBoardView`.
   - `active_conjunction: Signal<Option<ConjunctionKind>>`: Synchronizes PSCT conjunction badges with the Conjunction Ruling Reference matrix.
   - `active_query: Signal<Option<ActiveRequirementQuery>>`: Synchronizes clicked entity spans (`EntitySpan::Card`, `EntitySpan::Archetype`, `EntitySpan::Requirement`) and visual step filters with `RequirementDrawerView`.
   - `art_urls: Signal<HashMap<u32, String>>`: Resolves remote cropped artwork URLs (`https://images.ygoprodeck.com/images/cards_cropped/{id}.jpg`) via `art-pointer.ts`; requests are priority-gated, rate-limited to 15 cards/s, coalesced in-flight, and cached by the Service Worker in Cache Storage (`ygo-ygoprodeck-artwork-v1`).
2. **Dynamic SVG Frame Geometry & Palettes (`CardSvgView`)**:
   - **Normal Monster**: Classic parchment yellow (`#D5B56E`).
   - **Effect Monster**: Effect orange (`#C87543`).
   - **Ritual Monster**: Ritual sky-blue (`#5B84B8`).
   - **Fusion Monster**: Fusion violet (`#7D5296`).
   - **Synchro Monster**: Synchro platinum-white (`#E6E8EB`).
   - **Xyz Monster**: Deep space black (`#1C1E24`) with left-aligned Rank stars (`#F4C430`).
   - **Pendulum Monster**: Top half matches base monster type; bottom half blends into Pendulum teal-green (`#2E8B78`), widening the artwork viewport (`x: 55, y: 210, w: 703, h: 525`), adding Left/Right Pendulum Scale diamonds, and rendering a dedicated Pendulum `<foreignObject>` box above the Monster lore box.
   - **Link Monster**: Cyber dark-blue (`#1E4C8A`) with 8 interactive directional Link Arrow SVG `<polygon>` elements toggled directly by the `card.def` Link Marker bitmask (`LINK_MARKER_BOTTOM_LEFT` through `LINK_MARKER_TOP_RIGHT`), and `LINK-N` rendered in place of `DEF`.
   - **Spell Card**: Spell teal (`#1D8274`) with Property emblem (`Normal`, `Quick-Play ⚡`, `Continuous ∞`, `Equip +`, `Field ✦`, `Ritual 🔥`).
   - **Trap Card**: Trap magenta (`#9E336E`) with Property emblem (`Normal`, `Continuous ∞`, `Counter ↩`).
3. **`<foreignObject>` Interactive PSCT Lore Box & Center-Stage `PsctInspectorView`**:
   - Both `CardSvgView` and `PsctInspectorView` render `PsctBlocksView`, `PsctSentenceView`, and `PsctLeavesView` via Dioxus `rsx!`.
   - `PsctInspectorView` (Effect Breakdown) is rendered permanently at center stage inside `.hero-card-overview-card`, eliminating redundant plain-text lore boxes while keeping structured OCG `①`/`②`/`③` effects, modal `●` bullets, Condition (`:`), Cost/Target (`;`), Conjunctions, interactive entity chips (`"Dark Magician"`, `"Dark Magician" monster`, Tokens, Counters), and the Timing Words Guide visible across all workspace tabs.
4. **Segmented Workspace Tabs: Related Cards (`RequirementDrawerView`) & Board Playthrough (`DuelBoardView`)**:
   - The segmented tab bar (`.seg-tabs-group`) orders **Related Cards** (`WorkspaceTab::Matches`, default active tab) first and **Board Playthrough** (`WorkspaceTab::Board`) second (with **Custom Card** `WorkspaceTab::Studio` appearing third when in custom card studio mode).
   - `RequirementDrawerView` evaluates `CardQuery` directly against `CardIndex` in Rust/WASM, renders the recursive `CardQueryTreeView` AST, explains *The Eye of Timaeus* ruling, and displays matching cards with rate-limited YGOPRODeck artwork thumbnails (Service Worker cached).
   - `DuelBoardView` renders the 9 duel zones with live reactive card counters, animated quadratic Bezier `<path>` movement arcs (`<animateMotion>`), and step scrubber controls (`◀ Prev`, `▶ Animate Steps / ⏸ Pause`, `Next ▶`, and conjunction-grouped frame pills).

---

## 8. Zero-Cost GitHub Pages Storage, Client Caching & PWA Status

### Hosting Constraints
- GitHub Pages is free, fronted by Fastly CDN, and limits the site to **1 GB total / 100 MB per file**.
- GitHub Pages does **not** support custom response headers (`Cache-Control`, `_headers`, etc.); default HTTP caching is short-lived, so durable caching policy must live in the Service Worker / Cache Storage / IndexedDB layers.
- `web/index.html` and `web/dist/404.html` are byte-identical: SPA deep links such as `/card/37818794`, `/studio`, and `/bootcamp` render from `404.html` (HTTP 404 on direct navigation). Offline shell/navigation handling is not yet implemented.
- Deploys are produced by `.github/workflows/sync-cards.yml` (weekly + on push), which runs `sync-assets`, `bun run build:wasm`, and `bun run build` before uploading `web/dist`.

### Current File Layout on GitHub Pages (`web/dist`)
```text
/index.html + /404.html          # Inline critical Home CSS + Dioxus mount; ~93 KB each
/site.webmanifest                # PWA manifest (icons: favicon.svg, icon-192.png, icon-512.png)
/sw.js                           # Copied verbatim from web/public/sw.js
/assets/index-<hash>.js          # Main bootstrap (~51 KB)
/assets/storage-cache-<hash>.js  # Lazy workspace bridge (~67 KB)
/assets/styles-<hash>.css        # Lazy workspace styles + @font-face (~360 KB)
/assets/ygo_psct_wasm-<hash>.js  # wasm-bindgen glue (~56 KB)
/assets/ygo_psct_wasm_bg-<hash>.wasm       # ~4.6 MB raw (emitted)
/assets/ygo_psct_wasm_bg.wasm-<hash>.zst   # ~1.3 MB Zstandard sidecar (fetched at runtime)
/data/cards-index.bin            # ~5.4 MB raw binary (snapshot header v3; release_date u16)
/data/cards-index.bin.zst        # ~765 KB Zstandard sidecar generated at build by Vite plugin
/data/popularity.bin             # ~111 KB YPOP v1 + M2-B sidecar (8 bytes/card)
/data/manifest.json              # ~824 KB build/CI metadata; not fetched at runtime
/fonts/*.woff2                   # 22 subset files (~504 KB), loaded lazily on app route
/s10/*                           # 53 card frame/orb/star/icon assets (~568 KB)
/bootcamp/*.svg                  # 33 conceptual diagrams (~328 KB), loaded per lesson
/images/home/*                   # 299 AVIF/WebP screenshots across 13 themes (~38 MB)
```

### Current Client Caching & Storage Layers

| Layer | Key / Name | Contents & Policy |
|---|---|---|
| Browser HTTP cache | URLs | Short-lived GitHub Pages default caching for HTML, hashed assets, public files |
| IndexedDB (`ygo-psct-index-db`, store `index-blobs`) | `cards-index-r13-v3` | Decompressed `ArrayBuffer` of `cards-index.bin`; 24h TTL; after expiry revalidates with `If-None-Match` / `If-Modified-Since`; stale fallback on error; validates snapshot header v3 |
| IndexedDB | `popularity-sidecar-v3` | Raw `popularity.bin` buffer; 24h TTL; unconditional full refetch after expiry; stale fallback on error |
| Cache Storage (`ygo-ygoprodeck-artwork-v1`) | Remote artwork URLs | Service Worker cache-first for `images.ygoprodeck.com`; in-flight coalescing; validates `image/*` content-type (opaque responses accepted); no expiry/LRU cap |
| Cache Storage (`ygo-s10-assets-v1`) | `/s10/*` requests | Service Worker cache-first for Series-10 card sprites |
| `localStorage` | `ygo-ygoprodeck-cached-urls-v1` | Cached artwork URL index reconciled with Cache Storage by `YgoProDeckRateLimiter` |
| `localStorage` | `ygo:home-theme`, browse session, `ygo_bootcamp_progress_v1` | Home theme session selection, explorer browse state, Bootcamp progress |
| In-memory | Promises/signals | Compiled WASM module, decoded card index, popularity buffer, rate-limiter queues |

`web/src/index-idb-cache.ts` is the sole IndexedDB data cache today. `web/src/streaming-progress.ts` streams Zstandard (`fzstd`) or gzip (`DecompressionStream`) responses, prefers `/data/cards-index.bin.zst` with 404 fallback to `/data/cards-index.bin`, and reports `X-Raw-Content-Length`-based progress. `manifest.json` is generated for build/CI metadata (version, card count, archetype count, `content_hashes`, `release_dates`, chunk count) and is **not fetched by the client at runtime**.

### Artwork Loading & Rate Limiting (`web/src/art-pointer.ts`, `web/public/sw.js`)
- Card artwork is fetched from `images.ygoprodeck.com` (`/images/cards_cropped/{id}.jpg` preferred, `/images/cards/{id}.jpg` fallback) using the card ID; the local `art-{n}.pack` + HTTP `206 Range` path is **not used by the current pipeline** (see §9).
- `YgoProDeckRateLimiter` enforces **15 cards/second** (`67 ms` minimum spacing), URL deduplication, in-flight coalescing, and a 256-request page budget. Elements are scheduled by visibility-gated priority tiers (`Hero` > `Hover` > `Browse` > `TileVisible` > `TileDeferred`); off-screen deferred tiles make zero network dispatches. Cache Storage hits bypass the rate limiter entirely.
- `web/public/sw.js` intercepts `images.ygoprodeck.com` (no-cors opaque fetch, cache-first, in-flight map) and own-origin `/s10/*` (cache-first), exposes telemetry via `GET_SW_TELEMETRY`, calls `skipWaiting()` on install and `clients.claim()` on activate, and deletes legacy `ygo-art-*`, `ygo-frames-*`, and older `ygo-s10-assets-*` caches.
- Registration happens in `web/src/sw-client.ts` (`ensureArtServiceWorkerReady()`), scheduled from `storage-cache.ts` only after the app mounts (`scheduleArtServiceWorkerOnce()` in `main.ts`) or during Tier-4 `/s10/` warming; Home-only visits do not currently register the Service Worker.

### Tiered Loading & Home Behavior
- **Home**: HTML-first with inline critical CSS and system/UI fonts; one of 13 themes is selected per session (sessionStorage), hero AVIF is preloaded, and chapter screenshots use deferred `<picture>` elements with a 2-deep priority pipeline and fallbacks. After `window.load` + paint + Home images settle, a staged low-priority background preload fetches WASM, then `cards-index.bin.zst`, then `popularity.bin` unless `Save-Data`/2G is detected; interacting with an app launcher promotes the preload to `high` priority.
- **App**: `main.ts` dynamically imports `styles.css` and `storage-cache.ts`, awaits WASM + card index behind `#app-loader`, then triggers a Tier-4 idle `/s10/` warmup (33 assets, 3 per idle slice) gated on fonts, hero idleness, visible tiles, Service Worker readiness, and `Save-Data`/2G.

### Current PWA Status & Known Gaps
- `site.webmanifest` exists (`display: standalone`, icons, theme colors), but the app is **not offline-viable today**: the Service Worker does not cache the shell, hashed JS/CSS/WASM, `/data/*`, fonts, bootcamp SVGs, or Home theme images, and does not intercept navigations; Home visits never register it.
- Caching is fragmented across IndexedDB, Cache Storage, `localStorage`, and HTTP cache; data freshness relies on 24h TTL polling (unconditional for `popularity.bin`); the artwork cache has no eviction/size cap; `skipWaiting()` + `clients.claim()` can mix releases; and SW telemetry still contains obsolete range-era fields.
- Planned remediation is tracked in Beads epic `YGOCardCompiler-5oj` (generated Service Worker + asset catalog/release IDs, shell precache and offline navigation, unified Cache Storage with release-aware change detection, offline UX/storage governance, and validation gates).

### Multi-Mode Card Sorting & Unified Popularity Architecture
`CardIndex` and `RequirementDrawerView` support 8 sort fields (`Popularity`, `ReleaseDate`, `Name`, `Atk`, `Def`, `LevelRankLink`, `Scale`, `Centrality`) in both ascending and descending directions:
1. **Static Release Dates (`CardData.release_date: u16`)**:
   - Stored as days since `1999-01-01` (`min_nonzero(tcgRelease, ocgRelease, release)`) in `AssetManifest.release_dates` and baked into `CardData`, with incremental lookup (`konamiID[$in]=...`) for newly added cards and `u16::MAX` for 9-digit pre-release IDs (`> 100_000_000`).
2. **Unified Weekly Multi-Format Popularity Sidecar (`/data/popularity.bin`)**:
   - Computed during the weekly `sync-assets` run from four 24h-TTL cached upstream feeds: YuGiOhMeta TCG/OCG tournament popularity (`data/ym-pop-cache.json`), Master Duel Meta `popRank` (`data/mdm-pop-cache.json`), Master Duel Meta card availability/banlist/rarity (`data/mdm-meta-cache.json`), and full-corpus YGOPRODeck `misc=yes` metadata (`data/ygo-misc-cache.json`, including `viewsweek`, `views`, `upvotes`, `staple`, `banlist_info`, `formats`, `md_rarity`, and deterministic recency/activity-gated `card_prices`).
   - Combines TCG, Master Duel, and OCG tournament curves using a **Format Dominance Blend** (`0.65 * max(tcg, mdm) + 0.35 * mean(tcg, mdm) + 0.10 * ocg`) plus TCG deck-diversity, Genesys points, TCG Limited/Semi-Limited banlist bonuses, and YGOPRODeck activity/market signals so TCG-only releases, MD-banned staples, and leading-indicator OCG cards are ranked accurately alongside dual-format staples across 100% of the corpus.
   - Stored separately from `cards-index.bin` in the `YPOP` v1 + `M2-B` binary format (**~111 KB**, 8 bytes/card: 6-byte `(card_id: u32, pop_rank: u16)` entry + 2-byte little-endian `u16` `CardMetaFlags` trailer carrying `tcg_ban`, `ocg_ban`, `is_staple`, `psct_cohort`, `md_available`, `md_ban`, and `md_rarity`) so weekly popularity and Master Duel banlist/rarity refreshes never invalidate the card index.
3. **24h Client IndexedDB Caching (`web/src/index-idb-cache.ts`)**:
   - Fetches `/data/cards-index.bin.zst` (404 fallback `/data/cards-index.bin`) into IndexedDB key `cards-index-r13-v3` (decompressed `ArrayBuffer`, 24h TTL, `If-None-Match` / `If-Modified-Since` revalidation, stale-on-error fallback, snapshot header v3 validation).
   - Fetches `/data/popularity.bin` and caches the raw sidecar buffer under `popularity-sidecar-v3` with a 24h (`86,400,000` ms) TTL and stale-on-error offline fallback (no conditional headers; full refetch after TTL), with **no live client-side YGOPRODeck overlay fetches**.

### `cards-index.bin` Schema
`cards-index.bin` is a little-endian binary snapshot whose first `u32` is the schema version (`EXPECTED_INDEX_SNAPSHOT_VERSION = 3` in `web/src/index-idb-cache.ts`; `main.ts` cross-checks the WASM's expected snapshot version). Entries include card metadata, PSCT text, release dates (`u16` days since 1999-01-01), and an optional legacy artwork pointer:
```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtPointer {
    pub chunk_id: u8,   // legacy: /data/art-{chunk_id}.pack
    pub offset: u32,    // legacy: byte offset inside art-{chunk_id}.pack
    pub length: u32,    // legacy: byte length of the WebP image
}
```
The current CI workflow does **not** pass `--art-dir`, so `sync-assets` clears artwork pointers and writes `manifest.chunk_count = 0`; no `art-*.pack` files are produced, and the client resolves remote `images.ygoprodeck.com` URLs from card IDs. The legacy art-pack/Range path remains in `sync-assets` only for explicit `--art-dir` runs.

At runtime the WASM engine loads the decoded index into RAM, so card lookups are local and require zero index round-trips.

---

## 9. Continuous Card Ingestion Pipeline (`sync-assets`)

A weekly GitHub Action (`.github/workflows/sync-cards.yml`) runs `cargo run --release --bin sync-assets -- --cdb-dir ... --strings-conf data/strings.conf --strings-delta data/strings-delta.conf --output-dir web/public/data --summary-json target/sync-summary.json`:

1. **Fetch Upstream Metadata**:
   - Downloads the latest `cards.cdb` and `strings.conf` from `ProjectIgnis/BabelCDB` (plus `strings-delta.conf` from `ProjectIgnis/DeltaBagooska`).
   - Parses `!setname 0x...` lines from `strings.conf` so brand-new archetypes are automatically registered in the NER engine with zero code changes.
2. **Content-Hash Diffing & Pre-Release ID Migration**:
   - Computes a per-card content hash (`name + type + atk + def + level + race + attribute + setcode + desc`) stored in `manifest.json` (`content_hashes`, version 7).
   - Detects `added_ids` (new cards) and `updated_ids` (PSCT errata/reprints).
   - **Pre-Release Migration**: When a 9-digit pre-release ID (`> 100_000_000`) is replaced by an official 8-digit Passcode with the exact same card name, migrates any legacy artwork pointer/metadata to the new Passcode.
3. **Data Outputs**:
   - Writes `web/public/data/cards-index.bin` (snapshot header v3), `web/public/data/popularity.bin` (`YPOP` v1 + `M2-B` sidecar computed from cached upstream feeds), and `web/public/data/manifest.json` (version 7, card/archetype counts, `content_hashes`, `release_dates`, optional `art_pointers`, `chunk_count`).
   - The workflow does **not** pass `--art-dir`, so no `art-{n}.pack` files are emitted and `chunk_count = 0`; artwork is fetched from `images.ygoprodeck.com` at runtime. The `pack_missing_artworks` / `art-*.pack` code path in `crates/sync-assets/src/pack.rs` is legacy and only runs when `--art-dir` is explicitly supplied.
4. **Build-Time Sidecars & Asset Emission**:
   - After `sync-assets`, the workflow builds the WASM module (`wasm-opt -Oz`, Zstandard sidecar via `bun run build:wasm`) and runs Vite (`bun run build`). The Vite `ygoStaticDataPlugin` generates `dist/data/cards-index.bin.zst` and the hashed `.wasm.zst` sidecar, inlines critical Home CSS, and copies `web/public` assets (`fonts`, `s10`, `bootcamp`, `images/home`, `sw.js`, `data`).
5. **Automated Parser & Ruling Gate**:
   - Runs the workspace and frontend test gates before publishing.
   - If a new card introduces an unrecognized PSCT phrase, the parser gracefully falls back to `Clause::Unclassified` (so the card still renders cleanly) and reports it through the sync summary/oracle workflow.
6. **Deployment**:
   - Uploads `web/dist` to GitHub Pages. `web/public/sw.js` is copied verbatim today; the planned generated Service Worker and asset catalog are tracked in epic `YGOCardCompiler-5oj`.

---

## 10. Ruling-Accurate Testing Strategy

### Layer 1: Lossless Round-Trip & Property-Based Fuzzing (`proptest`)
- **Byte-Exact Reconstruction**: For every card in `cards.cdb` and every fuzzed string (containing nested quotes `"..."`, parentheses `(...)`, multi-byte UTF-8 symbols `●`, `①`, `★`, and colons/semicolons inside quotes), concatenating all AST leaf tokens must equal the exact input string.

### Layer 2: The "Judge's Hall of Shame" Golden Suite (`tests/golden_rulings.rs`)
Explicit unit and snapshot tests locking down notorious Yu-Gi-Oh! text and ruling edge cases:
1. **Punctuation Inside Card/Archetype Names**:
   - *"D.D. Crow"*, *"B.E.S. Big Core"*, *"U.A. Mighty Slugger"*, *"Number 39: Utopia"*, *"!?"*, *"7"*.
   - Asserts zero false sentence splits on `.` and zero false condition splits on `:`.
2. **Archetype vs. Card Mention ("The Eye of Timaeus" Rule)**:
   - *The Eye of Timaeus* (`Target 1 "Dark Magician" monster`) -> `EntitySpan::Archetype("Dark Magician")`. Must **not** match `CardQuery::MentionsCard(46986414)`.
   - *Soul Servant* / *Dark Magical Circle* / *Magicians' Souls* -> `EntitySpan::Card(46986414)`. **Must** match `CardQuery::MentionsCard(46986414)`.
3. **Longest-Match Prefix Disambiguation**:
   - `"Toon Dark Magician Girl"` vs. `"Dark Magician Girl"` vs. `"Dark Magician"` vs. `"Dark Magic Attack"`.
4. **Cost (`;`) vs. Effect Timing (Visual & Ruling Accuracy)**:
   - *Twin Twisters* (`Discard 1 card, then target up to 2 Spells/Traps on the field; destroy them.`) -> Discard has `StepTiming::Cost`.
   - *Dark World Dealings* (`Each player draws 1 card, then each player discards 1 card.`) -> Discard has `StepTiming::Resolution` with `ConjunctionKind::Then`.
5. **The 4 PSCT Conjunctions**:
   - Verifies exact parsing of `, and if you do,`, `, then`, `, also`, and `, also, after that`.
6. **Inherent Summon vs. Activated Summon**:
   - *Cyber Dragon* (`you can Special Summon this card (from your hand).`) -> `Block::InherentSummon` (no Chain).
   - *Magicians' Souls* (`: You can Special Summon this card from your hand`) -> `Block::NumberedEffect` with Condition/Cost/Resolution.
7. **Multi-Sentence Single Effect & Modal Bullets (`●`)**:
   - Continuation sentences (`"If you do, ..."`, `"Their effects are negated."`) stay grouped under the same `①` effect number.
   - Modal `●` choices nest inside their parent effect.

### Layer 3: Offline Oracle Differential Validation (`tests/oracle_corpus.rs`)
- **OCG `① ② ③` Effect Count Oracle**: Compares the count of `NumberedEffect` blocks produced from English TCG text against the explicit `①`, `②`, `③` markers in official Japanese OCG text.
- **Project Ignis `CardScripts` Metadata Oracle**: Scans `s.listed_names`, `s.listed_series`, and `CATEGORY_*` flags from `CardScripts` to verify our NER `"mentions X"` index, archetype extraction, and `VisualStep` categories across the full 13,500-card corpus.
