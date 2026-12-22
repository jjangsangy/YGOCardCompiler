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
   - Generates scalable vector Yu-Gi-Oh! cards (`viewBox="0 0 813 1185"`) for every card frame type (Normal, Effect, Ritual, Fusion, Synchro, Xyz, Pendulum, Link, Spell, Trap), combining priority-gated cropped artwork fetched directly from `images.ygoprodeck.com` (rate-limited to 15 cards/s and served by the browser HTTP cache, with placeholder fallback) with an interactive HTML/CSS `<foreignObject>` lore box.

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
        Gate --> Manifest["manifest.json (~824 KB build/CI metadata only)"]
    end

    subgraph Pages["GitHub Pages Static Hosting (Fastly CDN, $0 Cost)"]
        IndexBin --> GH_Index["/data/cards-index.bin (fallback) + build-time .zst (~765 KB)"]
        PopBin --> GH_Pop["/data/popularity.bin"]
        Vite["Vite build: inline critical Home CSS, hashed /assets/*, generated sw.js + release.json"] --> GH_Assets["/index.html, /404.html, /release.json, /sw.js, /assets/*, /fonts/*, /s10/*, /bootcamp/*, /images/home/*"]
        WASM_Build["ygo-psct-wasm (wasm-opt -Oz)"] --> GH_WASM["/assets/ygo_psct_wasm_bg.wasm-*.zst (~1.3 MB; raw .wasm stripped)"]
    end

    subgraph Browser["Browser Client (Dioxus 0.7 + dioxus-web VirtualDOM)"]
        GH_WASM --> Engine["Dioxus Rust WASM App & 3-Pass Compiler"]
        GH_Index -->|"SW Cache Storage (release/revision-aware; legacy IDB fallback)"| Engine
        GH_Pop -->|"SW Cache Storage (release/revision-aware)"| Engine
        Art["images.ygoprodeck.com cropped/full artwork"] -->|"15 cards/s rate limit + browser HTTP cache (no SW storage)"| ArtLoader["YgoProDeckRateLimiter / artwork loader"]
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
├── web/                       # Vite static bootstrap, generated Service Worker & browser storage bridge
│   ├── index.html             # HTML-first landing page (inline critical Home CSS) + Dioxus mount
│   ├── styles.css             # Lazy-loaded workspace styles & @font-face (app route only)
│   ├── scripts/
│   │   ├── pwa-build.ts       # Build-time catalog/release model, release.json & sw.js generator plugin
│   │   └── pwa-dist-check.ts  # CI gate: catalog, precache budget, manifest/icons, 404 parity & payload checks
│   ├── public/
│   │   ├── data/              # Generated canonical data (cards-index.bin, popularity.bin, manifest.json build/CI metadata; dist adds .zst sidecars and removes manifest.json)
│   │   ├── fonts/             # Local WOFF2 font subsets (~504 KB, 22 files)
│   │   ├── s10/               # Series-10 card frame/orb/star/icon assets (53 files, ~568 KB)
│   │   ├── bootcamp/          # Bootcamp conceptual SVG diagrams (33 files, ~328 KB)
│   │   └── images/home/       # 13 Home theme screenshot sets (298 files, ~38 MB)
│   └── src/
│       ├── main.ts            # Boot pipeline, staged WASM/index preload, Home theme/loader wiring
│       ├── pwa-ux.ts          # Topbar Online/Install/Update/data-update/storage-pressure UX controller
│       ├── boot-error.ts      # Friendly boot error copy/sanitization
│       ├── art-pointer.ts     # YGOPRODeck URL resolver, 15/s rate limiter, priority tiers, browser-HTTP-cache URL hints
│       ├── sw-client.ts       # Early SW registration (/sw.js, updateViaCache none), update-state gating, release/telemetry/warm client
│       ├── sw/                # Shared protocol constants, storage governance, update adoption & service-worker.template.js source
│       ├── index-idb-cache.ts # SW Cache Storage data client with legacy IndexedDB fallback bridge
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
   - `card_index: Signal<Rc<CardIndex>>`: In-memory card & archetype index upgraded asynchronously through the generated Service Worker's release-aware Cache Storage (`/data/cards-index.bin.zst`, raw fallback; legacy IndexedDB fallback only when no SW cache is available).
   - `editor_card: Signal<CardData>`: Live-editable card metadata (Name, Frame Type, Attribute, Race, Level/Rank/Link Rating, ATK/DEF, Pendulum Scales, Link Markers, Raw PSCT Textarea) recompiled on every edit.
   - `active_step_idx: Signal<Option<usize>>` & `active_step_range: Signal<(usize, usize)>`: Synchronizes clause highlighting between `CardSvgView`, `PsctInspectorView`, and `DuelBoardView`.
   - `active_conjunction: Signal<Option<ConjunctionKind>>`: Synchronizes PSCT conjunction badges with the Conjunction Ruling Reference matrix.
   - `active_query: Signal<Option<ActiveRequirementQuery>>`: Synchronizes clicked entity spans (`EntitySpan::Card`, `EntitySpan::Archetype`, `EntitySpan::Requirement`) and visual step filters with `RequirementDrawerView`.
   - `art_urls: Signal<HashMap<u32, String>>`: Resolves remote cropped artwork URLs (`https://images.ygoprodeck.com/images/cards_cropped/{id}.jpg`) via `art-pointer.ts`; requests are priority-gated, rate-limited to 15 cards/s, and coalesced in-flight. Image bytes are loaded directly from `images.ygoprodeck.com` through the browser HTTP cache (never Cache Storage); failed/offline uncached images degrade to the placeholder fallback.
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
   - `RequirementDrawerView` evaluates `CardQuery` directly against `CardIndex` in Rust/WASM, renders the recursive `CardQueryTreeView` AST, explains *The Eye of Timaeus* ruling, and displays matching cards with rate-limited YGOPRODeck artwork thumbnails (browser HTTP cache with placeholder fallback).
   - `DuelBoardView` renders the 9 duel zones with live reactive card counters, animated quadratic Bezier `<path>` movement arcs (`<animateMotion>`), and step scrubber controls (`◀ Prev`, `▶ Animate Steps / ⏸ Pause`, `Next ▶`, and conjunction-grouped frame pills).

---

## 8. Zero-Cost GitHub Pages Storage, Client Caching & PWA Architecture

### Hosting Constraints & Verified Delivery Headers
- GitHub Pages is free, fronted by Fastly CDN, and limits the site to **1 GB total / 100 MB per file**. There is no custom-header configuration (`Cache-Control`, `_headers`, etc.).
- Production header audit (2026-12-19, `https://ygocardcompiler.site`, prior release deployment): HTML, JS, CSS, `/data/*`, `/sw.js`, and `.zst` payloads were served with `Cache-Control: max-age=600`, `Vary: Accept-Encoding`, and transparent `Content-Encoding: gzip` (including gzip wrapping of `.zst` files on the wire); gzip-encoded responses carry weak ETags while WOFF2 fonts and WebP/AVIF images were served uncompressed with strong ETags. `/data/manifest.json` still existed in that older deployment and was served; the current build removes it from `dist` and the dev/preview `/data/*` middleware refuses it.
- Because the browser HTTP cache is short-lived (`max-age=600`), durable caching policy lives in the generated Service Worker's Cache Storage (plus a legacy IndexedDB fallback bridge). Build-time compressed sidecars ensure binary payloads are compact even on hosts without per-extension server configuration: `/data/cards-index.bin.zst` and hashed `ygo_psct_wasm_bg.wasm-*.zst` are Zstandard payloads (decompressed in-browser via `fzstd` / `DecompressionStream`), while `/data/cards-index.bin` remains the raw fallback and `/data/popularity.bin` is gzip-compressed by GitHub Pages.
- `web/dist/index.html` and `web/dist/404.html` remain byte-identical SPA shells: once the Service Worker is installed, same-origin navigation requests are answered HTTP 200 from the cached `/index.html` shell (including cold deep links such as `/card/37818794`, `/studio`, `/bootcamp`, and `/bootcamp/{chapter}/{lesson}`).
- Deploys are produced by `.github/workflows/sync-cards.yml` (weekly + on push), which runs `sync-assets`, `bun run build:wasm`, `bun run build`, and `bun run pwa:check` before uploading `web/dist`. `.github/workflows/ci.yml` runs the same PWA dist validation gate on every push/PR.

### File Layout on GitHub Pages (`web/dist`)
```text
/index.html + /404.html          # Byte-identical SPA shell with release marker + inlined critical Home CSS; ~111 KB each
/site.webmanifest                # PWA manifest (192/512 any + maskable icons, screenshots, shortcuts)
/release.json                    # Compact release descriptor: releaseId, schema versions, data revisions, assetCount
/sw.js                           # Generated at build from web/src/sw/service-worker.template.js + inlined catalog/releaseId
/assets/index-<hash>.js          # Main bootstrap (~88 KB)
/assets/storage-cache-<hash>.js  # Lazy workspace bridge (~68 KB)
/assets/styles-<hash>.css        # Lazy workspace styles + @font-face (~373 KB)
/assets/ygo_psct_wasm-<hash>.js  # wasm-bindgen glue (~58 KB)
/assets/ygo_psct_wasm_bg.wasm-<hash>.zst   # ~1.3 MB Zstandard sidecar (fetched at runtime; raw .wasm is stripped)
/data/cards-index.bin            # ~5.4 MB raw binary fallback (snapshot header v3; gzip-compressed on Pages)
/data/cards-index.bin.zst        # ~766 KB Zstandard sidecar generated at build by Vite plugin
/data/popularity.bin             # ~111 KB YPOP v1 + M2-B sidecar (8 bytes/card; gzip-compressed on Pages)
/fonts/*.woff2                   # 22 subset files (~504 KB), loaded lazily on app route
/s10/*                           # 53 card frame/orb/star/icon assets (~568 KB)
/bootcamp/*.svg                  # 33 conceptual diagrams (~328 KB), loaded per lesson
/images/home/*                   # 298 AVIF/WebP screenshots across 13 themes (~38 MB)
```
`web/public/data/manifest.json` (~824 KB) remains build/CI metadata in `web/public/data/` (used by `sync-assets` diffs, weekly artifacts, and CI) but is **never emitted to `dist`**: the PWA build plugin deletes `dist/data/manifest.json` and `pwa-build`/middleware reject it from the runtime path. The Vite build strips the dead raw `.wasm` emission from the wasm-bindgen glue (runtime always initializes from the hashed `.zst` sidecar), removes host junk files (`.DS_Store`, `Thumbs.db`), and keeps the raw `cards-index.bin` fallback for environments where `.zst` decoding or fetch fails.

### Build-Time Asset Catalog & Release Model (`web/scripts/pwa-build.ts`)
- Vite's post-build PWA plugin walks `dist/` in sorted order, normalizes root-relative URLs, classifies every asset (`shell`, `shell-asset`, `js`, `css`, `wasm`, `font`, `s10`, `bootcamp`, `home-image`, `data`), and records each file's SHA-256 content hash truncated to a 16-hex revision plus exact byte size.
- The deterministic `releaseId` is derived from sorted `(url, hash)` pairs seeded with the rendered Service Worker template and the SW protocol / release schema / data schema / index snapshot versions, so any content, template, or schema change invalidates the release automatically.
- The plugin injects `<meta name="ygo-pwa-release" content="<releaseId>">` into `/index.html` and `/404.html` (post-hoc hashes/revisions are recomputed after injection), writes compact `dist/release.json`, and renders `dist/sw.js` with inlined `RELEASE_ID` and `ASSET_CATALOG`.
- Default precache is strictly limited to the shell (`/index.html`) plus root shell assets (manifest/icons/logos) and hashed `/assets/*.js`/`.css`; a 1,500,000-byte budget is enforced. Forbidden precache classes/prefixes (`home-image`, `wasm`, `data`, `font`, `s10`, `bootcamp`, `/images/home/*`, `/data/*`, `/fonts/*`, `/s10/*`, `/bootcamp/*`, raw/compressed WASM) fail the build.
- `web/scripts/pwa-dist-check.ts` (`bun run pwa:check`) re-parses the generated `dist/sw.js` and asserts: no unresolved template placeholders; valid catalog schema/unique entries/revisions/precache flags; every catalog entry exists with exact byte size **and a SHA-256 content revision matching the actual dist file bytes (16-hex prefix, including marker-injected shell HTML, hashed assets, data, fonts, Bootcamp, `/s10/`, Home images, and the `.wasm.zst` sidecar)**; the `releaseId` recomputed from those actual file hashes plus the rendered SW template/schema/snapshot seed matches `sw.js` and `release.json`; excluded runtime/build URLs (`/sw.js`, `/release.json`, `/data/manifest.json`) are absent; expected shell assets and hashed JS/CSS are precached; no forbidden precache class or budget overrun; `release.json` identity/schema/count/data revisions match `sw.js`; `index.html` and `404.html` are byte-identical, carry the current release marker, and link `/site.webmanifest`; `data/manifest.json`, raw `.wasm`, and host junk are absent; the web manifest id/start/scope/display/icons/screenshots/shortcuts resolve to real assets with matching PNG dimensions and catalog entries; runtime data files exist with valid headers (`cards-index.bin` snapshot v3, Zstandard magic, `YPOP` magic); and the hashed WASM `.zst` sidecar exists with Zstandard magic. Both CI workflows run this gate.

### Cache Taxonomy & Retention Policy

| Layer | Cache / Key | Contents & Policy |
|---|---|---|
| Cache Storage | `ygo-shell-v1-<releaseId>` | Precache of `/index.html` and hashed `/assets/*.js`/`.css` for the current release (plus background-revalidated shell HTML matching the release marker). Navigation serves the cached shell HTTP 200; hashed `/assets/*` is cache-first with MIME/HTML-poison validation and may promote retained chunks from the previous release shell cache. Root shell-asset entries (manifest, icons, logo, favicons) are precached into `ygo-static-assets-v1`, not this cache. Current release plus one previous release shell cache are retained; older superseded `ygo-shell-v1-*` caches are deleted on activate. |
| Cache Storage | `ygo-data-v1` | `/data/cards-index.bin`, `/data/cards-index.bin.zst`, `/data/popularity.bin` keyed by catalog revision + data schema (`?__ygo_data_rev=...&__ygo_data_schema=...`). `/release.json` is checked online at most once every 5 minutes to detect new data revisions (freshness metadata, not eviction TTL); validated new revisions replace old entries, while stale retained bytes stay servable offline between releases. |
| Cache Storage | `ygo-static-assets-v1` | Catalogued `font`, `s10`, `bootcamp`, `home-image`, and root `shell-asset` entries (`/site.webmanifest`, icons, logo, favicons) keyed by revision + release schema (`?__ygo_static_rev=...&__ygo_static_schema=...`). Root `shell-asset` entries are precached during installation; the remaining entries are fetched lazily or warmed by `/s10/` preload, selected Home theme variants, and Bootcamp warmup. Responses are revision-hash/MIME validated; stale-revision/schema bytes are retained offline until a validated replacement is stored, and only definitively invalid entries are pruned. |
| Cache Storage | `ygo-wasm-assets-v1` | Hashed `ygo_psct_wasm_bg.wasm-*.zst` sidecar warmed client/SW side; MIME + Zstandard/WASM magic validated; retained across sessions. |
| Cache Storage | `ygo-pwa-meta-v1` | `__ygo_pwa_release_meta__` (active/previous release identity), `__ygo_pwa_sw_protocol__` (protocol marker for legacy takeover/update coordination), and one-time migration markers. |
| Legacy Cache Storage migrations | `ygo-s10-assets-v1`, `ygo-frames-*`, `ygo-ygoprodeck-artwork-v1`, `ygo-art-*` | Verified legacy `/s10/` and frame caches are migrated into `ygo-static-assets-v1` then deleted; obsolete opaque YGOPro artwork caches (`ygo-ygoprodeck-artwork-v1`, `ygo-art-*`) and the legacy artwork telemetry index are deleted once on activation while valid same-origin caches are preserved untouched. |
| IndexedDB (`ygo-psct-index-db`, store `index-blobs`) | `cards-index-r13-v3`, `popularity-sidecar-v3` | Legacy non-SW fallback bridge only; validated snapshot/header data is used when Cache Storage is unavailable and pruned once the SW cache proves ownership. There is no app-managed TTL expiry for these entries. |
| Browser HTTP cache | `images.ygoprodeck.com` URLs + ordinary page/asset requests | YGOPro artwork is cached here (YGOPro supplies `cache-control: public, max-age=2678400, must-revalidate`); same-origin responses default to GitHub Pages' short-lived HTTP caching and are replaced durably by SW Cache Storage. |
| `localStorage` / `sessionStorage` | `ygo-ygoprodeck-cached-urls-v1`, `ygo:home-theme`, browse session, `ygo_bootcamp_progress_v1`, `ygo:pwa-update-adopted` (sessionStorage) | URL-only hints for previously loaded artwork (never image bytes), Home theme selection, explorer state, Bootcamp progress, and the update-adoption reload-loop guard. |
| In-memory | Promises/signals | Compiled WASM module, decoded card index, popularity buffer, rate-limiter queues, SW telemetry counters. |

**No TTL/LRU/eviction for valid same-origin applications bytes**: valid shell, data, static, WASM, font, `/s10/`, Home, and Bootcamp Cache Storage entries are retained until release/revision/schema supersession replaces them with validated bytes, or a cached entry is definitively corrupt/poisoned. There is no age-based TTL, idle expiry, LRU, entry-count cap, or size-budget eviction; storage pressure gates *new speculative warming* only and never deletes existing valid entries. `DATA_REVALIDATION_INTERVAL_MS = 5 minutes` bounds network descriptor checks, not cache lifetime.

### Update Protocol & Client UX (`web/src/main.ts`, `web/src/sw-client.ts`, `web/src/pwa-ux.ts`)
- `bootstrapApp()` registers `/sw.js` early at scope `/` with `updateViaCache: "none"` for both Home and app routes. Registration is skipped in Vite dev mode, where `/sw.js` serves a self-unregistering stub; `/sw.js` is served `no-store` by both dev/preview middleware.
- New workers precache the shell, then wait: install never calls `skipWaiting()` in normal upgrades. Waiting-worker adoption is event-driven on the same page session: `installWaitingServiceWorkerAdoptionListeners()` subscribes to SW update state, and when a waiting worker appears `scheduleWaitingServiceWorkerAdoption()` immediately runs `adoptWaitingServiceWorkerOnBoot()` (the same check also runs after early registration resolves). Adoption is skipped when offline, when the page release marker already equals `waitingReleaseId`, or when sessionStorage guard `ygo:pwa-update-adopted` already records an attempted activation for that release; otherwise the guard is set, `activateWaitingServiceWorker()` sends `SKIP_WAITING`, and the resulting `controllerchange` reload moves the tab onto the new release shell. Failed activation clears the guard. The `controllerchange` reload ensures a window never continues mixing chunks/data from two releases mid-session.
- The topbar Update control remains available as an explicit user-facing fallback whenever a waiting release is present: clicking it runs the same documented activation path (`SKIP_WAITING` followed by `controllerchange` reload). The one automatic takeover exception is legacy compatibility: if the active worker predates the current SW protocol marker it cannot coordinate an update, so the fully precached new worker takes over once, reloads controlled windows, and deletes obsolete caches. Modern workers coordinate via the persisted protocol marker and `GET_RELEASE_INFO` / telemetry messages without transferring ports to legacy workers.
- Client UI (`pwa-ux.ts`) renders Online/Offline status, deferred `beforeinstallprompt` Install control (capturing the event without calling `preventDefault()`, avoiding Chromium's beforeinstallprompt warning), Update button, data-update notice, and storage-pressure notice inside the topbar slot; status reconciles stale SW offline reports against live `navigator.onLine` and clears false storage-pressure notices by re-checking the live browser estimate.

### Quota-Aware Speculation & Telemetry
- Speculative warming (Bootcamp dependency warmup, selected Home theme responsive variants, runtime data warm, `/s10/` idle preload, hashed WASM warm) is gated by online state, `Save-Data`, `2g`/`slow-2g`, and available storage headroom derived strictly from `navigator.storage.estimate()` (default 2 MB headroom). Quota gates only pause new warming; they never evict valid cached bytes.
- `QuotaExceededError` stops a warm loop and broadcasts `SW_STORAGE_PRESSURE`; pressure is reconciled against the live estimate so healthy storage never shows a false storage-full notice and recovery clears it. `computeQuotaSnapshot` uses raw `usage`/`quota` only — no opaque-response padding heuristics. SW telemetry reports shell/assets/static/s10/bootcamp/homeAssets/data class hits, network counts/bytes, revalidations, stale fallbacks, bypass requests, revision swaps, and quota fields with legacy opaque artwork counters fixed at `0`.

### YGOPro Artwork: Browser HTTP Cache Architecture (`web/src/art-pointer.ts`)
- Card artwork is resolved from card IDs to `https://images.ygoprodeck.com/images/cards_cropped/{id}.jpg` (full image fallback), rate-limited to **15 cards/second** (`67 ms` minimum spacing), deduplicated/coalesced in-flight, and scheduled by visibility priority tiers (`Hero` > `Hover` > `BrowseVisible` > `TileVisible` > `TileDeferred`) with a 256-request page budget.
- YGOPro sends no `Access-Control-Allow-Origin`, so cross-origin `no-cors` responses are opaque. Chromium pads each opaque Cache Storage response to roughly ~7 MB for quota accounting; storing card artwork in Cache Storage would consume hundreds of MB for a small card set. Therefore the Service Worker **does not intercept** `images.ygoprodeck.com`: image bytes are loaded directly and cached by the browser HTTP cache (YGOPro advertises `cache-control: public, max-age=2678400, must-revalidate`, ~31 days).
- Offline behavior is best-effort: images previously held in the browser HTTP cache render normally offline; uncached or failed artwork falls back to the CSS/inline placeholder with no unhandled errors, and `localStorage` holds only URL hints (never bytes). `WARM_ARTWORK` remains a protocol-compatible no-op that performs zero Cache Storage / network IO and reports `skipped`. Zero opaque YGOPro entries are written to Cache Storage.
- One-time policy migration deletes obsolete `ygo-ygoprodeck-artwork-v1` / `ygo-art-*` caches and the legacy artwork telemetry index while preserving valid same-origin shell, data, static, WASM, Bootcamp, and Home caches.
- Tooling decisions intentionally exclude re-hosting, static-packing, proxying, adding a server, transcoding, or third-party optimization for artwork.

### Tiered Loading & Offline Behavior
- **Home**: HTML-first with inline critical CSS and system/UI fonts; one of 13 themes is selected per session (sessionStorage), hero AVIF is preloaded, and chapter screenshots use deferred `<picture>` elements with a 2-deep priority pipeline and fallbacks. After `window.load` + paint + Home images settle, a staged low-priority background preload fetches WASM, then `cards-index.bin.zst`, then `popularity.bin` unless `Save-Data`/2G is detected; interacting with an app launcher promotes the preload to `high` priority. The selected theme's full responsive variant set is warmed into `ygo-static-assets-v1` so a first online Home visit renders offline at any viewport/DPR.
- **App**: `main.ts` dynamically imports `styles.css` and `storage-cache.ts`, awaits WASM + card index behind `#app-loader`, then triggers a Tier-4 idle `/s10/` warmup (33 assets, 3 per idle slice) gated on fonts, hero idleness, visible tiles, Service Worker readiness, `Save-Data`/2G, and quota.
- **Offline Bootcamp**: after one online visit to `/bootcamp`, the client requests `WARM_BOOTCAMP`; the SW verifies online/Save-Data/2G/quota headroom and warms all catalogued `bootcamp`, `s10`, and `font` entries into `ygo-static-assets-v1` (all 33 Bootcamp SVGs plus Series-10 and font dependencies), idempotently. Offline, all 6 module hub routes and all 38 lesson deep links load the cached app shell with HTTP 200 and render with zero network requests; any missing/uncached lesson asset degrades gracefully without blocking layout. Cold offline deep links to `/bootcamp` and `/bootcamp/{chapter}/{lesson}` are served from the cached shell.
- **Offline app routes**: a cold offline navigation to any SPA route is served the cached `/index.html` shell; the app boots from the cached WASM `.zst` sidecar and cached release data (`cards-index.bin.zst`, `popularity.bin`) when those were warmed/fetched on an online visit. Missing runtime bytes show the friendly boot-error UI and preserve valid caches (non-destructive recovery reloads with a cache-busting query param without deleting caches or unregistering the SW).

### Home Media Payload Assessment
- `web/public/images/home` contains 13 themes × 22 files (5 stems at 800w/1600w AVIF+WebP plus hero `effect-breakdown` 3200w AVIF+WebP) plus 12 shared root files: **298 files, ~38 MB**. Only the selected theme's responsive variants plus shared images are warmed into Cache Storage on a Home visit; other themes stay network-only until selected, and home images are never precached at SW install.
- Low-risk cleanup in this ticket removed stray macOS `.DS_Store` metadata files (299 → 298 files) and the build now strips host junk recursively. Recommendation for future payload growth: keep lazy per-theme caching, consider dropping the least-used themes or generating a per-theme manifest/variant subset at build time, and evaluate whether 3200w hero variants are retained only for high-DPI desktop; no large theme deletion was performed here to avoid scope/design regressions.

### Multi-Mode Card Sorting & Unified Popularity Architecture
`CardIndex` and `RequirementDrawerView` support 8 sort fields (`Popularity`, `ReleaseDate`, `Name`, `Atk`, `Def`, `LevelRankLink`, `Scale`, `Centrality`) in both ascending and descending directions:
1. **Static Release Dates (`CardData.release_date: u16`)**:
   - Stored as days since `1999-01-01` (`min_nonzero(tcgRelease, ocgRelease, release)`) in `AssetManifest.release_dates` and baked into `CardData`, with incremental lookup (`konamiID[$in]=...`) for newly added cards and `u16::MAX` for 9-digit pre-release IDs (`> 100_000_000`).
2. **Unified Weekly Multi-Format Popularity Sidecar (`/data/popularity.bin`)**:
   - Computed during the weekly `sync-assets` run from four 24h-TTL cached upstream feeds: YuGiOhMeta TCG/OCG tournament popularity (`data/ym-pop-cache.json`), Master Duel Meta `popRank` (`data/mdm-pop-cache.json`), Master Duel Meta card availability/banlist/rarity (`data/mdm-meta-cache.json`), and full-corpus YGOPRODeck `misc=yes` metadata (`data/ygo-misc-cache.json`, including `viewsweek`, `views`, `upvotes`, `staple`, `banlist_info`, `formats`, `md_rarity`, and deterministic recency/activity-gated `card_prices`).
   - Combines TCG, Master Duel, and OCG tournament curves using a **Format Dominance Blend** (`0.65 * max(tcg, mdm) + 0.35 * mean(tcg, mdm) + 0.10 * ocg`) plus TCG deck-diversity, Genesys points, TCG Limited/Semi-Limited banlist bonuses, and YGOPRODeck activity/market signals so TCG-only releases, MD-banned staples, and leading-indicator OCG cards are ranked accurately alongside dual-format staples across 100% of the corpus.
   - Stored separately from `cards-index.bin` in the `YPOP` v1 + `M2-B` binary format (**~111 KB**, 8 bytes/card: 6-byte `(card_id: u32, pop_rank: u16)` entry + 2-byte little-endian `u16` `CardMetaFlags` trailer carrying `tcg_ban`, `ocg_ban`, `is_staple`, `psct_cohort`, `md_available`, `md_ban`, and `md_rarity`) so weekly popularity and Master Duel banlist/rarity refreshes never invalidate the card index.
3. **Release-Aware Client Data Caching (`web/src/index-idb-cache.ts`)**:
   - Fetches `/data/cards-index.bin.zst` (404/network-error fallback `/data/cards-index.bin`) through the Service Worker's `ygo-data-v1` Cache Storage with release/revision/schema awareness; the SW is the canonical byte cache and revalidates `/release.json` metadata online at most every 5 minutes. The client validates the decoded snapshot header v3; a legacy IndexedDB fallback (`cards-index-r13-v3`) is used only when Cache Storage/SW is unavailable and is pruned once SW-managed bytes are observed. No app TTL expiry is applied.
   - Fetches `/data/popularity.bin` through the same release-aware data cache, validating the `YPOP` header. Legacy IndexedDB `popularity-sidecar-v3` is retained only as a non-SW fallback and pruned when SW cache owns the bytes, with **no live client-side YGOPRODeck overlay fetches**.

### `cards-index.bin` Schema
`cards-index.bin` is a little-endian binary snapshot whose first `u32` is the schema version (`EXPECTED_INDEX_SNAPSHOT_VERSION = 3` in `web/src/index-idb-cache.ts`; `main.ts` cross-checks the WASM's expected snapshot version). Entries include card metadata, PSCT text, release dates (`u16` days since 1999-01-01), and legacy artwork-pointer fields that CI clears (`chunk_count = 0`); card artwork is resolved at runtime from `images.ygoprodeck.com` URLs using card IDs.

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
   - **Pre-Release Migration**: When a 9-digit pre-release ID (`> 100_000_000`) is replaced by an official 8-digit Passcode with the exact same card name, migrates any legacy artwork metadata to the new Passcode.
3. **Data Outputs**:
   - Writes `web/public/data/cards-index.bin` (snapshot header v3), `web/public/data/popularity.bin` (`YPOP` v1 + `M2-B` sidecar computed from cached upstream feeds), and `web/public/data/manifest.json` (build/CI metadata: version 7, card/archetype counts, `content_hashes`, `release_dates`, optional art pointers cleared by default, `chunk_count = 0`).
   - `manifest.json` is consumed by build/CI diffing and the weekly artifact but is removed from `dist` and blocked at runtime; artwork is fetched from `images.ygoprodeck.com` at runtime. The workflow does not supply optional artwork input, so `chunk_count = 0`; any legacy packing code in `crates/sync-assets/src/pack.rs` is not part of the runtime deployment.
4. **Build-Time Sidecars & Asset Emission**:
   - After `sync-assets`, the workflow builds the WASM module (`wasm-opt -Oz`, Zstandard sidecar via `bun run build:wasm`) and runs Vite (`bun run build`). The Vite `ygoStaticDataPlugin` generates `dist/data/cards-index.bin.zst` and the hashed `.wasm.zst` sidecar, inlines critical Home CSS, strips the dead raw `.wasm` bundle asset and host junk files, and copies `web/public` assets (`fonts`, `s10`, `bootcamp`, `images/home`, `data`). The PWA plugin walks `dist/`, builds the deterministic release/asset catalog and `release.json`, injects the release marker into shell HTML, removes `dist/data/manifest.json`, and generates `dist/sw.js`. `bun run pwa:check` then validates the generated catalog, precache budget/classes, manifest/icons, 404 parity, and payloads.
5. **Automated Parser & Ruling Gate**:
   - Runs the workspace and frontend test gates (including `web/tests/pwa-dist-check.test.ts` and Service Worker/cache tests) plus the PWA dist gate before publishing.
   - If a new card introduces an unrecognized PSCT phrase, the parser gracefully falls back to `Clause::Unclassified` (so the card still renders cleanly) and reports it through the sync summary/oracle workflow.
6. **Deployment**:
   - Uploads `web/dist` to GitHub Pages, including the build-generated `dist/sw.js` with its releaseId and asset catalog plus `release.json`, but without `data/manifest.json` or raw `.wasm` binaries.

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
