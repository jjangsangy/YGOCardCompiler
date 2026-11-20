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
5. **Vector SVG Card Renderer with Streamed Cropped Art**:
   - Generates scalable vector Yu-Gi-Oh! cards (`viewBox="0 0 813 1185"`) for every card frame type (Normal, Effect, Ritual, Fusion, Synchro, Xyz, Pendulum, Link, Spell, Trap), combining cropped WebP artwork streamed via HTTP `Range` requests with an interactive HTML/CSS `<foreignObject>` lore box.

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
        Gate --> IndexBin["cards-index.bin (~1.8 MB Brotli)"]
        Gate --> ArtPacks["art-0.pack .. art-3.pack (max 64 MB each)"]
    end

    subgraph Pages["GitHub Pages Static Hosting (Fastly CDN, $0 Cost)"]
        IndexBin --> GH_Index["data/cards-index.bin"]
        ArtPacks --> GH_Art["data/art-N.pack"]
        WASM_Build["ygo-psct-wasm"] --> GH_WASM["pkg/ygo_psct.wasm (~300 KB)"]
    end

    subgraph Browser["Browser Client (Dioxus 0.7 + dioxus-web VirtualDOM)"]
        GH_WASM --> Engine["Dioxus Rust WASM App & 3-Pass Compiler"]
        GH_Index -->|Cached in IndexedDB| Engine
        GH_Art -->|HTTP 206 Range + Cache API| ArtLoader["Art Blob Loader (ygo-art-v1)"]
        Engine --> SVGRenderer["CardSvgView RSX + <foreignObject> PsctBlocksView"]
        ArtLoader --> SVGRenderer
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
│           ├── main.rs        # CLI entry point & parser/art pack verification gate
│           ├── cdb.rs         # SQLite BabelCDB loader
│           └── pack.rs        # Incremental release dates, popularity.bin sidecar, content hash diffing & pre-release migration
├── web/                       # Vite static bootstrap & HTTP 206 Range + IndexedDB storage bridge
│   ├── index.html             # Mounts Dioxus VirtualDOM on <div id="app"></div>
│   ├── styles.css             # Canonical application stylesheet
│   ├── public/
│   │   ├── sw.js              # Off-main-thread HTTP 206 Range coalescing Service Worker
│   │   └── data/              # Single canonical asset directory (manifest.json, cards-index.bin, art-0.pack, frames/)
│   └── src/
│       ├── main.ts            # Minimal bootstrap calling initWasm() + mount_dioxus_app()
│       ├── art-pointer.ts     # Shared manifest pointer & slice URL resolver
│       ├── sw-client.ts       # Service Worker registration & telemetry client
│       ├── index-idb-cache.ts # IndexedDB cards-index.bin persistence layer
│       └── storage-cache.ts   # Window storage bridge assembler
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
   - `card_index: Signal<Rc<CardIndex>>`: In-memory card & archetype index upgraded asynchronously from `IndexedDB` (`/data/cards-index.bin`).
   - `editor_card: Signal<CardData>`: Live-editable card metadata (Name, Frame Type, Attribute, Race, Level/Rank/Link Rating, ATK/DEF, Pendulum Scales, Link Markers, Raw PSCT Textarea) recompiled on every edit.
   - `active_step_idx: Signal<Option<usize>>` & `active_step_range: Signal<(usize, usize)>`: Synchronizes clause highlighting between `CardSvgView`, `PsctInspectorView`, and `DuelBoardView`.
   - `active_conjunction: Signal<Option<ConjunctionKind>>`: Synchronizes PSCT conjunction badges with the Conjunction Ruling Reference matrix.
   - `active_query: Signal<Option<ActiveRequirementQuery>>`: Synchronizes clicked entity spans (`EntitySpan::Card`, `EntitySpan::Archetype`, `EntitySpan::Requirement`) and visual step filters with `RequirementDrawerView`.
   - `art_urls: Signal<HashMap<u32, String>>`: Stores `blob:` object URLs streamed via HTTP `206 Partial Content` `Range: bytes=offset..end` from `/data/art-{n}.pack` and cached in `CacheStorage` (`ygo-art-v1`).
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
   - `RequirementDrawerView` evaluates `CardQuery` directly against `CardIndex` in Rust/WASM, renders the recursive `CardQueryTreeView` AST, explains *The Eye of Timaeus* ruling, and displays matching cards with byte-range WebP artwork thumbnails.
   - `DuelBoardView` renders the 9 duel zones with live reactive card counters, animated quadratic Bezier `<path>` movement arcs (`<animateMotion>`), and step scrubber controls (`◀ Prev`, `▶ Animate Steps / ⏸ Pause`, `Next ▶`, and conjunction-grouped frame pills).

---

## 8. Zero-Cost GitHub Pages Storage & Caching Architecture

### Why Split Into `cards-index.bin` + Chunked `art-{n}.pack`?
- GitHub Pages is 100% free, includes a global Fastly CDN, supports `Accept-Ranges: bytes` and CORS (`Access-Control-Allow-Origin: *`), and allows up to **1 GB total site size** with a **100 MB per-file limit**.
- All ~13,500 cropped `320×320` WebP card artworks total **~215 MB** (~16 KB/card).

### File Layout on GitHub Pages
```text
/index.html
/pkg/ygo_psct_wasm_bg.wasm     # ~300 KB
/data/manifest.json            # Version hash, card count, chunk count, release_dates map
/data/cards-index.bin          # ~1.8 MB (Brotli-compressed over HTTP; includes static release_date: u16)
/data/popularity.bin           # ~113 KB YPOP v1 + M2-B binary sidecar (8 bytes/card, 100% corpus coverage)
/data/art-0.pack               # <= 64 MB flat concatenated WebP blobs
/data/art-1.pack               # <= 64 MB flat concatenated WebP blobs
/data/art-2.pack               # <= 64 MB flat concatenated WebP blobs
/data/art-3.pack               # Active append-only chunk for newly released cards
```

### Multi-Mode Card Sorting & Unified Popularity Architecture
`CardIndex` and `RequirementDrawerView` support 8 sort fields (`Popularity`, `ReleaseDate`, `Name`, `Atk`, `Def`, `LevelRankLink`, `Scale`, `Centrality`) in both ascending and descending directions:
1. **Static Release Dates (`CardData.release_date: u16`)**:
   - Stored as days since `1999-01-01` (`min_nonzero(tcgRelease, ocgRelease, release)`) in `AssetManifest.release_dates` and baked into `CardData`, with incremental lookup (`konamiID[$in]=...`) for newly added cards and `u16::MAX` for 9-digit pre-release IDs (`> 100_000_000`).
2. **Unified Weekly Multi-Format Popularity Sidecar (`/data/popularity.bin`)**:
   - Computed during the weekly `sync-assets` run from four 24h-TTL cached upstream feeds: YuGiOhMeta TCG/OCG tournament popularity (`data/ym-pop-cache.json`), Master Duel Meta `popRank` (`data/mdm-pop-cache.json`), Master Duel Meta card availability/banlist/rarity (`data/mdm-meta-cache.json`), and full-corpus YGOPRODeck `misc=yes` metadata (`data/ygo-misc-cache.json`, including `viewsweek`, `views`, `upvotes`, `staple`, `banlist_info`, `formats`, `md_rarity`, and deterministic recency/activity-gated `card_prices`).
   - Combines TCG, Master Duel, and OCG tournament curves using a **Format Dominance Blend** (`0.65 * max(tcg, mdm) + 0.35 * mean(tcg, mdm) + 0.10 * ocg`) plus TCG deck-diversity, Genesys points, TCG Limited/Semi-Limited banlist bonuses, and YGOPRODeck activity/market signals so TCG-only releases, MD-banned staples, and leading-indicator OCG cards are ranked accurately alongside dual-format staples across 100% of the corpus.
   - Stored separately from `cards-index.bin` in the `YPOP` v1 + `M2-B` binary format (**~113 KB**, 8 bytes/card: 6-byte `(card_id: u32, pop_rank: u16)` entry + 2-byte little-endian `u16` `CardMetaFlags` trailer carrying `tcg_ban`, `ocg_ban`, `is_staple`, `psct_cohort`, `md_available`, `md_ban`, and `md_rarity`) so weekly popularity and Master Duel banlist/rarity refreshes never invalidate the 1.8 MB card index.
3. **24h Client IndexedDB Caching (`web/src/index-idb-cache.ts`)**:
   - Fetches `/data/popularity.bin` and caches the raw sidecar buffer in IndexedDB under `popularity-sidecar-v3` with a 24-hour (`86,400,000` ms) TTL and stale-on-error offline fallback, with **no live client-side YGOPRODeck overlay fetches**.

### `cards-index.bin` Schema
Every `CardIndexEntry` in `cards-index.bin` includes its exact artwork pointer:
```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtPointer {
    pub chunk_id: u8,   // 0, 1, 2, 3... -> /data/art-{chunk_id}.pack
    pub offset: u32,    // Byte offset inside art-{chunk_id}.pack
    pub length: u32,    // Byte length of the WebP image
}
```
Because the WASM engine already has `cards-index.bin` loaded in RAM, looking up any card's `ArtPointer` takes **0 ms** and requires **zero index round-trips**.

### Browser Caching of HTTP `206 Partial Content` Responses
Standard browser HTTP caches do not reliably persist `206 Partial Content` responses. The frontend wraps Range requests in the **Browser Cache Storage API (`caches.open("ygo-art-v1")`)**:
1. Check `artCache.match("https://local.ygo/art/{cardId}.webp")`.
2. On hit: return `URL.createObjectURL(await cached.blob())` immediately (0 network bytes, works offline).
3. On miss: issue a single HTTP Range request:
   `fetch("/data/art-{chunk_id}.pack", { headers: { Range: "bytes={offset}-{offset + length - 1}" } })`
4. Store the returned WebP `Blob` into `artCache` as a synthetic `200 OK` response with `Content-Type: image/webp`.
5. Because new cards only **append** to the latest `art-{n}.pack` chunk, previously cached card artworks are **immutable** and never invalidated by card updates.

---

## 9. Continuous Card & Art Ingestion Pipeline (`sync-assets`)

A weekly GitHub Action (`.github/workflows/sync-cards.yml`) runs `cargo run --bin sync-assets`:

1. **Fetch Upstream Metadata**:
   - Downloads the latest `cards.cdb` and `strings.conf` from `ProjectIgnis/BabelCDB`.
   - Parses `!setname 0x...` lines from `strings.conf` so brand-new archetypes are automatically registered in the NER engine with zero code changes.
2. **Content-Hash Diffing & Pre-Release ID Migration**:
   - Computes a per-card content hash (`name + type + atk + def + level + race + attribute + setcode + desc`).
   - Detects `added_ids` (new cards) and `updated_ids` (PSCT errata/reprints).
   - **Pre-Release Migration**: When a 9-digit pre-release ID (`> 100_000_000`) is replaced by an official 8-digit Passcode with the exact same card name, migrates its cached artwork pointer to the new Passcode.
3. **Incremental WebP Artwork Packing**:
   - Fetches cropped art **only** for card IDs not yet present in `art-{n}.pack`.
   - Encodes to `320×320` WebP (`q=80`) and appends bytes to the active `art-{n}.pack` chunk (rolling over to `art-{n+1}.pack` if the current chunk exceeds 64 MB).
4. **Automated Parser & Ruling Gate**:
   - Runs `cargo test` across all new and updated cards before publishing.
   - If a new card introduces an unrecognized PSCT phrase, the parser gracefully falls back to `Clause::Unclassified` (so the card still renders cleanly) and opens a GitHub Issue with the card diff.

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
