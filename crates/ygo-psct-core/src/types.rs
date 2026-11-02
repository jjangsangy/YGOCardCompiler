use crate::query::CardQuery;
use crate::visualizer::VisualStep;
use bitflags::bitflags;
use serde::{Deserialize, Serialize};

/// Byte offset range `[start, end)` within the original UTF-8 card text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    #[inline]
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.end <= self.start
    }

    #[inline]
    pub fn slice<'a>(&self, source: &'a str) -> &'a str {
        &source[self.start..self.end]
    }
}

bitflags! {
    /// Standard YGOPro / BabelCDB `datas.type` bitflags.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
    pub struct CardType: u32 {
        const MONSTER     = 0x1;
        const SPELL       = 0x2;
        const TRAP        = 0x4;
        const NORMAL      = 0x10;
        const EFFECT      = 0x20;
        const FUSION      = 0x40;
        const RITUAL      = 0x80;
        const TRAPMONSTER = 0x100;
        const SPIRIT      = 0x200;
        const UNION       = 0x400;
        const GEMINI      = 0x800;
        const TUNER       = 0x1000;
        const SYNCHRO     = 0x2000;
        const TOKEN       = 0x4000;
        const QUICKPLAY   = 0x10000;
        const CONTINUOUS  = 0x20000;
        const EQUIP       = 0x40000;
        const FIELD       = 0x80000;
        const COUNTER     = 0x100000;
        const FLIP        = 0x200000;
        const TOON        = 0x400000;
        const XYZ         = 0x800000;
        const PENDULUM    = 0x1000000;
        const SPSUMMON    = 0x2000000;
        const LINK        = 0x4000000;
    }
}

impl CardType {
    pub fn is_monster(self) -> bool {
        self.contains(CardType::MONSTER)
    }

    pub fn is_spell(self) -> bool {
        self.contains(CardType::SPELL)
    }

    pub fn is_trap(self) -> bool {
        self.contains(CardType::TRAP)
    }

    pub fn is_extra_deck(self) -> bool {
        self.intersects(CardType::FUSION | CardType::SYNCHRO | CardType::XYZ | CardType::LINK)
    }

    pub fn is_pendulum(self) -> bool {
        self.contains(CardType::PENDULUM)
    }
}

bitflags! {
    /// Standard YGOPro / BabelCDB `datas.attribute` bitflags.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
    pub struct Attribute: u32 {
        const EARTH  = 0x01;
        const WATER  = 0x02;
        const FIRE   = 0x04;
        const WIND   = 0x08;
        const LIGHT  = 0x10;
        const DARK   = 0x20;
        const DIVINE = 0x40;
    }
}

impl Attribute {
    pub const ALL_ATTRIBUTES: &[(Self, &'static str)] = &[
        (Self::DARK, "DARK"),
        (Self::LIGHT, "LIGHT"),
        (Self::EARTH, "EARTH"),
        (Self::WATER, "WATER"),
        (Self::FIRE, "FIRE"),
        (Self::WIND, "WIND"),
        (Self::DIVINE, "DIVINE"),
    ];

    pub const fn display_name(self) -> &'static str {
        let primary = Self::from_bits_retain(self.bits() & self.bits().wrapping_neg());
        match primary {
            Self::DARK => "DARK",
            Self::LIGHT => "LIGHT",
            Self::EARTH => "EARTH",
            Self::WATER => "WATER",
            Self::FIRE => "FIRE",
            Self::WIND => "WIND",
            Self::DIVINE => "DIVINE",
            _ => "",
        }
    }
}

bitflags! {
    /// Standard YGOPro / BabelCDB `datas.race` bitflags.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
    pub struct Race: u64 {
        const WARRIOR      = 0x1;
        const SPELLCASTER  = 0x2;
        const FAIRY        = 0x4;
        const FIEND        = 0x8;
        const ZOMBIE       = 0x10;
        const MACHINE      = 0x20;
        const AQUA         = 0x40;
        const PYRO         = 0x80;
        const ROCK         = 0x100;
        const WINGEDBEAST  = 0x200;
        const PLANT        = 0x400;
        const INSECT       = 0x800;
        const THUNDER      = 0x1000;
        const DRAGON       = 0x2000;
        const BEAST        = 0x4000;
        const BEASTWARRIOR = 0x8000;
        const DINOSAUR     = 0x10000;
        const FISH         = 0x20000;
        const SEASERPENT   = 0x40000;
        const REPTILE      = 0x80000;
        const PSYCHIC      = 0x100000;
        const DIVINE       = 0x200000;
        const CREATORGOD   = 0x400000;
        const WYRM         = 0x800000;
        const CYBERSE      = 0x1000000;
        const ILLUSION     = 0x2000000;
    }
}

impl Race {
    pub const ALL_RACES: &[(Self, &'static str)] = &[
        (Self::DRAGON, "Dragon"),
        (Self::SPELLCASTER, "Spellcaster"),
        (Self::WARRIOR, "Warrior"),
        (Self::FIEND, "Fiend"),
        (Self::FAIRY, "Fairy"),
        (Self::ZOMBIE, "Zombie"),
        (Self::MACHINE, "Machine"),
        (Self::CYBERSE, "Cyberse"),
        (Self::WINGEDBEAST, "Winged Beast"),
        (Self::BEASTWARRIOR, "Beast-Warrior"),
        (Self::BEAST, "Beast"),
        (Self::AQUA, "Aqua"),
        (Self::PYRO, "Pyro"),
        (Self::ROCK, "Rock"),
        (Self::PLANT, "Plant"),
        (Self::INSECT, "Insect"),
        (Self::THUNDER, "Thunder"),
        (Self::DINOSAUR, "Dinosaur"),
        (Self::FISH, "Fish"),
        (Self::SEASERPENT, "Sea Serpent"),
        (Self::REPTILE, "Reptile"),
        (Self::PSYCHIC, "Psychic"),
        (Self::WYRM, "Wyrm"),
        (Self::ILLUSION, "Illusion"),
        (Self::DIVINE, "Divine-Beast"),
        (Self::CREATORGOD, "Creator God"),
    ];

    pub const fn display_name(self) -> &'static str {
        let primary = Self::from_bits_retain(self.bits() & self.bits().wrapping_neg());
        match primary {
            Self::WARRIOR => "Warrior",
            Self::SPELLCASTER => "Spellcaster",
            Self::FAIRY => "Fairy",
            Self::FIEND => "Fiend",
            Self::ZOMBIE => "Zombie",
            Self::MACHINE => "Machine",
            Self::AQUA => "Aqua",
            Self::PYRO => "Pyro",
            Self::ROCK => "Rock",
            Self::WINGEDBEAST => "Winged Beast",
            Self::PLANT => "Plant",
            Self::INSECT => "Insect",
            Self::THUNDER => "Thunder",
            Self::DRAGON => "Dragon",
            Self::BEAST => "Beast",
            Self::BEASTWARRIOR => "Beast-Warrior",
            Self::DINOSAUR => "Dinosaur",
            Self::FISH => "Fish",
            Self::SEASERPENT => "Sea Serpent",
            Self::REPTILE => "Reptile",
            Self::PSYCHIC => "Psychic",
            Self::DIVINE => "Divine-Beast",
            Self::CREATORGOD => "Creator God",
            Self::WYRM => "Wyrm",
            Self::CYBERSE => "Cyberse",
            Self::ILLUSION => "Illusion",
            _ => "",
        }
    }
}

bitflags! {
    /// Link Arrow bitmask stored in `card.def` for Link Monsters.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
    pub struct LinkMarkers: u32 {
        const BOTTOM_LEFT  = 0x001;
        const BOTTOM       = 0x002;
        const BOTTOM_RIGHT = 0x004;
        const LEFT         = 0x008;
        const RIGHT        = 0x020;
        const TOP_LEFT     = 0x040;
        const TOP          = 0x080;
        const TOP_RIGHT    = 0x100;
    }
}

/// Byte pointer into `/data/art-{chunk_id}.pack` for HTTP `Range` streaming.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtPointer {
    pub chunk_id: u8,
    pub offset: u32,
    pub length: u32,
}

/// Complete metadata for a single card in `cards-index.bin`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardData {
    pub id: u32,
    pub alias: u32,
    pub conditional_alias: Option<u32>,
    pub name: String,
    pub card_type: CardType,
    pub atk: i32,
    pub def: i32,
    pub level: u32,
    pub race: Race,
    pub attribute: Attribute,
    pub setcode: u64,
    pub desc: String,
    pub art: Option<ArtPointer>,
    /// Earliest official release date represented as days since `1999-01-01`
    /// (`0` = unknown, `u16::MAX` = 9-digit pre-release card).
    #[serde(default)]
    pub release_date: u16,
}

/// Sentinel `release_date` value (`u16::MAX`) assigned to 9-digit pre-release cards (`id > 100_000_000`).
pub const PRERELEASE_DATE_DAYS: u16 = u16::MAX;

/// Converts a proleptic Gregorian calendar date `(y, m, d)` into days since `1970-01-01`.
#[inline]
pub const fn days_from_civil(y: i32, m: u32, d: u32) -> i32 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u32;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe as i32 - 719468
}

/// Parses an ISO-8601 date prefix (`YYYY-MM-DD...`) into `u16` days since `1999-01-01`.
/// Dates on or before `1999-01-01` clamp to `1` so `0` remains reserved for unknown dates.
pub fn parse_iso_date_days_since_1999(iso_str: &str) -> Option<u16> {
    let s = iso_str.trim();
    if s.len() < 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i32 = s.get(0..4)?.parse().ok()?;
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    if year < 1990 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let epoch_1999 = days_from_civil(1999, 1, 1);
    let diff = (days_from_civil(year, month, day) - epoch_1999).max(1);
    Some(diff.min((PRERELEASE_DATE_DAYS - 1) as i32) as u16)
}

/// Computes `min_nonzero(tcg_release, ocg_release, md_release)` as days since `1999-01-01`.
pub fn min_nonzero_release_days(
    tcg_release: Option<&str>,
    ocg_release: Option<&str>,
    md_release: Option<&str>,
) -> Option<u16> {
    [tcg_release, ocg_release, md_release]
        .into_iter()
        .flatten()
        .filter_map(parse_iso_date_days_since_1999)
        .filter(|&d| d > 0)
        .min()
}

impl CardData {
    /// Returns the canonical passcode, resolving unconditional `alias` ("always treated as").
    pub fn canonical_id(&self) -> u32 {
        if self.alias != 0 {
            self.alias
        } else {
            self.id
        }
    }

    /// Returns the effective release date in days since `1999-01-01`, treating 9-digit
    /// pre-release IDs (`> 100_000_000`) as `PRERELEASE_DATE_DAYS` (`u16::MAX`, newest).
    #[inline]
    pub const fn effective_release_date(&self) -> Option<u16> {
        if self.id > 100_000_000 {
            Some(PRERELEASE_DATE_DAYS)
        } else if self.release_date > 0 {
            Some(self.release_date)
        } else {
            None
        }
    }

    /// Lower 16 bits of `level` hold the Level, Rank, or Link Rating.
    pub fn level_or_rank(&self) -> u8 {
        (self.level & 0xFF) as u8
    }

    /// Bits 24..32 hold the Left Pendulum Scale in BabelCDB encoding.
    pub fn left_scale(&self) -> u8 {
        ((self.level >> 24) & 0xFF) as u8
    }

    /// Bits 16..24 hold the Right Pendulum Scale in BabelCDB encoding.
    pub fn right_scale(&self) -> u8 {
        ((self.level >> 16) & 0xFF) as u8
    }

    /// Checks whether the 64-bit packed setcode matches a 16-bit target setcode
    /// using YGOPro/EDOPro's 12-bit base archetype + 4-bit sub-archetype bitmask rule
    /// (`(part & 0x0fff) == (target & 0x0fff) && (part & target) == target`).
    #[inline]
    pub const fn has_setcode(&self, target: u16) -> bool {
        crate::archetype::packed_setcode_matches(self.setcode, target)
    }
}

/// Top-level compiled AST for a Yu-Gi-Oh! card's text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardDocument {
    pub raw_text: String,
    pub pendulum_blocks: Vec<Block>,
    pub monster_blocks: Vec<Block>,
    pub unclassified_warnings: Vec<String>,
}

impl CardDocument {
    /// Collects all leaf spans in strictly ordered sequence across the entire document.
    pub fn leaf_spans(&self) -> Vec<Span> {
        let mut out = Vec::new();
        for block in &self.pendulum_blocks {
            block.collect_leaf_spans(&mut out);
        }
        for block in &self.monster_blocks {
            block.collect_leaf_spans(&mut out);
        }
        out
    }

    /// Reconstructs the original text by concatenating all leaf spans in AST order.
    pub fn reconstruct(&self) -> String {
        let mut buf = String::with_capacity(self.raw_text.len());
        for span in self.leaf_spans() {
            buf.push_str(span.slice(&self.raw_text));
        }
        buf
    }

    /// Collects all resolved `EntitySpan` instances across the document.
    pub fn all_entities(&self) -> Vec<&AnnotatedSpan> {
        let mut out = Vec::new();
        for block in self
            .pendulum_blocks
            .iter()
            .chain(self.monster_blocks.iter())
        {
            block.collect_entities(&mut out);
        }
        out
    }

    /// Collects all `VisualStep` transitions across the document.
    pub fn all_visual_steps(&self) -> Vec<&VisualStep> {
        let mut out = Vec::new();
        for block in self
            .pendulum_blocks
            .iter()
            .chain(self.monster_blocks.iter())
        {
            block.collect_visual_steps(&mut out);
        }
        out
    }
}

/// Structural block in Pass 1 (`splitter.rs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Block {
    /// Section headers like `[ Pendulum Effect ]` or separator lines, preserved for lossless round-trip.
    HeaderMarker {
        span: Span,
        leaves: Vec<AnnotatedSpan>,
    },
    /// First line of Fusion/Synchro/Xyz/Link monsters listing summoning materials.
    MaterialLine {
        span: Span,
        leaves: Vec<AnnotatedSpan>,
        query: Option<CardQuery>,
    },
    /// Non-activated summoning constraint (`Must be Special Summoned...`, `Cannot be Normal Summoned/Set.`).
    SummonCondition {
        span: Span,
        leaves: Vec<AnnotatedSpan>,
    },
    /// Unclassified summoning procedure (`You can Special Summon this card (from your hand)...` with no `:` or `;`).
    InherentSummon {
        span: Span,
        leaves: Vec<AnnotatedSpan>,
        visual_steps: Vec<VisualStep>,
    },
    /// OCG-numbered effect (`①`, `②`, `③`...) with main/continuation sentences and optional `●` modal bullets.
    NumberedEffect {
        index: u8,
        span: Span,
        sentences: Vec<ParsedSentence>,
        bullets: Vec<ModalBullet>,
    },
    /// Trailing OPT or activation restriction (`You can only use this effect of "..." once per turn.`).
    RestrictionBlock {
        span: Span,
        kind: RestrictionKind,
        leaves: Vec<AnnotatedSpan>,
    },
    /// Normal monster flavor text or parenthetical rule reminder (`(This card is always treated as...)`).
    FlavorOrReminder {
        span: Span,
        leaves: Vec<AnnotatedSpan>,
    },
    /// Whitespace / newline trivia between blocks to guarantee byte-for-byte lossless reconstruction.
    TriviaGap { span: Span },
}

impl Block {
    pub fn span(&self) -> Span {
        match self {
            Block::HeaderMarker { span, .. }
            | Block::MaterialLine { span, .. }
            | Block::SummonCondition { span, .. }
            | Block::InherentSummon { span, .. }
            | Block::NumberedEffect { span, .. }
            | Block::RestrictionBlock { span, .. }
            | Block::FlavorOrReminder { span, .. }
            | Block::TriviaGap { span } => *span,
        }
    }

    pub fn collect_leaf_spans(&self, out: &mut Vec<Span>) {
        match self {
            Block::HeaderMarker { leaves, .. }
            | Block::MaterialLine { leaves, .. }
            | Block::SummonCondition { leaves, .. }
            | Block::InherentSummon { leaves, .. }
            | Block::RestrictionBlock { leaves, .. }
            | Block::FlavorOrReminder { leaves, .. } => {
                for leaf in leaves {
                    out.push(leaf.span);
                }
            }
            Block::NumberedEffect {
                sentences, bullets, ..
            } => {
                for s in sentences {
                    s.collect_leaf_spans(out);
                }
                for b in bullets {
                    b.collect_leaf_spans(out);
                }
            }
            Block::TriviaGap { span } => {
                if !span.is_empty() {
                    out.push(*span);
                }
            }
        }
    }

    pub fn collect_entities<'a>(&'a self, out: &mut Vec<&'a AnnotatedSpan>) {
        match self {
            Block::HeaderMarker { leaves, .. }
            | Block::MaterialLine { leaves, .. }
            | Block::SummonCondition { leaves, .. }
            | Block::InherentSummon { leaves, .. }
            | Block::RestrictionBlock { leaves, .. }
            | Block::FlavorOrReminder { leaves, .. } => {
                for leaf in leaves {
                    if !matches!(leaf.entity, EntitySpan::PlainText) {
                        out.push(leaf);
                    }
                }
            }
            Block::NumberedEffect {
                sentences, bullets, ..
            } => {
                for s in sentences {
                    s.collect_entities(out);
                }
                for b in bullets {
                    s_bullet_entities(b, out);
                }
            }
            Block::TriviaGap { .. } => {}
        }
    }

    pub fn collect_visual_steps<'a>(&'a self, out: &mut Vec<&'a VisualStep>) {
        match self {
            Block::InherentSummon { visual_steps, .. } => {
                out.extend(visual_steps.iter());
            }
            Block::NumberedEffect {
                sentences, bullets, ..
            } => {
                for s in sentences {
                    s.collect_visual_steps(out);
                }
                for b in bullets {
                    b.sentence.collect_visual_steps(out);
                }
            }
            _ => {}
        }
    }
}

fn s_bullet_entities<'a>(bullet: &'a ModalBullet, out: &mut Vec<&'a AnnotatedSpan>) {
    bullet.sentence.collect_entities(out);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestrictionKind {
    HardOncePerTurnUse,
    HardOncePerTurnActivate,
    OncePerDuel,
    OtherRestriction,
}

/// Modal `●` bullet attached to a parent `NumberedEffect`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModalBullet {
    pub span: Span,
    pub leading_trivia_and_marker: Span,
    pub sentence: ParsedSentence,
}

impl ModalBullet {
    pub fn collect_leaf_spans(&self, out: &mut Vec<Span>) {
        if !self.leading_trivia_and_marker.is_empty() {
            out.push(self.leading_trivia_and_marker);
        }
        self.sentence.collect_leaf_spans(out);
    }
}

/// A parsed PSCT sentence split into Condition (`:`), Cost/Target (`;`), and Resolution sub-clauses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedSentence {
    pub span: Span,
    pub leading_trivia: Span,
    pub condition: Option<ConditionClause>,
    pub cost_or_target: Option<CostOrTargetClause>,
    pub resolution: ResolutionClause,
    pub trailing_trivia: Span,
}

impl ParsedSentence {
    pub fn is_activated(&self) -> bool {
        self.condition.is_some() || self.cost_or_target.is_some()
    }

    pub fn collect_leaf_spans(&self, out: &mut Vec<Span>) {
        if !self.leading_trivia.is_empty() {
            out.push(self.leading_trivia);
        }
        if let Some(cond) = &self.condition {
            for leaf in &cond.leaves {
                out.push(leaf.span);
            }
            out.push(cond.colon_span);
        }
        if let Some(cost) = &self.cost_or_target {
            for leaf in &cost.leaves {
                out.push(leaf.span);
            }
            out.push(cost.semicolon_span);
        }
        self.resolution.collect_leaf_spans(out);
        if !self.trailing_trivia.is_empty() {
            out.push(self.trailing_trivia);
        }
    }

    pub fn collect_entities<'a>(&'a self, out: &mut Vec<&'a AnnotatedSpan>) {
        if let Some(cond) = &self.condition {
            for leaf in &cond.leaves {
                if !matches!(leaf.entity, EntitySpan::PlainText) {
                    out.push(leaf);
                }
            }
        }
        if let Some(cost) = &self.cost_or_target {
            for leaf in &cost.leaves {
                if !matches!(leaf.entity, EntitySpan::PlainText) {
                    out.push(leaf);
                }
            }
        }
        for sub in &self.resolution.sub_clauses {
            for leaf in &sub.leaves {
                if !matches!(leaf.entity, EntitySpan::PlainText) {
                    out.push(leaf);
                }
            }
        }
    }

    pub fn collect_visual_steps<'a>(&'a self, out: &mut Vec<&'a VisualStep>) {
        if let Some(cond) = &self.condition {
            out.extend(cond.visual_steps.iter());
        }
        if let Some(cost) = &self.cost_or_target {
            out.extend(cost.visual_steps.iter());
        }
        for sub in &self.resolution.sub_clauses {
            out.extend(sub.visual_steps.iter());
        }
    }

    /// Collects all extracted `CardQuery` filters across Condition, Cost/Target, and Resolution sub-clauses.
    pub fn all_queries(&self) -> Vec<&CardQuery> {
        let mut out = Vec::new();
        if let Some(cond) = &self.condition {
            out.extend(cond.queries.iter());
        }
        if let Some(cost) = &self.cost_or_target {
            out.extend(cost.queries.iter());
        }
        for sub in &self.resolution.sub_clauses {
            out.extend(sub.queries.iter());
        }
        out
    }
}

/// Clause preceding `:` (Activation condition, trigger timing, or soft OPT).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConditionClause {
    pub span: Span,
    pub colon_span: Span,
    pub leaves: Vec<AnnotatedSpan>,
    pub is_quick_effect: bool,
    #[serde(default)]
    pub queries: Vec<CardQuery>,
    pub visual_steps: Vec<VisualStep>,
}

/// Clause preceding `;` (Costs paid at activation and target declarations).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostOrTargetClause {
    pub span: Span,
    pub semicolon_span: Span,
    pub leaves: Vec<AnnotatedSpan>,
    pub is_quick_effect: bool,
    pub targets: bool,
    #[serde(default)]
    pub queries: Vec<CardQuery>,
    pub visual_steps: Vec<VisualStep>,
}

/// Clause after `:` / `;` (or entire sentence for continuous/non-activated effects).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionClause {
    pub span: Span,
    pub sub_clauses: Vec<ResolutionSubClause>,
}

impl ResolutionClause {
    pub fn collect_leaf_spans(&self, out: &mut Vec<Span>) {
        for sub in &self.sub_clauses {
            if let Some(conj) = &sub.leading_conjunction {
                out.push(conj.span);
            }
            for leaf in &sub.leaves {
                out.push(leaf.span);
            }
        }
    }
}

/// Sub-clause inside a resolution, potentially joined by an official PSCT conjunction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolutionSubClause {
    pub span: Span,
    pub leading_conjunction: Option<ConjunctionToken>,
    pub leaves: Vec<AnnotatedSpan>,
    pub queries: Vec<CardQuery>,
    pub visual_steps: Vec<VisualStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConjunctionToken {
    pub span: Span,
    pub kind: ConjunctionKind,
}

/// The official PSCT resolution conjunctions and their timing/causal semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConjunctionKind {
    /// `", and if you do, "` — Simultaneous timeline, A required for B.
    AndIfYouDo,
    /// `", then "` — Sequential timeline, A required for B.
    Then,
    /// `", also "` — Simultaneous timeline, A and B independent.
    Also,
    /// `", also, after that, "` — Sequential timeline, A and B independent.
    AlsoAfterThat,
    /// `" and "` within a dual verb phrase — Simultaneous timeline, both required.
    And,
}

impl ConjunctionKind {
    pub fn timeline(self) -> ConjunctionTimeline {
        match self {
            ConjunctionKind::AndIfYouDo | ConjunctionKind::Also | ConjunctionKind::And => {
                ConjunctionTimeline::Simultaneous
            }
            ConjunctionKind::Then | ConjunctionKind::AlsoAfterThat => {
                ConjunctionTimeline::Sequential
            }
        }
    }

    pub fn dependency(self) -> CausalDependency {
        match self {
            ConjunctionKind::AndIfYouDo | ConjunctionKind::Then => CausalDependency::ARequiredForB,
            ConjunctionKind::Also | ConjunctionKind::AlsoAfterThat => CausalDependency::Independent,
            ConjunctionKind::And => CausalDependency::AllRequired,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConjunctionTimeline {
    Simultaneous,
    Sequential,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CausalDependency {
    ARequiredForB,
    Independent,
    AllRequired,
}

/// Leaf span annotated by Pass 3 (`ner.rs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnnotatedSpan {
    pub span: Span,
    pub entity: EntitySpan,
}

/// Disambiguated entity classification for a span of card text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntitySpan {
    PlainText,
    /// Exact reference to a specific card by canonical 8-digit Passcode (`"Dark Magician"`).
    /// Counts as `"mentions X"`!
    Card {
        id: u32,
        name: String,
    },
    /// Reference to an archetype (`"Dark Magician" monster`, `"Elemental HERO" Spell/Trap`).
    /// Does NOT count as `"mentions X"` per *The Eye of Timaeus* ruling.
    Archetype {
        name: String,
        setcode: Option<u16>,
        category_suffix: String,
    },
    /// Reference to a monster token (`"Kuriboh Token"`).
    Token {
        name: String,
    },
    /// Reference to a counter (`Spell Counter`, `"Predator Counter"`).
    Counter {
        name: String,
    },
    /// Interactive requirement filter span (`1 Spell/Trap that mentions "Dark Magician"`).
    Requirement {
        label: String,
        query: CardQuery,
    },
    /// Quick Effect marker (`(Quick Effect)`).
    QuickEffectMarker,
}
