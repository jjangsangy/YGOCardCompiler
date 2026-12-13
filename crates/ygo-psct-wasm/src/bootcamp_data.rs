use std::fmt;
use std::str::FromStr;

/// Typed URL slug for each of the 6 Duelist Bootcamp modules.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BootcampChapterKey {
    #[default]
    Anatomy,
    Chains,
    Board,
    Summoning,
    Rulings,
    Glossary,
}

impl BootcampChapterKey {
    pub const ALL: [BootcampChapterKey; 6] = [
        Self::Anatomy,
        Self::Chains,
        Self::Board,
        Self::Summoning,
        Self::Rulings,
        Self::Glossary,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Anatomy => "anatomy",
            Self::Chains => "chains",
            Self::Board => "board",
            Self::Summoning => "summoning",
            Self::Rulings => "rulings",
            Self::Glossary => "glossary",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Anatomy => 0,
            Self::Chains => 1,
            Self::Board => 2,
            Self::Summoning => 3,
            Self::Rulings => 4,
            Self::Glossary => 5,
        }
    }

    pub const fn prev(self) -> Option<Self> {
        match self {
            Self::Anatomy => None,
            Self::Chains => Some(Self::Anatomy),
            Self::Board => Some(Self::Chains),
            Self::Summoning => Some(Self::Board),
            Self::Rulings => Some(Self::Summoning),
            Self::Glossary => Some(Self::Rulings),
        }
    }

    pub const fn next(self) -> Option<Self> {
        match self {
            Self::Anatomy => Some(Self::Chains),
            Self::Chains => Some(Self::Board),
            Self::Board => Some(Self::Summoning),
            Self::Summoning => Some(Self::Rulings),
            Self::Rulings => Some(Self::Glossary),
            Self::Glossary => None,
        }
    }

    pub const fn meta(self) -> &'static BootcampChapterMeta {
        &BOOTCAMP_CHAPTERS[self.index()]
    }
}

impl fmt::Display for BootcampChapterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseBootcampChapterError(pub String);

impl fmt::Display for ParseBootcampChapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown bootcamp chapter slug: {}", self.0)
    }
}

impl std::error::Error for ParseBootcampChapterError {}

impl FromStr for BootcampChapterKey {
    type Err = ParseBootcampChapterError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "anatomy" => Ok(Self::Anatomy),
            "chains" => Ok(Self::Chains),
            "board" => Ok(Self::Board),
            "summoning" => Ok(Self::Summoning),
            "rulings" => Ok(Self::Rulings),
            "glossary" => Ok(Self::Glossary),
            other => Err(ParseBootcampChapterError(other.to_string())),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootcampChapterMeta {
    pub key: BootcampChapterKey,
    pub number: &'static str,
    pub title: &'static str,
    pub short_title: &'static str,
    pub subtitle: &'static str,
}

pub const BOOTCAMP_CHAPTERS: [BootcampChapterMeta; 6] = [
    BootcampChapterMeta {
        key: BootcampChapterKey::Anatomy,
        number: "01",
        title: "Card Anatomy & Card Punctuation",
        short_title: "Card Anatomy",
        subtitle:
            "Decode card frames, icons, colons, and semicolons directly into official rulings.",
    },
    BootcampChapterMeta {
        key: BootcampChapterKey::Chains,
        number: "02",
        title: "Chains, Spell Speed & Timing",
        short_title: "Chains & Timing",
        subtitle:
            "Learn backwards-resolving Chains, Spell Speeds 1–3, connecting phrases, and missing the timing.",
    },
    BootcampChapterMeta {
        key: BootcampChapterKey::Board,
        number: "03",
        title: "Board Zones, Turn Phases & Live Board Lab",
        short_title: "Board & Phases",
        subtitle:
            "Learn duel setup, win conditions, turn phases, playmat zones, battle damage, Main Deck and Ritual summoning, and board playthroughs.",
    },
    BootcampChapterMeta {
        key: BootcampChapterKey::Summoning,
        number: "04",
        title: "Extra Deck & Pendulum Mastery",
        short_title: "Extra Deck & Pendulum",
        subtitle:
            "Learn Fusion, Synchro, Xyz, Link Arrows, Extra Monster Zones, and Pendulum Scales.",
    },
    BootcampChapterMeta {
        key: BootcampChapterKey::Rulings,
        number: "05",
        title: "Removal, Protections, Hand Traps & Rulings",
        short_title: "Rulings & Limits",
        subtitle: "Learn the removal ladder, boss protections, floodgates, Hand Traps, once-per-turn limits, negation rules, and trigger timing.",
    },
    BootcampChapterMeta {
        key: BootcampChapterKey::Glossary,
        number: "06",
        title: "Yu-Gi-Oh! Glossary",
        short_title: "Glossary",
        subtitle:
            "Searchable guide to Yu-Gi-Oh! slang, card-reading tags, and zone abbreviations.",
    },
];

// ============================================================================
// Zero-Allocation RichSpan & WalkthroughBlock Engine
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuoteTokenKind {
    Plain,
    Condition,   // Sky (#7dd3fc)
    Punctuation, // Highlighted `:` or `;`
    Cost,        // Amber (#fde68a)
    TargetWord,  // Bold amber highlight on literal `"target"`
    Effect,      // Emerald (#6ee7b7)
    Conjunction, // Indigo pill (`and if you do`, `then`, `also`, `also, after that`)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuoteToken {
    pub kind: QuoteTokenKind,
    pub text: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RichSpan {
    Text(&'static str),
    Strong(&'static str),
    Keyword(&'static str),
    RuleTag(&'static str),
    Card {
        name: &'static str,
        card_id: u32,
    },
    Quote(&'static [QuoteToken]),
    LessonLink {
        label: &'static str,
        chapter: BootcampChapterKey,
        lesson: &'static str,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StructuredListItem {
    pub badge: Option<&'static str>,
    pub lead: &'static str,
    pub body: &'static [RichSpan],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WalkthroughBlock {
    Paragraph(&'static [RichSpan]),
    StepList(&'static [StructuredListItem]),
    BulletList(&'static [StructuredListItem]),
    LadderList(&'static [StructuredListItem]),
}

pub const fn t(text: &'static str) -> RichSpan {
    RichSpan::Text(text)
}

pub const fn strong(text: &'static str) -> RichSpan {
    RichSpan::Strong(text)
}

pub const fn kw(text: &'static str) -> RichSpan {
    RichSpan::Keyword(text)
}

pub const fn tag(text: &'static str) -> RichSpan {
    RichSpan::RuleTag(text)
}

pub const fn card(name: &'static str, card_id: u32) -> RichSpan {
    RichSpan::Card { name, card_id }
}

pub const fn quote(tokens: &'static [QuoteToken]) -> RichSpan {
    RichSpan::Quote(tokens)
}

pub const fn lesson_link(
    label: &'static str,
    chapter: BootcampChapterKey,
    lesson: &'static str,
) -> RichSpan {
    RichSpan::LessonLink {
        label,
        chapter,
        lesson,
    }
}

pub const fn qt_plain(text: &'static str) -> QuoteToken {
    QuoteToken {
        kind: QuoteTokenKind::Plain,
        text,
    }
}

pub const fn qt_cond(text: &'static str) -> QuoteToken {
    QuoteToken {
        kind: QuoteTokenKind::Condition,
        text,
    }
}

pub const fn qt_punct(text: &'static str) -> QuoteToken {
    QuoteToken {
        kind: QuoteTokenKind::Punctuation,
        text,
    }
}

pub const fn qt_cost(text: &'static str) -> QuoteToken {
    QuoteToken {
        kind: QuoteTokenKind::Cost,
        text,
    }
}

pub const fn qt_target(text: &'static str) -> QuoteToken {
    QuoteToken {
        kind: QuoteTokenKind::TargetWord,
        text,
    }
}

pub const fn qt_eff(text: &'static str) -> QuoteToken {
    QuoteToken {
        kind: QuoteTokenKind::Effect,
        text,
    }
}

pub const fn qt_conj(text: &'static str) -> QuoteToken {
    QuoteToken {
        kind: QuoteTokenKind::Conjunction,
        text,
    }
}

pub fn visit_rich_spans(spans: &[RichSpan], f: &mut impl FnMut(&RichSpan)) {
    for span in spans {
        f(span);
    }
}

pub fn visit_walkthrough_spans(blocks: &[WalkthroughBlock], f: &mut impl FnMut(&RichSpan)) {
    for block in blocks {
        match block {
            WalkthroughBlock::Paragraph(spans) => visit_rich_spans(spans, f),
            WalkthroughBlock::StepList(items)
            | WalkthroughBlock::BulletList(items)
            | WalkthroughBlock::LadderList(items) => {
                for item in *items {
                    visit_rich_spans(item.body, f);
                }
            }
        }
    }
}

pub fn visit_rich_spans_text(spans: &[RichSpan], f: &mut impl FnMut(&str)) {
    for span in spans {
        match span {
            RichSpan::Text(s)
            | RichSpan::Strong(s)
            | RichSpan::Keyword(s)
            | RichSpan::RuleTag(s) => f(s),
            RichSpan::Card { name, .. } => f(name),
            RichSpan::Quote(tokens) => {
                for tok in *tokens {
                    f(tok.text);
                }
            }
            RichSpan::LessonLink { label, .. } => f(label),
        }
    }
}

pub fn visit_walkthrough_text(blocks: &[WalkthroughBlock], f: &mut impl FnMut(&str)) {
    for block in blocks {
        match block {
            WalkthroughBlock::Paragraph(spans) => visit_rich_spans_text(spans, f),
            WalkthroughBlock::StepList(items)
            | WalkthroughBlock::BulletList(items)
            | WalkthroughBlock::LadderList(items) => {
                for item in *items {
                    if let Some(badge) = item.badge {
                        f(badge);
                    }
                    f(item.lead);
                    visit_rich_spans_text(item.body, f);
                }
            }
        }
    }
}

pub fn rich_spans_has_non_empty_text(spans: &[RichSpan]) -> bool {
    let mut found = false;
    visit_rich_spans_text(spans, &mut |s| {
        if !s.trim().is_empty() {
            found = true;
        }
    });
    found
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootcampLessonMeta {
    pub slug: &'static str,
    pub code: &'static str,
    pub title: &'static str,
    pub short_title: &'static str,
    pub why_it_matters: &'static [RichSpan],
    pub walkthrough: &'static [WalkthroughBlock],
    pub common_mistake: &'static [RichSpan],
    pub golden_takeaway: &'static [RichSpan],
}

pub fn lessons_for_chapter(chapter: BootcampChapterKey) -> &'static [BootcampLessonMeta] {
    match chapter {
        BootcampChapterKey::Anatomy => &MODULE1_LESSONS,
        BootcampChapterKey::Chains => &MODULE2_LESSONS,
        BootcampChapterKey::Board => &MODULE3_LESSONS,
        BootcampChapterKey::Summoning => &MODULE4_LESSONS,
        BootcampChapterKey::Rulings => &MODULE5_LESSONS,
        BootcampChapterKey::Glossary => &[],
    }
}

/// Resolve a lesson slug within a chapter to its index, falling back cleanly to 0 on
/// `None` or any unknown slug (never panics, never 404s).
pub fn resolve_lesson_index(chapter: BootcampChapterKey, slug: Option<&str>) -> usize {
    let lessons = lessons_for_chapter(chapter);
    let Some(raw) = slug else {
        return 0;
    };
    lessons
        .iter()
        .position(|lesson| lesson.slug == raw)
        .unwrap_or(0)
}

pub fn resolve_canonical_lesson_slug(
    chapter: BootcampChapterKey,
    slug: &str,
) -> Option<&'static str> {
    lesson_meta_by_slug(chapter, slug).map(|lesson| lesson.slug)
}

pub fn lesson_meta_by_slug(
    chapter: BootcampChapterKey,
    slug: &str,
) -> Option<&'static BootcampLessonMeta> {
    lessons_for_chapter(chapter)
        .iter()
        .find(|lesson| lesson.slug == slug)
}

pub const fn item_count_label_for_chapter(chapter: BootcampChapterKey) -> &'static str {
    match chapter {
        BootcampChapterKey::Anatomy => "10 Lessons",
        BootcampChapterKey::Chains => "7 Lessons",
        BootcampChapterKey::Board => "7 Lessons",
        BootcampChapterKey::Summoning => "6 Lessons",
        BootcampChapterKey::Rulings => "8 Lessons",
        BootcampChapterKey::Glossary => "140 Terms",
    }
}

pub const MODULE1_LESSONS: [BootcampLessonMeta; 10] = [
    BootcampLessonMeta {
        slug: "reading-a-monster",
        code: "1.1",
        title: "Reading a Basic Monster Card",
        short_title: "Reading a Monster",
        why_it_matters: &[
            t("Before you read a single line of effect text, a monster's "),
            strong("frame"),
            t(", "),
            strong("Level stars"),
            t(", and "),
            strong("stat line"),
            t(" tell you whether you can summon it right away for free and how strong it is in battle."),
        ],
        walkthrough: &[
            WalkthroughBlock::StepList(&[
                StructuredListItem {
                    badge: Some("1–2"),
                    lead: "Header & Attribute:",
                    body: &[
                        t("Scan the top bar first. The "),
                        strong("Card Name"),
                        t(" (like "),
                        card("Armageddon Knight", 28985331),
                        t(") identifies the exact card, while the circular "),
                        kw("Attribute"),
                        t(" orb on the top-right shows its element ("),
                        tag("DARK"),
                        t(", "),
                        tag("LIGHT"),
                        t(", "),
                        tag("FIRE"),
                        t(", "),
                        tag("WATER"),
                        t(", "),
                        tag("EARTH"),
                        t(", "),
                        tag("WIND"),
                        t(", or "),
                        tag("DIVINE"),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("3–4"),
                    lead: "Level Stars (★) & Artwork:",
                    body: &[
                        t("Count the stars from the right (#3) to know your "),
                        kw("Normal Summon"),
                        t(" cost: "),
                        tag("Lv 1–4"),
                        t(" summon free from hand, "),
                        tag("Lv 5–6"),
                        t(" require 1 "),
                        strong("Tribute"),
                        t(" (sending a monster you already control on the field to the Graveyard (GY)), and "),
                        tag("Lv 7+"),
                        t(" require 2 Tributes (see "),
                        lesson_link(
                            "Main Deck Summoning (3.5)",
                            BootcampChapterKey::Board,
                            "main-deck-summoning",
                        ),
                        t("). Below the stars sits the central "),
                        strong("Card Artwork (#4)"),
                        t(" for quick visual recognition across the table."),
                    ],
                },
                StructuredListItem {
                    badge: Some("5–7"),
                    lead: "Type Line, Effect Box & Stats:",
                    body: &[
                        t("Below the art sits the "),
                        strong("Type & Ability"),
                        t(" line (such as "),
                        tag("[Warrior / Effect]"),
                        t("). Yellow "),
                        kw("Normal Monsters"),
                        t(" contain flavor text only, while orange "),
                        kw("Effect Monsters"),
                        t(" carry real rules. The bottom bar lists "),
                        tag("ATK"),
                        t(" (Attack Position) and "),
                        tag("DEF"),
                        t(" (Defense Position)."),
                    ],
                },
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("How to Read This Card: "),
                t("Combine those landmarks into one natural sentence—"),
                card("Armageddon Knight", 28985331),
                t(" reads straight off its frame as "),
                strong("“a Level 4 DARK Warrior Effect Monster with 1400 ATK and 1200 DEF”"),
                t("."),
            ]),
        ],
        common_mistake: &[
            t("Trying to "),
            kw("Normal Summon"),
            t(" a "),
            tag("Lv 5+"),
            t(" monster straight onto an empty board. Unless its text grants a "),
            kw("Special Summon"),
            t(" (a card-effect or condition summon outside your Normal Summon), you must "),
            strong("Tribute"),
            t(" monster(s) you already control first."),
        ],
        golden_takeaway: &[
            t("Scan top-to-bottom: "),
            strong("Name & Attribute"),
            t(" → "),
            strong("Level stars"),
            t(" (1–4 free, 5–6 one Tribute, 7+ two) → "),
            strong("Effect box"),
            t(" → "),
            tag("ATK / DEF"),
            t("."),
        ],
    },
    BootcampLessonMeta {
        slug: "spells-traps-icons",
        code: "1.2",
        title: "Spells, Traps & Property Icons",
        short_title: "Spells & Traps",
        why_it_matters: &[
            t("Spell and Trap cards shape every turn of a duel, and the tiny "),
            kw("Property Icon"),
            t(" next to "),
            tag("[SPELL CARD]"),
            t(" or "),
            tag("[TRAP CARD]"),
            t(" dictates when you can play them—and whether your opponent can interrupt."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("BASICS"),
                    lead: "Spells vs. Traps (& 5 Card Landmarks):",
                    body: &[
                        t("Teal "),
                        kw("Spell Cards"),
                        t(" play straight from your hand during your Main Phase without waiting, while Magenta "),
                        kw("Trap Cards"),
                        t(" (like "),
                        card("Solemn Judgment", 41420027),
                        t(") "),
                        strong("must"),
                        t(" be Set face-down first and wait until the next turn to flip—in exchange, Traps can interrupt your opponent during their turn. Unlike a monster's 7 landmarks, Spells and Traps share "),
                        strong("5 landmarks"),
                        t(": they replace Level stars with the "),
                        tag("[SPELL / TRAP CARD]"),
                        t(" header and have no "),
                        tag("ATK / DEF"),
                        t(" footer."),
                    ],
                },
                StructuredListItem {
                    badge: Some("ICONS"),
                    lead: "Reading the Property Icon Slot (Blank = Normal):",
                    body: &[
                        t("No icon next to "),
                        tag("[SPELL CARD]"),
                        t(" or "),
                        tag("[TRAP CARD]"),
                        t(" means a standard Normal Spell or Normal Trap. Otherwise, the 6 "),
                        kw("Property Icons"),
                        t(" below set each card's "),
                        lesson_link(
                            "Spell Speed (2.2)",
                            BootcampChapterKey::Chains,
                            "spell-speeds-damage-step",
                        ),
                        t(" and staying power: Continuous, Field, and Equip cards stay on the board and must remain face-up to resolve (see "),
                        lesson_link(
                            "Resolving Without Effect (2.5)",
                            BootcampChapterKey::Chains,
                            "fizzling-resolving-without-effect",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("QUICK"),
                    lead: "Quick-Play Timing vs. Other Spells:",
                    body: &[
                        t("A "),
                        kw("Quick-Play Spell"),
                        t(" plays straight from your hand during any phase of your turn, or Sets face-down to flip during your opponent's turn. Once Set, it follows Trap timing and cannot activate until the next turn—whereas "),
                        strong("Normal, Continuous, Equip, Field, and "),
                        lesson_link(
                            "Ritual Spells (3.5)",
                            BootcampChapterKey::Board,
                            "main-deck-summoning",
                        ),
                        t(" can be Set face-down and still activated on the same turn."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Setting a "),
            kw("Quick-Play Spell"),
            t(" face-down during Main Phase 1 when you still wanted to use it during your own Battle Phase—keep it in your hand if you plan to play it this turn."),
        ],
        golden_takeaway: &[
            t("Spells are proactive from hand on your turn; Traps Set first to disrupt later; the "),
            kw("Property Icon"),
            t(" controls exact speed and staying power."),
        ],
    },
    BootcampLessonMeta {
        slug: "condition-colon",
        code: "1.3",
        title: "Card Punctuation: The Condition (:)",
        short_title: "Condition (:)",
        why_it_matters: &[
            t("In 2011, Yu-Gi-Oh! standardized how card text is written—known as "),
            strong("Problem-Solving Card Text (PSCT)"),
            t("—so punctuation marks tell you the exact rules. Reading everything before the "),
            kw("colon (:)"),
            t(" first tells you immediately whether you can activate the card right now."),
        ],
        walkthrough: &[
            WalkthroughBlock::Paragraph(&[
                t("Whenever you see a "),
                tag(":"),
                t(" in a modern effect, stop and read everything to its "),
                strong("left"),
                t(" first. That sky-blue "),
                kw("Activation Condition"),
                t(" defines the exact timing window or board state required to start the effect."),
            ]),
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("STRICT"),
                    lead: "Normal Summon Only:",
                    body: &[
                        card("Tour Guide From the Underworld", 10802915),
                        t(" begins with "),
                        quote(&[qt_cond("When this card is Normal Summoned"), qt_punct(":")]),
                        t(". If you Special Summon it with "),
                        card("Monster Reborn", 83764718),
                        t(" from the "),
                        strong("Graveyard (GY)"),
                        t(", the condition before "),
                        tag(":"),
                        t(" is not met."),
                    ],
                },
                StructuredListItem {
                    badge: Some("BROAD"),
                    lead: "Either Summon Type:",
                    body: &[
                        card("Elemental HERO Stratos", 40044918),
                        t(" begins with "),
                        quote(&[
                            qt_cond("When this card is Normal or Special Summoned"),
                            qt_punct(":"),
                        ]),
                        t(". Because both summon types appear before "),
                        tag(":"),
                        t(", "),
                        card("Elemental HERO Stratos", 40044918),
                        t(" triggers no matter how it hits the field (see "),
                        lesson_link(
                            "Missing the Timing (2.7)",
                            BootcampChapterKey::Chains,
                            "conjunctions-missing-timing",
                        ),
                        t(" for "),
                        quote(&[qt_cond("When")]),
                        t(" timing)."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Jumping straight to the payoff at the end of a card ("),
            quote(&[qt_eff("draw 2 cards")]),
            t(") and trying to activate it when the timing condition before the "),
            tag(":"),
            t(" has not actually happened."),
        ],
        golden_takeaway: &[
            t("Everything "),
            strong("before a colon (:)"),
            t(" is the "),
            kw("Activation Condition"),
            t("—check it first to know "),
            strong("when"),
            t(" you can legally activate the effect."),
        ],
    },
    BootcampLessonMeta {
        slug: "cost-target-semicolon",
        code: "1.4",
        title: "Cost & Target: Before the Semicolon (;)",
        short_title: "Cost & Target (;)",
        why_it_matters: &[
            t("The "),
            kw("semicolon (;)"),
            t(" is the most expensive punctuation mark in Yu-Gi-Oh!—it separates what you commit on activation from what can still be stopped."),
        ],
        walkthrough: &[
            WalkthroughBlock::Paragraph(&[
                t("Everything between "),
                tag(":"),
                t(" and "),
                tag(";"),
                t("—or from the start of the sentence up to "),
                tag(";"),
                t(" when there is no colon—is settled the instant you declare the activation."),
            ]),
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("COST"),
                    lead: "Paid Upfront, Never Refunded:",
                    body: &[
                        t("Any discard, Tribute, send, or banish (removing cards from play into Banishment) printed before "),
                        tag(";"),
                        t(" is paid as the card goes onto the "),
                        lesson_link(
                            "Chain (2.1)",
                            BootcampChapterKey::Chains,
                            "chains-lifo",
                        ),
                        t(". A negation cancels only the effect after "),
                        tag(";"),
                        t(", so the cost never returns to your hand, field, or Deck."),
                    ],
                },
                StructuredListItem {
                    badge: Some("GOOD COST"),
                    lead: "Some Costs Advance Your Plan:",
                    body: &[
                        t("A cost can be pure upside. "),
                        card("Magicians' Souls", 97631303),
                        t(" sends a Level 6 or higher Spellcaster from your Deck to the GY as the cost to Special Summon itself. That's value because the GY is a resource: having a Spellcaster there can enable plays—for example, a "),
                        card("Dark Magician", 46986414),
                        t(" in the GY lets "),
                        card("Soul Servant", 23020408),
                        t(" draw you a card. And because it's a cost, that setup lands even if the Summon is negated. (Since it's a cost, it isn't "),
                        quote(&[qt_cond("sent to the GY by a card effect")]),
                        t(", so "),
                        lesson_link(
                            "Cost vs. Effect (1.5)",
                            BootcampChapterKey::Anatomy,
                            "cost-vs-effect",
                        ),
                        t(" covers which GY triggers it turns on.)"),
                    ],
                },
                StructuredListItem {
                    badge: Some("LP COST"),
                    lead: "Paying Life Points (LP) Is Not Damage (Cannot Pay to 0 LP):",
                    body: &[
                        t("Paying "),
                        strong("Life Points (LP)"),
                        t(" before "),
                        tag(";"),
                        t(" is a "),
                        strong("cost, not damage"),
                        t("—it never triggers "),
                        quote(&[qt_cond("when you take damage")]),
                        t(" effects and can't be prevented by damage-prevention cards. You can't pay a cost that would reduce your LP to 0."),
                    ],
                },
                StructuredListItem {
                    badge: Some("TARGET"),
                    lead: "Locked In at Activation:",
                    body: &[
                        t("Any "),
                        quote(&[qt_target("Target")]),
                        t(" clause before "),
                        tag(";"),
                        t(" points out the exact card before your opponent responds—see "),
                        lesson_link(
                            "Targeting vs. Non-Targeting (1.6)",
                            BootcampChapterKey::Anatomy,
                            "targeting-vs-nontargeting",
                        ),
                        t(" for the full breakdown."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Waiting to see if the opponent negates before paying the cost, or expecting discarded cards back afterward. Costs before "),
            tag(";"),
            t(" are already gone."),
        ],
        golden_takeaway: &[
            t("Everything "),
            strong("before a semicolon (;)"),
            t(" is paid and targeted at activation—and "),
            strong("stays paid"),
            t(" even if the effect is negated."),
        ],
    },
    BootcampLessonMeta {
        slug: "cost-vs-effect",
        code: "1.5",
        title: "Resolution: Cost Send vs. Effect Send",
        short_title: "Cost vs. Effect",
        why_it_matters: &[
            t("Everything "),
            strong("after the semicolon (;)"),
            t("—or the full effect when no semicolon is printed—happens later at resolution. Separating a "),
            kw("Cost Send"),
            t(" (before "),
            tag(";"),
            t(") from an "),
            kw("Effect Send"),
            t(" (at resolution) decides whether "),
            quote(&[
                qt_cond("If this card is sent to the GY by a card effect"),
                qt_punct(":"),
            ]),
            t(" abilities on Graveyard-triggered monsters (such as Tearlaments or Shaddoll monsters) fire at all."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("COST"),
                    lead: "Cost Send Before the Semicolon (No Trigger):",
                    body: &[
                        t("When a card sends monsters from hand or field to the GY "),
                        strong("before "),
                        tag(";"),
                        t(", that move is an activation cost—so it does "),
                        strong("not"),
                        t(" count as "),
                        quote(&[qt_cond("sent to the GY by a card effect")]),
                        t(" and will not trigger effect-send GY abilities."),
                    ],
                },
                StructuredListItem {
                    badge: Some("EFFECT"),
                    lead: "Effect Send at Resolution (Triggers Fire):",
                    body: &[
                        t("When sending happens "),
                        strong("at resolution"),
                        t(" (after "),
                        tag(";"),
                        t(" or on an effect with no "),
                        tag(";"),
                        t("), it "),
                        strong("does"),
                        t(" count as "),
                        quote(&[qt_cond("sent to the GY by a card effect")]),
                        t(". Sending top cards from your Deck at resolution (a "),
                        kw("Mill"),
                        t(") also counts as an Effect Send."),
                    ],
                },
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("Discard vs. Send from Hand: "),
                t("Watch the exact verb on either side of "),
                tag(";"),
                t(": a "),
                strong("Discard"),
                t(" goes to the GY and counts as being sent from hand to GY, whereas "),
                quote(&[qt_cost("send from your hand to the GY")]),
                t(" is "),
                strong("not a discard"),
                t(" and never triggers "),
                quote(&[qt_cond("if this card is discarded")]),
                t(" effects."),
            ]),
            WalkthroughBlock::Paragraph(&[
                t("Resolution happens strictly in reverse order on "),
                lesson_link(
                    "Chains (2.1)",
                    BootcampChapterKey::Chains,
                    "chains-lifo",
                ),
                t(", and the same "),
                tag(";"),
                t(" boundary also separates Targeting from Non-Targeting—head to "),
                lesson_link(
                    "Targeting vs. Non-Targeting (1.6)",
                    BootcampChapterKey::Anatomy,
                    "targeting-vs-nontargeting",
                ),
                t(" next."),
            ]),
        ],
        common_mistake: &[
            t("Sending a Graveyard-triggered monster (such as a Tearlaments or Shaddoll monster that triggers when sent to the GY by a card effect) for "),
            card("Forbidden Droplet", 24299458),
            t("'s activation cost expecting its "),
            quote(&[qt_cond("sent to the GY by a card effect")]),
            t(" trigger to fire. Always check which side of "),
            tag(";"),
            t(" the send sits on."),
        ],
        golden_takeaway: &[
            t("Sending "),
            strong("before "),
            tag(";"),
            t(" is a "),
            kw("Cost Send"),
            t(" (never triggers "),
            quote(&[qt_cond("by a card effect")]),
            t("); sending "),
            strong("at resolution"),
            t(" (after "),
            tag(";"),
            t(" or with no "),
            tag(";"),
            t(") is an "),
            kw("Effect Send"),
            t(" (triggers normally)."),
        ],
    },
    BootcampLessonMeta {
        slug: "targeting-vs-nontargeting",
        code: "1.6",
        title: "Targeting vs. Non-Targeting",
        short_title: "Targeting Rules",
        why_it_matters: &[
            t("Knowing whether a card "),
            kw("Targets"),
            t(" or is "),
            kw("Non-Targeting"),
            t(" controls three gameplay advantages: "),
            strong("Information Advantage"),
            t(", "),
            strong("Target Legality at Resolution"),
            t(", and bypassing "),
            tag("Target Immunity"),
            t("."),
        ],
        walkthrough: &[
            WalkthroughBlock::Paragraph(&[
                strong("The Semicolon Targeting Rule: "),
                t("In modern card text, an effect targets "),
                strong("only"),
                t(" if it prints the literal word "),
                quote(&[qt_target("target")]),
                t(" before "),
                tag(";"),
                t(" (plus the rule that activating an "),
                kw("Equip Spell"),
                t(" always targets the monster it equips to). Words like "),
                quote(&[qt_eff("choose")]),
                t(" or "),
                quote(&[qt_eff("destroy all monsters")]),
                t(" after "),
                tag(";"),
                t(" (or with no "),
                tag(";"),
                t(") are "),
                kw("Non-Targeting"),
                t("."),
            ]),
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("INFO"),
                    lead: "Information Advantage (Dodge vs. Blind):",
                    body: &[
                        t("Targeting reveals your exact pick at activation—giving your opponent a chance to remove or flip that card mid-Chain. Non-Targeting hides your choice until resolution, forcing blind responses."),
                    ],
                },
                StructuredListItem {
                    badge: Some("RESOLVE"),
                    lead: "Target Legality at Resolution (Re-Checking the Target):",
                    body: &[
                        t("Wording like "),
                        quote(&[qt_eff("destroy that target")]),
                        t(" re-checks the printed condition (such as staying face-up) at resolution—if the card no longer matches, the effect resolves without effect ("),
                        lesson_link(
                            "Resolving Without Effect (2.5)",
                            BootcampChapterKey::Chains,
                            "fizzling-resolving-without-effect",
                        ),
                        t("). By contrast, "),
                        quote(&[qt_eff("destroy it")]),
                        t(" skips the face-up re-check and only requires the card to remain in its zone."),
                    ],
                },
                StructuredListItem {
                    badge: Some("BYPASS"),
                    lead: "Bypassing Target Immunity:",
                    body: &[
                        t("Monsters with "),
                        quote(&[qt_plain("Cannot be targeted by card effects")]),
                        t(" (see "),
                        lesson_link(
                            "Boss Protections (5.2)",
                            BootcampChapterKey::Rulings,
                            "boss-protections",
                        ),
                        t(") cannot be chosen before "),
                        tag(";"),
                        t(", yet remain vulnerable to Non-Targeting removal—and can still be chosen as an Attack Target in battle."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Assuming any single-monster removal effect targets, or thinking "),
            card("Forbidden Droplet", 24299458),
            t("'s "),
            quote(&[qt_eff("choose")]),
            t(" can be stopped by "),
            tag("Target Immunity"),
            t(". Look for the literal word "),
            quote(&[qt_target("target")]),
            t(" before "),
            tag(";"),
            t(" (plus the Equip Spell exception)."),
        ],
        golden_takeaway: &[
            t("Literal "),
            quote(&[qt_target("target")]),
            t(" before "),
            tag(";"),
            t(" (or an Equip Spell activation) = "),
            kw("Targeting"),
            t("; otherwise = "),
            kw("Non-Targeting"),
            t(" (hidden until resolution and bypasses Target Immunity)."),
        ],
    },
    BootcampLessonMeta {
        slug: "chain-litmus-test",
        code: "1.7",
        title: "Does It Start a Chain? (The : / ; Test)",
        short_title: "The : / ; Chain Test",
        why_it_matters: &[
            t("New players often wonder whether an opponent can chain an effect to a Special Summon or passive buff. Card punctuation gives you a "),
            strong("1-second check"),
            t(" that works on nearly every modern card in the game."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("SPELL/TRAP"),
                    lead: "Activating a Spell/Trap Card Always Starts a Chain:",
                    body: &[
                        t("Placing a Spell or Trap Card onto the field (or flipping a Set one face-up) "),
                        strong("always"),
                        t(" starts a "),
                        lesson_link(
                            "Chain (2.1)",
                            BootcampChapterKey::Chains,
                            "chains-lifo",
                        ),
                        t(", even when its text contains neither "),
                        tag(":"),
                        t(" nor "),
                        tag(";"),
                        t("."),
                    ],
                },
                StructuredListItem {
                    badge: Some(": / ;"),
                    lead: "Monster & Face-Up/GY Spell/Trap Effects With : or ; → Starts a Chain:",
                    body: &[
                        t("On Monster effects—and on effects of Spell/Trap cards activating while already face-up or in the Graveyard—any "),
                        tag(":"),
                        t(" or "),
                        tag(";"),
                        t(" marks an "),
                        kw("Activated Effect"),
                        t(" that starts a Chain your opponent can respond to."),
                    ],
                },
                StructuredListItem {
                    badge: Some("NONE"),
                    lead: "Monster / Face-Up Spell/Trap Text Without : or ; → No Chain:",
                    body: &[
                        t("If a Monster sentence (or already-face-up Spell/Trap text) has neither "),
                        tag(":"),
                        t(" nor "),
                        tag(";"),
                        t(", it is a "),
                        lesson_link(
                            "Continuous Effect (1.8)",
                            BootcampChapterKey::Anatomy,
                            "monster-effect-types",
                        ),
                        t(", built-in card rule (see "),
                        lesson_link(
                            "Floodgates & Conditions (5.3)",
                            BootcampChapterKey::Rulings,
                            "floodgates-disruption",
                        ),
                        t("), or "),
                        lesson_link(
                            "Inherent Special Summon (3.5)",
                            BootcampChapterKey::Board,
                            "main-deck-summoning",
                        ),
                        t(" that applies immediately without starting a Chain."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Trying to chain "),
            card("Ash Blossom & Joyous Spring", 14558127),
            t(" or "),
            card("Effect Veiler", 97268402),
            t(" to "),
            card("Cyber Dragon", 70095154),
            t("'s Special Summon from the hand. Because its summon sentence has "),
            strong("neither "),
            tag(":"),
            t(" nor "),
            tag(";"),
            t(", there is no Chain to respond to."),
        ],
        golden_takeaway: &[
            t("Activating a Spell/Trap Card "),
            strong("always"),
            t(" starts a Chain; on Monster and face-up/GY Spell/Trap effects, "),
            tag(":"),
            t(" or "),
            tag(";"),
            t(" = "),
            kw("Activated Effect"),
            t(" (Chain) while neither = "),
            kw("Continuous / Inherent"),
            t(" (no Chain)."),
        ],
    },
    BootcampLessonMeta {
        slug: "monster-effect-types",
        code: "1.8",
        title: "Monster Effect Types & Mandatory vs. Optional",
        short_title: "Monster Effect Types",
        why_it_matters: &[
            t("Read every monster effect in two quick steps: first identify which of the "),
            strong("4 official types"),
            t(" it belongs to, then check whether "),
            quote(&[qt_eff("You can")]),
            t(" makes it "),
            kw("Optional"),
            t(" or "),
            kw("Mandatory"),
            t("."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("CONTINUOUS"),
                    lead: "Continuous Effects (No Punctuation — No Chain):",
                    body: &[
                        t("Always active while the monster is face-up on the field, with no activation and no Chain (see "),
                        lesson_link(
                            "The : / ; Chain Test (1.7)",
                            BootcampChapterKey::Anatomy,
                            "chain-litmus-test",
                        ),
                        t("). They turn on the instant the monster hits the field and turn off the instant it leaves or flips face-down."),
                    ],
                },
                StructuredListItem {
                    badge: Some("IGNITION"),
                    lead: "Ignition Effects (Slow — Your Main Phase Only):",
                    body: &[
                        t("Slow activated effects you declare manually during your own open Main Phase when no Chain is building."),
                    ],
                },
                StructuredListItem {
                    badge: Some("TRIGGER"),
                    lead: "Trigger Effects (Slow — Event-Based):",
                    body: &[
                        t("Event-based effects that activate when a specific event happens on either turn—including "),
                        quote(&[qt_cond("FLIP"), qt_punct(":")]),
                        t(" effects that fire when a face-down monster flips face-up (see "),
                        lesson_link(
                            "Battle Phase (3.4)",
                            BootcampChapterKey::Board,
                            "battle-phase-combat-replay",
                        ),
                        t(" and "),
                        lesson_link(
                            "Main Deck Summons (3.5)",
                            BootcampChapterKey::Board,
                            "main-deck-summoning",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("QUICK"),
                    lead: "Quick Effects (Fast — Chainable on Either Turn):",
                    body: &[
                        t("Fast monster effects that explicitly print "),
                        quote(&[qt_cond("(Quick Effect)")]),
                        t(" and can chain during either player's turn (see "),
                        lesson_link(
                            "Spell Speeds (2.2)",
                            BootcampChapterKey::Chains,
                            "spell-speeds-damage-step",
                        ),
                        t(")."),
                    ],
                },
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("Optional vs. Mandatory: "),
                t("After identifying the effect type, look right after "),
                tag(":"),
                t(" for "),
                quote(&[qt_eff("You can")]),
                t(". Printing "),
                quote(&[qt_eff("You can")]),
                t(" makes an effect "),
                kw("Optional"),
                t(" (you choose whether to activate it); omitting it makes the effect "),
                kw("Mandatory"),
                t("—it must activate whenever its condition is met, which directly governs "),
                lesson_link(
                    "Trigger Ordering (2.4)",
                    BootcampChapterKey::Chains,
                    "chain-blocking-segoc",
                ),
                t(" and "),
                lesson_link(
                    "Missing the Timing (2.7)",
                    BootcampChapterKey::Chains,
                    "conjunctions-missing-timing",
                ),
                t("."),
            ]),
        ],
        common_mistake: &[
            t("Trying to chain a slow Ignition Effect like "),
            card("Lonefire Blossom", 48686504),
            t(" on your opponent's turn (only "),
            quote(&[qt_cond("(Quick Effect)")]),
            t(" monsters can chain)—or trying to skip a Mandatory effect like "),
            card("Sangan", 26202165),
            t(" when "),
            quote(&[qt_eff("You can")]),
            t(" is absent."),
        ],
        golden_takeaway: &[
            t("First identify the type ("),
            strong("Continuous, Ignition, Trigger, or Quick"),
            t("); then check for "),
            quote(&[qt_eff("You can")]),
            t(" (Optional) vs. no "),
            quote(&[qt_eff("You can")]),
            t(" (Mandatory)."),
        ],
    },
    BootcampLessonMeta {
        slug: "quoted-names-archetypes-bullets",
        code: "1.9",
        title: "Quoted Names, Archetypes & Choose-One Bullets",
        short_title: "Quoted Names & Bullets",
        why_it_matters: &[
            t("Once you can spot "),
            tag(":"),
            t(" and "),
            tag(";"),
            t(", two final card-box conventions unlock modern cards: "),
            strong("quoted names, archetypes & mentions"),
            t(" (which cards match) and "),
            strong("bullet lists (●) & numbered effects (① ②)"),
            t(" (what bullet menus mean and where each separate effect begins)."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("NAMES"),
                    lead: "Exact Card Names vs. Quoted Archetypes:",
                    body: &[
                        t("A full quoted card name matches only that exact single card. A shorter quoted "),
                        kw("archetype"),
                        t(" phrase matches any card whose name contains that exact text."),
                    ],
                },
                StructuredListItem {
                    badge: Some("TEXT"),
                    lead: "Text-Box Mentions References:",
                    body: &[
                        t("Writing "),
                        quote(&[qt_plain("mentions")]),
                        t(" followed by a quoted exact card name checks the card's effect text box instead of its title, matching any card that explicitly prints that name."),
                    ],
                },
            ]),
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("PICK"),
                    lead: "Choice Bullets (●) — Pick Now vs. Pick Later:",
                    body: &[
                        t("Some cards print a "),
                        tag("●"),
                        t(" menu where you choose 1 option. Read the line right above the bullets—and its final punctuation—to see "),
                        strong("when"),
                        t(" you pick: "),
                        quote(&[qt_cost("Activate 1 of these effects"), qt_punct(";")]),
                        t(" — or older wording ending in a period "),
                        tag("."),
                        t(" like "),
                        quote(&[qt_cost("activate 1 of these effects"), qt_punct(".")]),
                        t(" on "),
                        card("Elemental HERO Stratos", 40044918),
                        t(" — means you declare your pick "),
                        strong("right when you activate the card"),
                        t(", like costs and targets before "),
                        tag(";"),
                        t(" (see "),
                        lesson_link(
                            "Cost & Target (1.4)",
                            BootcampChapterKey::Anatomy,
                            "cost-target-semicolon",
                        ),
                        t("), so your opponent sees your choice before chaining. By contrast, "),
                        quote(&[qt_eff("apply 1 of these effects"), qt_punct(".")]),
                        t(" (period, no "),
                        tag(";"),
                        t(") lets you wait until "),
                        strong("resolution"),
                        t(" to pick, forcing your opponent to decide whether to chain blind."),
                    ],
                },
                StructuredListItem {
                    badge: Some("TRIGGERS"),
                    lead: "Trigger-List Bullets (●) — Not Always a Choice:",
                    body: &[
                        t("Not every "),
                        tag("●"),
                        t(" list is a menu of choices. Some cards use "),
                        tag("●"),
                        t(" simply to list every event that turns the card on—if your opponent performs "),
                        strong("any one"),
                        t(" of those listed actions, you can activate it."),
                    ],
                },
                StructuredListItem {
                    badge: Some("SPLIT"),
                    lead: "Numbered Effects (① ②) — Visual Dividers:",
                    body: &[
                        t("Printed English cards run several separate effects together in one long paragraph. YGO Card Compiler adds "),
                        tag("① ②"),
                        t(" circles (matching official Japanese cards) purely as visual dividers so you can read each independent effect's "),
                        tag(": / ;"),
                        t(" structure one at a time before practicing in the "),
                        lesson_link(
                            "Interactive Card-Reading Lab (1.10)",
                            BootcampChapterKey::Anatomy,
                            "reading-lab",
                        ),
                        t("."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Assuming a quoted "),
            kw("archetype"),
            t(" name requires an exact full-name match, or waiting until resolution to announce your chosen "),
            tag("●"),
            t(" bullet after "),
            quote(&[qt_cost("Activate 1 of these effects"), qt_punct(";")]),
            t("."),
        ],
        golden_takeaway: &[
            t("Full quotes match one card, archetype quotes match any name containing that word, and "),
            quote(&[qt_plain("mentions")]),
            t(" checks the text box. "),
            quote(&[qt_cost("Activate 1"), qt_punct(";")]),
            t(" declares your "),
            tag("●"),
            t(" pick at activation, "),
            quote(&[qt_eff("apply 1"), qt_punct(".")]),
            t(" waits until resolution, trigger "),
            tag("●"),
            t(" lists show what turns a card on, and "),
            tag("① ②"),
            t(" divides separate effects."),
        ],
    },
    BootcampLessonMeta {
        slug: "reading-lab",
        code: "1.10",
        title: "Interactive Card-Reading Lab",
        short_title: "Reading Lab",
        why_it_matters: &[
            t("Put every punctuation and formatting rule from Module 01 into practice on "),
            strong("5 real cards"),
            t("—moving from a single-sentence Counter Trap to modern multi-effect tournament staples."),
        ],
        walkthrough: &[
            WalkthroughBlock::StepList(&[
                StructuredListItem {
                    badge: Some("1"),
                    lead: "Isolate One Effect at a Time:",
                    body: &[
                        t("Pick any preset and split multi-effect cards using their "),
                        tag("① ②"),
                        t(" badges before reading the details (see "),
                        lesson_link(
                            "Quoted Names & Bullets (1.9)",
                            BootcampChapterKey::Anatomy,
                            "quoted-names-archetypes-bullets",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("2"),
                    lead: "Scan for : and ; First:",
                    body: &[
                        t("Spot the Sky Condition before "),
                        tag(":"),
                        t(" and the Amber Cost or Target before "),
                        tag(";"),
                        t(" (see "),
                        lesson_link(
                            "Cost & Target (1.4)",
                            BootcampChapterKey::Anatomy,
                            "cost-target-semicolon",
                        ),
                        t(" and "),
                        lesson_link(
                            "Targeting Rules (1.6)",
                            BootcampChapterKey::Anatomy,
                            "targeting-vs-nontargeting",
                        ),
                        t(")—or check whether a sentence has no punctuation at all ("),
                        lesson_link(
                            "The : / ; Chain Test (1.7)",
                            BootcampChapterKey::Anatomy,
                            "chain-litmus-test",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("3"),
                    lead: "Verify Resolution & Carry Into Chains:",
                    body: &[
                        t("Separate activation costs from resolution effects ("),
                        lesson_link(
                            "Cost Send vs. Effect Send (1.5)",
                            BootcampChapterKey::Anatomy,
                            "cost-vs-effect",
                        ),
                        t("), check any "),
                        tag("●"),
                        t(" lists or quoted archetype names, and carry those effect breaks straight into backwards-resolving "),
                        lesson_link(
                            "Chains (2.1)",
                            BootcampChapterKey::Chains,
                            "chains-lifo",
                        ),
                        t("."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Trying to read a dense 8-line effect box in one breath instead of breaking it into one effect and one "),
            tag(": / ;"),
            t(" boundary at a time—always check the "),
            kw("Condition (:)"),
            t(" and "),
            kw("Cost/Target (;)"),
            t(" before reading the payoff."),
        ],
        golden_takeaway: &[
            t("Every complex Yu-Gi-Oh! card is small "),
            kw("Condition : Cost ; Effect"),
            t(" sentences stacked together—read one sentence at a time."),
        ],
    },
];

pub const MODULE2_LESSONS: [BootcampLessonMeta; 7] = [
    BootcampLessonMeta {
        slug: "chains-lifo",
        code: "2.1",
        title: "What Is a Chain? (Build Up ↑, Resolve Backwards ↓)",
        short_title: "Chains & Resolve Backwards",
        why_it_matters: &[
            t("Whenever a player responds to an effect before it finishes, Yu-Gi-Oh! builds a "),
            kw("Chain"),
            t(". Chains always resolve "),
            strong("backwards (newest card first)"),
            t(", which tells you which card takes effect first—and stops illegal mid-chain interruptions."),
        ],
        walkthrough: &[
            WalkthroughBlock::StepList(&[
                StructuredListItem {
                    badge: Some("BUILD ↑"),
                    lead: "Stack Links Bottom-to-Top:",
                    body: &[
                        t("The first effect starts "),
                        kw("Chain Link 1"),
                        t(", paying any "),
                        lesson_link(
                            "Cost & Target (1.4)",
                            BootcampChapterKey::Anatomy,
                            "cost-target-semicolon",
                        ),
                        t(" upfront. Each legal response stacks on top as "),
                        tag("Chain Link 2"),
                        t(", "),
                        tag("Chain Link 3"),
                        t(", and so on until both players pass (see "),
                        lesson_link(
                            "Spell Speeds (2.2)",
                            BootcampChapterKey::Chains,
                            "spell-speeds-damage-step",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("RESOLVE ↓"),
                    lead: "Resolve Backwards (Top-to-Bottom):",
                    body: &[
                        t("Once both players pass, the Chain locks shut and resolves in reverse order—newest link first, down to "),
                        tag("Chain Link 1"),
                        t("—with each negated link skipped."),
                    ],
                },
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("Zero Mid-Chain Interruptions: "),
                t("Once a Chain begins resolving, "),
                strong("no new cards or effects can activate"),
                t(" until the entire Chain finishes. Triggers met mid-Chain wait and start a brand-new Chain right afterward (ordered via "),
                lesson_link(
                    "Chain Blocking & Simultaneous Triggers (2.4)",
                    BootcampChapterKey::Chains,
                    "chain-blocking-segoc",
                ),
                t(")."),
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("Activated Spells & Traps Don't Leave Immediately: "),
                t("Normal/Quick-Play Spells (like "),
                card("Raigeki", 12580477),
                t(" or "),
                card("Reinforcement of the Army", 32807846),
                t(") and Normal/Counter Traps aren't sent to the GY upon activation—unless another card removes them first, they stay in their Spell & Trap Zone until the "),
                strong("entire Chain finishes"),
                t(" (see "),
                lesson_link(
                    "Resolving Without Effect (2.5)",
                    BootcampChapterKey::Chains,
                    "fizzling-resolving-without-effect",
                ),
                t(" for Continuous/Field/Equip cards)."),
            ]),
        ],
        common_mistake: &[
            t("Resolving "),
            tag("Chain Link 1"),
            t(" immediately before asking if the opponent has a response, or trying to activate a fresh card halfway through a resolving Chain."),
        ],
        golden_takeaway: &[
            t("Chains build bottom-to-top ("),
            tag("Link 1 → Link 2 → Link 3"),
            t(") and resolve backwards ("),
            tag("Link 3 → Link 2 → Link 1"),
            t(") with zero interruptions mid-resolution."),
        ],
    },
    BootcampLessonMeta {
        slug: "spell-speeds-damage-step",
        code: "2.2",
        title: "Spell Speeds 1, 2 & 3",
        short_title: "Spell Speeds",
        why_it_matters: &[
            t("Not every card is fast enough to respond to every other card. "),
            kw("Spell Speed"),
            t(" defines the 3 official Spell Speeds that tell you which responses are legal—and why "),
            strong("Counter Traps"),
            t(" sit alone at the top."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("CHAIN"),
                    lead: "Equal-or-Higher Rule (Fast Responses):",
                    body: &[
                        t("To chain to any card already on the Chain, your response must be "),
                        strong("Spell Speed 2 or higher"),
                        t(" and at least as fast as the current top Chain Link."),
                    ],
                },
                StructuredListItem {
                    badge: Some("SPEED 3"),
                    lead: "Why Counter Traps Lock Out Fast Effects:",
                    body: &[
                        t("Once a "),
                        kw("Counter Trap (↩)"),
                        t(" ("),
                        tag("Spell Speed 3"),
                        t(", see "),
                        lesson_link(
                            "Spells & Traps (1.2)",
                            BootcampChapterKey::Anatomy,
                            "spells-traps-icons",
                        ),
                        t(") hits the Chain, "),
                        strong("no Spell Speed 2 effect can answer it"),
                        t("—not even "),
                        quote(&[qt_cond("(Quick Effect)")]),
                        t(" monster negates ("),
                        lesson_link(
                            "Monster Effect Types (1.8)",
                            BootcampChapterKey::Anatomy,
                            "monster-effect-types",
                        ),
                        t("). Only another Counter Trap can chain."),
                    ],
                },
                StructuredListItem {
                    badge: Some("SPEED 1"),
                    lead: "Why Slow Effects Only Start Chains:",
                    body: &[
                        t("Spell Speed 1 Spells and "),
                        kw("Ignition Effects"),
                        t(" can start a new Chain during your open Main Phase, never manually chain to another card—the single exception is simultaneous "),
                        strong("Trigger Effects"),
                        t(" stacking together at the start of a Chain via "),
                        lesson_link(
                            "Chain Blocking & Simultaneous Triggers (2.4)",
                            BootcampChapterKey::Chains,
                            "chain-blocking-segoc",
                        ),
                        t("."),
                    ],
                },
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("GY & Already Face-Up Spell/Trap Effects: "),
                t("Spell Speed distinguishes "),
                strong("card activations"),
                t(" from "),
                strong("effect activations"),
                t(" once a card is already face-up or in the GY (see "),
                lesson_link(
                    "Activation vs. Effect (5.6)",
                    BootcampChapterKey::Rulings,
                    "activation-vs-effect",
                ),
                t("). All face-up Spell effects and Spell GY effects (even Quick-Play GY effects) are "),
                tag("Spell Speed 1"),
                t(", whereas face-up Continuous Trap effects and Trap GY effects (including Counter Trap GY effects) are "),
                tag("Spell Speed 2"),
                t("."),
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("Unrespondable Effects (the \"Spell Speed 4\" Myth): "),
                t("Official Yu-Gi-Oh! rules have "),
                strong("only Spell Speeds 1, 2, and 3"),
                t("—there is no Spell Speed 4 tier. Effects saying "),
                quote(&[qt_plain("cannot activate cards or effects in response")]),
                t(" keep their printed Spell Speed while locking responses: "),
                card("Super Polymerization", 48130397),
                t(" stops both players from responding, whereas "),
                card("Accesscode Talker", 86066372),
                t(" stops all of your opponent's responses. Partial locks leave specific openings—"),
                card("Dark Ruler No More", 54693926),
                t(" only blocks monster effects (letting Traps like "),
                card("Infinite Impermanence", 10045474),
                t(" or Spells chain), and "),
                card("Forbidden Droplet", 24299458),
                t(" only locks out the card types you sent as cost. Even a "),
                tag("Spell Speed 3"),
                t(" Counter Trap like "),
                card("Solemn Judgment", 41420027),
                t(" cannot respond to full locks like Super Polymerization or Accesscode Talker, though it can still answer partial locks like Dark Ruler No More (which only blocks monster effects)."),
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("One combat exception: "),
                t("Inside the Battle Phase's "),
                tag("Damage Step"),
                t(", most normal Spell Speed 2 effects are temporarily restricted while Counter Traps ("),
                tag("Spell Speed 3"),
                t(") remain legal—see "),
                lesson_link(
                    "Battle Phase & Replay (3.4)",
                    BootcampChapterKey::Board,
                    "battle-phase-combat-replay",
                ),
                t(" for the complete combat breakdown."),
            ]),
        ],
        common_mistake: &[
            t("Trying to chain a "),
            tag("Spell Speed 2"),
            t(" Quick Effect to a "),
            card("Solemn Judgment", 41420027),
            t(" ("),
            tag("Spell Speed 3"),
            t("), or trying to chain a "),
            tag("Spell Speed 1"),
            t(" Normal Spell to an opponent's activation."),
        ],
        golden_takeaway: &[
            tag("Spell Speed 1"),
            t(" starts Chains; "),
            tag("Spell Speed 2"),
            t(" responds to Speed 1 or 2; "),
            tag("Spell Speed 3"),
            t(" (Counter Traps) beats everything except another Counter Trap."),
        ],
    },
    BootcampLessonMeta {
        slug: "priority-fast-effect-timing",
        code: "2.3",
        title: "Turn Player Priority & Fast Effect Timing",
        short_title: "Priority & Timing",
        why_it_matters: &[
            t("Even when both players hold "),
            tag("Spell Speed 2"),
            t(" cards, you cannot interrupt at any random moment. "),
            kw("Turn Player Priority"),
            t(" and "),
            kw("Open vs. Closed Game States"),
            t(" decide who gets the first action and when Fast Effects can legally fire."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("OPEN"),
                    lead: "Open Game State (Turn Player Priority):",
                    body: &[
                        t("At the start of any phase—or after a Chain or action finishes clearing—the game enters an "),
                        kw("Open Game State"),
                        t(". The "),
                        strong("Turn Player always has Priority"),
                        t(" to take the first "),
                        tag("Spell Speed 1"),
                        t(" action (Normal or Inherent Summon, Normal Spell, Ignition Effect, Set, or manual Battle Position change) or declare they are leaving the phase. The opponent "),
                        strong("cannot"),
                        t(" activate Fast Effects ("),
                        tag("Spell Speed 2+"),
                        t(") before the Turn Player acts or passes."),
                    ],
                },
                StructuredListItem {
                    badge: Some("CLOSED"),
                    lead: "Closed Game State / Response Window:",
                    body: &[
                        t("Immediately after an action that does not start a Chain—drawing for turn, a Normal/Inherent Summon, Setting a card, or declaring an attack—the game enters a "),
                        kw("Closed Game State"),
                        t(". First check "),
                        strong("Trigger Effects"),
                        t(" (stacked via "),
                        lesson_link(
                            "Simultaneous Triggers (2.4)",
                            BootcampChapterKey::Chains,
                            "chain-blocking-segoc",
                        ),
                        t("); if none activate, the Turn Player may activate a Fast Effect, then the Opponent may activate a Fast Effect. Only when both players pass does the game return to an Open Game State."),
                    ],
                },
                StructuredListItem {
                    badge: Some("CHAIN"),
                    lead: "Chain-Building Response Priority:",
                    body: &[
                        t("The instant you activate a card or effect as "),
                        tag("Chain Link 1"),
                        t(", "),
                        strong("response priority passes immediately to your opponent"),
                        t(". They get the first chance to chain a Fast Effect; you can only chain your own Fast Effect as "),
                        tag("Chain Link 2"),
                        t(" if your opponent declines to respond first. You cannot self-chain a Fast Effect to shield your own Spell—stacking your own Chain Link 1 and Chain Link 2 before your opponent can respond works "),
                        strong("only"),
                        t(" with simultaneous Trigger Effects (see "),
                        lesson_link(
                            "Chain Blocking & Simultaneous Triggers (2.4)",
                            BootcampChapterKey::Chains,
                            "chain-blocking-segoc",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("EXIT"),
                    lead: "Passing Priority to Leave a Phase:",
                    body: &[
                        t("Declaring that you want to leave a phase (e.g., "),
                        tag("Main Phase 1 → Battle Phase"),
                        t(" or "),
                        tag("Main Phase 1 → End Phase"),
                        t("—see "),
                        lesson_link(
                            "Turn Phases (3.2)",
                            BootcampChapterKey::Board,
                            "turn-phases",
                        ),
                        t(") passes priority to your opponent for one final Fast Effect window inside that phase—such as the "),
                        strong("End of Main Phase"),
                        t(" window for "),
                        card("Nibiru, the Primal Being", 27204311),
                        t(". If your opponent activates a card there, you "),
                        strong("still remain in the current phase"),
                        t(" after that Chain resolves."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Trying to fire "),
            card("Book of Moon", 14087893),
            t(" or "),
            card("Infinite Impermanence", 10045474),
            t(" the moment your opponent enters Main Phase 1 before they take an action—or assuming "),
            card("Nibiru, the Primal Being", 27204311),
            t(" at End of Main Phase forces them into the Battle Phase."),
        ],
        golden_takeaway: &[
            t("Turn Player acts first in an "),
            kw("Open Game State"),
            t("; after any non-Chain action check "),
            strong("Triggers → Turn Player Fast Effects → Opponent Fast Effects"),
            t("; leaving a phase requires both players to pass."),
        ],
    },
    BootcampLessonMeta {
        slug: "chain-blocking-segoc",
        code: "2.4",
        title: "Chain Blocking & Simultaneous Triggers",
        short_title: "Chain Blocking",
        why_it_matters: &[
            t("When two of your Trigger Effects meet their condition at the exact same moment—such as a Synchro Summon—you choose which one becomes "),
            tag("Chain Link 1"),
            t(" and which sits above it as "),
            tag("Chain Link 2"),
            t(". Putting a shield at "),
            tag("Chain Link 2"),
            t(" "),
            kw("Chain Blocks"),
            t(" your key search from "),
            card("Ash Blossom & Joyous Spring", 14558127),
            t("."),
        ],
        walkthrough: &[
            WalkthroughBlock::Paragraph(&[
                t("When multiple "),
                kw("Trigger Effects"),
                t(" (see "),
                lesson_link(
                    "Monster Effect Types (1.8)",
                    BootcampChapterKey::Anatomy,
                    "monster-effect-types",
                ),
                t(") meet their condition at the same time, official rules sort mandatory and optional effects onto the Chain in four strict steps (often nicknamed "),
                kw("SEGOC"),
                t("—Simultaneous Effects Go On Chain):"),
            ]),
            WalkthroughBlock::LadderList(&[
                StructuredListItem {
                    badge: Some("STEP 1"),
                    lead: "Turn Player Mandatory Triggers:",
                    body: &[t(
                        "Mandatory Trigger Effects of the Turn Player must go onto the Chain first.",
                    )],
                },
                StructuredListItem {
                    badge: Some("STEP 2"),
                    lead: "Opponent Mandatory Triggers:",
                    body: &[t(
                        "Next, the Non-Turn Player's mandatory Trigger Effects stack directly on top.",
                    )],
                },
                StructuredListItem {
                    badge: Some("STEP 3"),
                    lead: "Turn Player Optional Triggers (Your Choice):",
                    body: &[
                        t("You choose the exact order among your own optional triggers—this is where "),
                        kw("Chain Blocking"),
                        t(" happens."),
                    ],
                },
                StructuredListItem {
                    badge: Some("STEP 4"),
                    lead: "Opponent Optional Triggers → Fast Effects:",
                    body: &[t(
                        "Opponent places optional triggers next; only after all simultaneous triggers are placed can either player chain Fast Effects (Spell Speed 2+).",
                    )],
                },
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("How Chain Blocking Works: "),
                t("When two of your optional Trigger Effects meet their timing at once (such as a "),
                lesson_link(
                    "Synchro Summon (4.3)",
                    BootcampChapterKey::Summoning,
                    "synchro-summoning",
                ),
                t(" sending material to the GY), placing your key search at "),
                tag("Chain Link 1"),
                t(" and a second trigger on top at "),
                tag("Chain Link 2"),
                t(" blocks cards that say "),
                quote(&[qt_cond("When a card or effect is activated"), qt_punct(":")]),
                t("—because those responses can only answer the immediately preceding top link."),
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("What Chain Blocking Does Not Stop: "),
                t("Field-targeting negates (see "),
                lesson_link(
                    "Targeting Rules (1.6)",
                    BootcampChapterKey::Anatomy,
                    "targeting-vs-nontargeting",
                ),
                t(") do not care what "),
                tag("Chain Link 2"),
                t(" is—they target your "),
                tag("Chain Link 1"),
                t(" monster directly on the field as "),
                tag("Chain Link 3"),
                t(" and negate its effect before it resolves."),
            ]),
        ],
        common_mistake: &[
            t("Assuming a "),
            kw("Chain Block"),
            t(" stops every disruption against "),
            tag("Chain Link 1"),
            t(". It blocks "),
            quote(&[qt_cond("When... is activated")]),
            t(" responses like "),
            card("Ash Blossom & Joyous Spring", 14558127),
            t(" and "),
            card("Baronne de Fleur", 84815190),
            t(", while "),
            card("Effect Veiler", 97268402),
            t(" and "),
            card("Infinite Impermanence", 10045474),
            t(" still reach "),
            tag("Chain Link 1"),
            t(" on the field."),
        ],
        golden_takeaway: &[
            t("Use "),
            kw("Simultaneous Trigger Ordering"),
            t(" to place your most important trigger at "),
            tag("Chain Link 1"),
            t(" and a shield trigger at "),
            tag("Chain Link 2"),
            t("—blocking "),
            quote(&[qt_cond("When... activated")]),
            t(" negates while remembering field targets still reach "),
            tag("Chain Link 1"),
            t("."),
        ],
    },
    BootcampLessonMeta {
        slug: "fizzling-resolving-without-effect",
        code: "2.5",
        title: "Resolving Without Effect (\"Fizzling\")",
        short_title: "Resolving Without Effect",
        why_it_matters: &[
            t("An effect can fail to do anything even when "),
            strong("nothing negated it"),
            t(". Players call this "),
            kw("Fizzling"),
            t(" (officially "),
            strong("Resolving Without Effect"),
            t(")—knowing the 3 causes explains why "),
            card("Mystical Space Typhoon", 5318639),
            t(" (often shortened to "),
            strong("MST"),
            t(") stops Continuous Spells while leaving Normal Spells untouched."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("FIELD"),
                    lead: "Field Presence Lost (Continuous / Field / Equip / Pendulum):",
                    body: &[
                        t("Continuous Spells/Traps, Field Spells, Equip Spells, and "),
                        lesson_link(
                            "Pendulum Zone Spell Cards (4.6)",
                            BootcampChapterKey::Summoning,
                            "pendulum-scales-extra-deck",
                        ),
                        t(" "),
                        strong("must"),
                        t(" stay face-up on the field to resolve—removing them mid-Chain stops their effect (why players joke \"MST negates\"). By contrast, Normal Spells and Normal Traps do not need to stay on the field and still resolve even if destroyed."),
                    ],
                },
                StructuredListItem {
                    badge: Some("TARGET"),
                    lead: "Targets Gone or No Longer Valid:",
                    body: &[
                        t("If every target chosen before "),
                        tag(";"),
                        t(" (see "),
                        lesson_link(
                            "Targeting Rules (1.6)",
                            BootcampChapterKey::Anatomy,
                            "targeting-vs-nontargeting",
                        ),
                        t(") leaves its zone or stops matching "),
                        quote(&[qt_eff("that target")]),
                        t("—such as flipping a monster face-down with "),
                        card("Book of Moon", 14087893),
                        t(" or banishing a GY target with "),
                        card("Called by the Grave", 24224830),
                        t("—the Chain Link resolves without effect. On multi-target effects, wording like "),
                        quote(&[qt_eff("them")]),
                        t(" or "),
                        quote(&[qt_eff("those targets")]),
                        t(" still resolves as much as possible on the remaining valid target(s), whereas "),
                        quote(&[qt_eff("both")]),
                        t(" or "),
                        quote(&[qt_eff("all")]),
                        t(" requires every target to stay valid or the entire effect resolves without effect."),
                    ],
                },
                StructuredListItem {
                    badge: Some("UNMET"),
                    lead: "Resolution Requirement Unmet:",
                    body: &[
                        t("If Part A fails before a dependent connecting phrase (see "),
                        lesson_link(
                            "Connecting Phrases (2.6)",
                            BootcampChapterKey::Chains,
                            "conjunctions-causation",
                        ),
                        t("), or 0 legal targets remain in your Deck at resolution, the remaining effect cannot apply."),
                    ],
                },
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("Why Fizzling Is Not Negation: "),
                t("Costs paid before "),
                tag(";"),
                t(" (see "),
                lesson_link(
                    "Cost & Target (1.4)",
                    BootcampChapterKey::Anatomy,
                    "cost-target-semicolon",
                ),
                t(") are never refunded—and because the card was legally activated and resolved on the Chain, "),
                strong("any once-per-turn limit printed on the card is still spent"),
                t(" (see "),
                lesson_link(
                    "Once-Per-Turn Limits (5.5)",
                    BootcampChapterKey::Rulings,
                    "opt-rules",
                ),
                t(")."),
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("Activation Legality Upfront: "),
                t("Every card or effect must still have a "),
                strong("legal resolution at the moment you activate it"),
                t("—you cannot activate "),
                card("Raigeki", 12580477),
                t(" when your opponent controls 0 monsters, or "),
                card("Reinforcement of the Army", 32807846),
                t(" with 0 Warriors in your Deck. "),
                kw("Resolving Without Effect"),
                t(" only happens when an activation was legal upfront and the board or Deck changed mid-Chain before resolution."),
            ]),
        ],
        common_mistake: &[
            t("Chaining "),
            card("Mystical Space Typhoon", 5318639),
            t(" to a Normal Spell like "),
            card("Reinforcement of the Army", 32807846),
            t(" expecting to stop its search—Normal Spells still resolve after being destroyed. Only Continuous, Field, Equip, and Pendulum Zone cards must stay face-up on the field to resolve."),
        ],
        golden_takeaway: &[
            kw("Resolving Without Effect"),
            t(" is not negation: costs stay paid and all once-per-turn limits stay spent—only Continuous/Field/Equip/Pendulum Zone cards, lost targets, or unmet requirements fizzle."),
        ],
    },
    BootcampLessonMeta {
        slug: "conjunctions-causation",
        code: "2.6",
        title: "Connecting Phrases & Interactive Lab",
        short_title: "Connecting Phrases",
        why_it_matters: &[
            t("When a single effect performs "),
            strong("Action A"),
            t(" and "),
            strong("Action B"),
            t(", the connecting phrase between them settles two rules at once: whether "),
            strong("Action B"),
            t(" still happens if "),
            strong("Action A"),
            t(" fails ("),
            lesson_link(
                "Resolving Without Effect (2.5)",
                BootcampChapterKey::Chains,
                "fizzling-resolving-without-effect",
            ),
            t("), and whether they occur together or one after another ("),
            lesson_link(
                "Missing the Timing (2.7)",
                BootcampChapterKey::Chains,
                "conjunctions-missing-timing",
            ),
            t(")."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("A → B"),
                    lead: "Dependent (Needs A):",
                    body: &[
                        quote(&[qt_conj("and if you do")]),
                        t(" and "),
                        quote(&[qt_conj("then")]),
                        t(" require Action A to succeed before Action B can happen—if A fails at resolution, B does not apply."),
                    ],
                },
                StructuredListItem {
                    badge: Some("A + B"),
                    lead: "Independent (Either works):",
                    body: &[
                        quote(&[qt_conj("also")]),
                        t(" and "),
                        quote(&[qt_conj("also, after that")]),
                        t(" resolve as much as legally possible—even if Action A fails, Action B still applies."),
                    ],
                },
                StructuredListItem {
                    badge: Some("BOTH"),
                    lead: "All-or-Nothing (Needs both):",
                    body: &[
                        t("Plain "),
                        quote(&[qt_conj("and")]),
                        t(" requires both Action A and Action B to be legally possible at resolution; if either cannot happen, neither happens."),
                    ],
                },
                StructuredListItem {
                    badge: Some("TIME"),
                    lead: "Same Time vs. After A:",
                    body: &[
                        quote(&[qt_conj("and if you do")]),
                        t(", "),
                        quote(&[qt_conj("also")]),
                        t(", and "),
                        quote(&[qt_conj("and")]),
                        t(" happen at the "),
                        tag("Same time"),
                        t(" (safe for optional "),
                        quote(&[qt_cond("When")]),
                        t(" triggers), while "),
                        quote(&[qt_conj("then")]),
                        t(" and "),
                        quote(&[qt_conj("also, after that")]),
                        t(" happen "),
                        tag("After A"),
                        t(" (making B the final event)."),
                    ],
                },
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("Compiler Tag Legend: "),
                t("YGO Card Compiler combines both axes into one tag—"),
                tag("Same time"),
                t(" vs. "),
                tag("After A"),
                t(" for timing, paired with "),
                tag("Needs A"),
                t(", "),
                tag("Either works"),
                t(", or "),
                tag("Needs both"),
                t(" for whether Part B depends on Part A."),
            ]),
        ],
        common_mistake: &[
            t("Treating "),
            quote(&[qt_conj("and if you do")]),
            t(" and "),
            quote(&[qt_conj("then")]),
            t(" as identical. Both require A for B, yet "),
            quote(&[qt_conj("and if you do")]),
            t(" is "),
            tag("Same time"),
            t(" (safe) while "),
            quote(&[qt_conj("then")]),
            t(" is "),
            tag("After A"),
            t(" (can cause optional "),
            quote(&[qt_cond("When")]),
            t(" triggers to miss timing)."),
        ],
        golden_takeaway: &[
            t("Two questions decode all 5 connecting phrases: "),
            strong("Does B need A?"),
            t(" ("),
            tag("Needs A"),
            t(" / "),
            tag("Either works"),
            t(" / "),
            tag("Needs both"),
            t(") and "),
            strong("do they happen together or one after another?"),
            t(" ("),
            tag("Same time"),
            t(" / "),
            tag("After A"),
            t(")."),
        ],
    },
    BootcampLessonMeta {
        slug: "conjunctions-missing-timing",
        code: "2.7",
        title: "Missing the Timing",
        short_title: "Missing the Timing",
        why_it_matters: &[
            t("Sometimes an optional "),
            quote(&[
                qt_cond("When..."),
                qt_punct(":"),
                qt_plain(" "),
                qt_eff("You can"),
            ]),
            t(" trigger cannot activate even though its event occurred. Knowing the "),
            strong("Last-Event Rule"),
            t(" and its 3 causes removes every surprise."),
        ],
        walkthrough: &[
            WalkthroughBlock::Paragraph(&[
                strong("The \"Last Event\" Rule: "),
                t("An optional "),
                quote(&[
                    qt_cond("When [event]"),
                    qt_punct(":"),
                    qt_plain(" "),
                    qt_eff("You can..."),
                ]),
                t(" Trigger Effect can only activate if its trigger was the "),
                strong("very last thing to happen"),
                t(". If anything happens after it, it misses its activation window. By contrast, "),
                quote(&[
                    qt_cond("If [event]"),
                    qt_punct(":"),
                    qt_plain(" "),
                    qt_eff("You can..."),
                ]),
                t(" triggers and mandatory triggers (no "),
                quote(&[qt_eff("You can")]),
                t(") "),
                strong("never miss timing"),
                t("."),
            ]),
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("AFTER"),
                    lead: "One-After-Another Connecting Phrases:",
                    body: &[
                        t("Effects connected by "),
                        quote(&[qt_conj("then")]),
                        t(" or "),
                        quote(&[qt_conj("also, after that")]),
                        t(" perform Action B strictly after Action A (see "),
                        lesson_link(
                            "Connecting Phrases (2.6)",
                            BootcampChapterKey::Chains,
                            "conjunctions-causation",
                        ),
                        t("), so Action B becomes the final event and blocks optional "),
                        quote(&[qt_cond("When")]),
                        t(" triggers tied to Action A."),
                    ],
                },
                StructuredListItem {
                    badge: Some("LINK 2+"),
                    lead: "Resolving at Chain Link 2 or Higher:",
                    body: &[
                        t("When a card resolves at "),
                        tag("Chain Link 2+"),
                        t(" (see "),
                        lesson_link(
                            "Chains & Resolve Backwards (2.1)",
                            BootcampChapterKey::Chains,
                            "chains-lifo",
                        ),
                        t("), "),
                        tag("Chain Link 1"),
                        t(" still finishes afterward—becoming the last event before any new triggers can activate."),
                    ],
                },
                StructuredListItem {
                    badge: Some("COST"),
                    lead: "Activation Costs & Summon Material:",
                    body: &[
                        t("Sending a monster to the GY to pay a Cost before "),
                        tag(";"),
                        t(" ("),
                        lesson_link(
                            "Cost & Target (1.4)",
                            BootcampChapterKey::Anatomy,
                            "cost-target-semicolon",
                        ),
                        t("), Tributing it ("),
                        lesson_link(
                            "Tribute Summon (3.5)",
                            BootcampChapterKey::Board,
                            "main-deck-summoning",
                        ),
                        t("), or using it as "),
                        lesson_link(
                            "Synchro (4.3)",
                            BootcampChapterKey::Summoning,
                            "synchro-summoning",
                        ),
                        t(" or "),
                        lesson_link(
                            "Link Material (4.5)",
                            BootcampChapterKey::Summoning,
                            "link-emz-colinking",
                        ),
                        t(" makes activating the effect or completing the Summon the final event instead of the card hitting the GY."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Worrying that an "),
            quote(&[
                qt_cond("If..."),
                qt_punct(":"),
                qt_plain(" "),
                qt_eff("You can"),
            ]),
            t(" card missed timing, or chaining a revival card at "),
            tag("Chain Link 2"),
            t(" to summon an optional "),
            quote(&[qt_cond("When")]),
            t(" monster and expecting its trigger to fire."),
        ],
        golden_takeaway: &[
            t("Only "),
            strong("optional "),
            quote(&[
                qt_cond("When..."),
                qt_punct(":"),
                qt_plain(" "),
                qt_eff("You can"),
            ]),
            t(" triggers can miss timing—caused by "),
            tag("After A"),
            t(" connectors ("),
            quote(&[qt_conj("then")]),
            t(" / "),
            quote(&[qt_conj("also, after that")]),
            t("), "),
            tag("Chain Link 2+"),
            t(" resolution, or Costs ("),
            tag(";"),
            t(") / Summon Material. "),
            quote(&[qt_cond("If")]),
            t(" and mandatory triggers "),
            strong("never"),
            t(" miss timing."),
        ],
    },
];

pub const MODULE3_LESSONS: [BootcampLessonMeta; 7] = [
    BootcampLessonMeta {
        slug: "duel-setup-win-conditions",
        code: "3.1",
        title: "Duel Setup, Win Conditions & Deck Rules",
        short_title: "Duel Setup & Rules",
        why_it_matters: &[
            t("Before Turn 1 starts, every official Duel follows the same foundation: "),
            strong("8,000 Life Points"),
            t(", a "),
            strong("5-card opening hand"),
            t(", three clear ways to win, and standardized Deck and Match limits."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("START"),
                    lead: "Duel Start (8,000 LP & 5 Cards):",
                    body: &[
                        t("Both duelists begin at "),
                        strong("8,000 Life Points (LP)"),
                        t(" and draw a "),
                        strong("5-card opening hand"),
                        t(". Yu-Gi-Oh! has "),
                        strong("no mulligans"),
                        t("—you must keep your 5-card opening hand, which makes consistent 40-card deckbuilding critical. Before Game 1, a coin flip or rock-paper-scissors winner chooses whether to go first or second (in Games 2 and 3 of a Match, the loser of the previous game chooses)."),
                    ],
                },
                StructuredListItem {
                    badge: Some("1ST / 2ND"),
                    lead: "Going First vs. Going Second Tradeoffs:",
                    body: &[
                        strong("Going 1st"),
                        t(" sets up monsters and face-down Traps unopposed, but "),
                        strong("skips the Turn 1 Draw Phase draw and the Battle Phase"),
                        t(". "),
                        strong("Going 2nd"),
                        t(" draws a "),
                        strong("6th card"),
                        t(" on Turn 2 and gets the first Battle Phase (see "),
                        lesson_link(
                            "Turn Phases (3.2)",
                            BootcampChapterKey::Board,
                            "turn-phases",
                        ),
                        t("), giving you an extra card—including cards that disrupt the opponent or break established fields (covered in "),
                        lesson_link(
                            "Hand Traps & Board Breakers (5.4)",
                            BootcampChapterKey::Rulings,
                            "hand-traps-counterplay",
                        ),
                        t(")—to answer the Turn 1 board."),
                    ],
                },
                StructuredListItem {
                    badge: Some("WIN"),
                    lead: "The 3 Official Win Conditions:",
                    body: &[
                        t("1) Reduce your opponent's LP to "),
                        strong("0"),
                        t(" via battle or effect damage; 2) "),
                        kw("Deck Out"),
                        t("—your opponent is required to draw (for turn or by effect) without enough cards left in their Main Deck to complete the draw; or 3) an "),
                        kw("Alternate Win Condition"),
                        t(" printed on a card, such as holding all 5 pieces of "),
                        card("Exodia the Forbidden One", 33396948),
                        t(" in your hand. Winning on Turn 1 before the opponent ever takes a turn (via burn damage, Deck Out, or an Alternate Win Condition) is called an "),
                        kw("FTK (First-Turn Kill)"),
                        t("."),
                    ],
                },
                StructuredListItem {
                    badge: Some("DECK"),
                    lead: "Deck Construction, Best-of-3 Matches & Forbidden/Limited List:",
                    body: &[
                        t("Your "),
                        strong("Main Deck"),
                        t(" holds "),
                        tag("40–60 cards"),
                        t(" (40 maximizes consistency and reduces "),
                        kw("Brick"),
                        t(" dead hands), "),
                        lesson_link(
                            "Extra Deck (4.1)",
                            BootcampChapterKey::Summoning,
                            "extra-deck-rules",
                        ),
                        t(" holds "),
                        tag("0–15"),
                        t(", and "),
                        kw("Side Deck"),
                        t(" holds "),
                        tag("0–15"),
                        t(" for 1-for-1 swaps in a "),
                        strong("Best-of-3 Match"),
                        t(". Max "),
                        strong("3 copies"),
                        t(" per card name across all three decks—unless capped at "),
                        tag("Forbidden (0)"),
                        t(", "),
                        tag("Limited (1)"),
                        t(", or "),
                        tag("Semi-Limited (2)"),
                        t(" on the banlist for your format: Western "),
                        strong("TCG (Trading Card Game)"),
                        t(", Asian "),
                        strong("OCG (Official Card Game)"),
                        t(", or digital "),
                        strong("Master Duel"),
                        t("."),
                    ],
                },
                StructuredListItem {
                    badge: Some("ECONOMY"),
                    lead: "Card Advantage (+1, 1-for-1, −1):",
                    body: &[
                        t("With no mana system, your main resource is "),
                        kw("Card Advantage"),
                        t(" (net cards across hand and field): trading 1 card for 1 threat is "),
                        tag("1-for-1"),
                        t(", "),
                        card("Pot of Desires", 35261759),
                        t(" (spend 1, draw 2) is "),
                        tag("+1"),
                        t(", and extra discard costs start at "),
                        tag("−1"),
                        t("."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Packing 55–60 random cards into a Main Deck without a specific reason, or drawing a 6th card on Turn 1 when Going 1st."),
        ],
        golden_takeaway: &[
            t("Start at "),
            strong("8,000 LP / 5 cards"),
            t("; win by "),
            strong("0 LP, Deck Out, or Alternate Win"),
            t("; build "),
            tag("40–60 Main / 0–15 Extra / 0–15 Side"),
            t(" with max 3 copies per card name."),
        ],
    },
    BootcampLessonMeta {
        slug: "turn-phases",
        code: "3.2",
        title: "The 6 Official Turn Phases",
        short_title: "Turn Phases",
        why_it_matters: &[
            t("Every Yu-Gi-Oh! turn follows a strict "),
            strong("6-phase clock"),
            t(". Knowing what actions are legal in each phase—and which phases Going 1st skips—prevents illegal activations and missed End Phase triggers."),
        ],
        walkthrough: &[
            WalkthroughBlock::StepList(&[
                StructuredListItem {
                    badge: Some("EARLY TURN"),
                    lead: "Using Draw & Standby Fast-Effect Windows:",
                    body: &[
                        t("Right after the Draw Phase draw (or in the Standby Phase on Turn 1), both players receive Fast Effect windows before Main Phase 1 opens (see "),
                        lesson_link(
                            "Priority & Timing (2.3)",
                            BootcampChapterKey::Chains,
                            "priority-fast-effect-timing",
                        ),
                        t("). Fire turn-stoppers like "),
                        card("Dimension Shifter", 91800273),
                        t(" or disruptive Traps here to cut off Slow Main Phase 1 Spells and Ignition Effects before they ever hit the board."),
                    ],
                },
                StructuredListItem {
                    badge: Some("MAIN PHASES"),
                    lead: "Deferring Traps & Combos to Main Phase 2:",
                    body: &[
                        t("Experienced duelists hold defensive Traps and non-combat "),
                        kw("extenders"),
                        t(" (extra Special Summon follow-ups) in hand during Main Phase 1, enter the Battle Phase to clear threats or force responses (see "),
                        lesson_link(
                            "Battle Phase & Replay (3.4)",
                            BootcampChapterKey::Board,
                            "battle-phase-combat-replay",
                        ),
                        t("), and then Set Traps and build follow-up boards safely in Main Phase 2. Remember: if you skip the Battle Phase, you forfeit Main Phase 2 completely and move straight to the End Phase."),
                    ],
                },
                StructuredListItem {
                    badge: Some("END PHASE"),
                    lead: "End Phase Ordering & the 6-Card Hand Limit:",
                    body: &[
                        t("End Phase Trigger Effects (such as "),
                        card("Albion the Branded Dragon", 87746184),
                        t("'s GY search, "),
                        quote(&[
                            qt_cond(
                                "During the End Phase, if this card is in the GY because it was sent there this turn",
                            ),
                            qt_punct(":"),
                        ]),
                        t(") activate and resolve in separate Chains during the End Phase. By contrast, delayed lingering effects that already resolved earlier in the turn (see "),
                        lesson_link(
                            "Floodgates & Conditions (5.3)",
                            BootcampChapterKey::Rulings,
                            "floodgates-disruption",
                        ),
                        t(") apply during the End Phase without starting a Chain. Examples include "),
                        card("Mirrorjade the Iceblade Dragon", 44146295),
                        t("'s board wipe and "),
                        card("S:P Little Knight", 29301450),
                        t("'s temporary banish return. The Turn Player sequences their own End Phase actions one by one before finally discarding down to "),
                        strong("6 cards in hand"),
                        t(" as the last action of the turn."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Setting all your defensive Traps or committing every extender during Main Phase 1 before attacking—exposing them to Battle Phase removal—or trying to enter Main Phase 2 after skipping the Battle Phase."),
        ],
        golden_takeaway: &[
            t("Use Draw and Standby Phase windows to disrupt before Main Phase 1, defer defensive Sets and follow-up boards to Main Phase 2 after combat, and sequence End Phase triggers before the 6-card hand-limit check."),
        ],
    },
    BootcampLessonMeta {
        slug: "playmat-zones-columns",
        code: "3.3",
        title: "The Playmat: Core Zones, Columns & Public Knowledge",
        short_title: "Playmat Zones",
        why_it_matters: &[
            t("Where a card sits—and how zones line up "),
            strong("vertically across the board"),
            t("—controls what information is "),
            kw("Public vs. Private Knowledge"),
            t(" and whether column effects like "),
            card("Infinite Impermanence", 10045474),
            t(" negate your Spells."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("ZONES"),
                    lead: "Core Zones & Public Resources:",
                    body: &[
                        t("Each player has 5 "),
                        kw("Main Monster Zones"),
                        t(", 5 "),
                        kw("Spell & Trap Zones"),
                        t(", 1 Field Zone, 2 shared "),
                        kw("Extra Monster Zones"),
                        t(" between both players (covered in "),
                        lesson_link(
                            "Extra Deck Rules (4.1)",
                            BootcampChapterKey::Summoning,
                            "extra-deck-rules",
                        ),
                        t("), Main Deck (40–60), Extra Deck (0–15), public "),
                        kw("Graveyard (GY)"),
                        t("—an active second hand in modern duels—and "),
                        kw("Banishment"),
                        t(" (Face-Up or Face-Down; see "),
                        lesson_link(
                            "Removal Ladder (5.1)",
                            BootcampChapterKey::Rulings,
                            "removal-hierarchy",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("INFO"),
                    lead: "Public vs. Private Knowledge (& Face-Down Banishment):",
                    body: &[
                        strong("Public Knowledge"),
                        t(" (either player may inspect or ask at any time) covers both GYs, face-up Banishment, face-up Extra Deck cards, face-up cards on the field, Life Points, and exact card counts in Hand, Main Deck, Extra Deck, and Face-Down Banishment. "),
                        strong("Private Knowledge"),
                        t(" stays hidden: cards in Hand, Main Deck order, Set cards on the field, and face-down Extra Deck cards. For "),
                        kw("Face-Down Banished"),
                        t(" cards (from "),
                        card("Pot of Desires", 35261759),
                        t(" or "),
                        card("Kashtira Fenrir", 32909498),
                        t("), "),
                        strong("only the owner may look at them"),
                        t(", and to card effects they have no printed name, Type, Attribute, or Level—making them nearly impossible to recover."),
                    ],
                },
                StructuredListItem {
                    badge: Some("COLUMNS"),
                    lead: "Watch Vertical Columns:",
                    body: &[
                        t("Every Main Monster Zone lines up vertically with your Spell & Trap Zone behind it and your opponent's opposite Main Monster Zone and Spell & Trap Zone. A Set "),
                        card("Infinite Impermanence", 10045474),
                        t(" that resolves on the field after negating its target negates "),
                        strong("all other Spell/Trap effects in that vertical column"),
                        t(" for the rest of the turn."),
                    ],
                },
                StructuredListItem {
                    badge: Some("FULL"),
                    lead: "When Zones Are Full:",
                    body: &[
                        t("If all "),
                        strong("5 Spell & Trap Zones"),
                        t(" are full (Set cards, Continuous/Equip cards, or "),
                        lesson_link(
                            "Pendulum Scales (4.6)",
                            BootcampChapterKey::Summoning,
                            "pendulum-scales-extra-deck",
                        ),
                        t("), you cannot activate or Set any Spell/Trap from hand—even "),
                        card("Raigeki", 12580477),
                        t(" or "),
                        card("Monster Reborn", 83764718),
                        t(" needs 1 open slot (only Field Spells use the Field Zone). If all "),
                        strong("5 Main Monster Zones"),
                        t(" are full, you must free a slot (Tribute or use material) or summon to an open Extra Monster Zone."),
                    ],
                },
                StructuredListItem {
                    badge: Some("FIELD"),
                    lead: "Independent Field Zones & Replacement:",
                    body: &[
                        t("Each player has their own "),
                        strong("independent Field Zone"),
                        t(" (so both players can control an active Field Spell like "),
                        card("Dragon Ravine", 62265044),
                        t(" or "),
                        card("Runick Fountain", 92107604),
                        t(" at once). Activating or Setting a new Field Spell over your own sends the old one to the GY by "),
                        strong("game mechanic"),
                        t("—not destruction, so "),
                        quote(&[qt_cond("if destroyed")]),
                        t(" effects do not trigger."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Activating your key Spell in the exact vertical column where your opponent just resolved a Set "),
            card("Infinite Impermanence", 10045474),
            t(", or asking to look through an opponent's face-down banished cards (only their owner may inspect them)."),
        ],
        golden_takeaway: &[
            t("Know every official playmat zone, track "),
            strong("Public vs. Private Knowledge"),
            t(" (only owners view Face-Down Banished cards), and dodge "),
            card("Infinite Impermanence", 10045474),
            t(" columns."),
        ],
    },
    BootcampLessonMeta {
        slug: "battle-phase-combat-replay",
        code: "3.4",
        title: "Battle Phase, Battle Damage & Battle Replay",
        short_title: "Battle & Replay",
        why_it_matters: &[
            t("Following the "),
            strong("4 Battle Phase sub-steps"),
            t(", when a "),
            kw("Battle Replay"),
            t(" triggers, "),
            kw("Battle Positions"),
            t(" & "),
            strong("ATK/DEF battle damage"),
            t(", and "),
            strong("Damage Step restrictions"),
            t(" keeps you from miscalculating lethal damage or walking into a combat trap."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("POS"),
                    lead: "Battle Positions & Manual Changes:",
                    body: &[
                        t("Monsters sit vertically in "),
                        strong("Attack Position"),
                        t(" or horizontally in "),
                        strong("Defense Position"),
                        t(". Each monster may change Battle Position manually "),
                        strong("once per turn"),
                        t(" during Main Phase 1 or 2—except on the turn it was summoned or Set, or after it declared an attack that turn."),
                    ],
                },
                StructuredListItem {
                    badge: Some("4 STEPS"),
                    lead: "Battle Step Attacks & Battle Replay:",
                    body: &[
                        t("During the "),
                        strong("Battle Step"),
                        t(" (inside the "),
                        lesson_link(
                            "Battle Phase (3.2)",
                            BootcampChapterKey::Board,
                            "turn-phases",
                        ),
                        t("), each face-up Attack Position monster can normally declare "),
                        strong("1 attack per Battle Phase"),
                        t("—including on the turn it was summoned (no summoning sickness). If the opponent's available attack targets change during the Battle Step before entering the Damage Step, a "),
                        kw("Battle Replay"),
                        t(" lets you pick a new target or cancel the attack (which still uses up that monster's attack for the turn). Changes inside the "),
                        strong("Damage Step"),
                        t(" never cause a Replay."),
                    ],
                },
                StructuredListItem {
                    badge: Some("COMBAT"),
                    lead: "Battle Damage & Edge Cases:",
                    body: &[
                        t("Equal ATK (1+) destroys "),
                        strong("both"),
                        t(" monsters with 0 damage, whereas "),
                        strong("0 ATK vs. 0 ATK"),
                        t(" destroys neither. Against Defense Position, ATK > DEF deals 0 damage without "),
                        kw("Piercing"),
                        t(", ATK < DEF inflicts recoil damage (DEF − ATK) to the attacker, and ATK = DEF destroys neither. Monsters that "),
                        quote(&[qt_plain("cannot be destroyed by battle")]),
                        t(" still deal and take normal Battle Damage in Attack Position."),
                    ],
                },
                StructuredListItem {
                    badge: Some("STATS"),
                    lead: "Original vs. Current Stats, ? Values & LP Loss Types:",
                    body: &[
                        t("Distinguish "),
                        strong("Original ATK/DEF"),
                        t(" (printed value) from "),
                        strong("Current ATK/DEF"),
                        t(" (modified value used in combat). Monsters printed with "),
                        tag("?"),
                        t(" ATK/DEF (like "),
                        card("Gren Maju Da Eiza", 36584821),
                        t(") have no set number in Deck or hand (so stat-based searchers like "),
                        card("Sangan", 26202165),
                        t(" cannot fetch them) and count as 0 on field until an effect sets their stats (like "),
                        card("Nibiru, the Primal Being", 27204311),
                        t("'s "),
                        lesson_link(
                            "Token (3.5)",
                            BootcampChapterKey::Board,
                            "main-deck-summoning",
                        ),
                        t("). Also keep "),
                        strong("Battle Damage"),
                        t(", "),
                        strong("Effect Damage"),
                        t(", and "),
                        strong("Paying LP"),
                        t(" (an activation cost—see "),
                        lesson_link(
                            "Cost & Target (1.4)",
                            BootcampChapterKey::Anatomy,
                            "cost-target-semicolon",
                        ),
                        t(") distinct."),
                    ],
                },
                StructuredListItem {
                    badge: Some("DAMAGE"),
                    lead: "Damage Step Restrictions & FLIP Timing:",
                    body: &[
                        t("Inside the "),
                        tag("Damage Step"),
                        t(" ("),
                        lesson_link(
                            "Spell Speeds (2.2)",
                            BootcampChapterKey::Chains,
                            "spell-speeds-damage-step",
                        ),
                        t("), most Fast Effects are locked out—only Counter Traps, ATK/DEF modifiers (up to Before Damage Calculation), "),
                        lesson_link(
                            "activation negates (5.6)",
                            BootcampChapterKey::Rulings,
                            "activation-vs-effect",
                        ),
                        t(", mandatory effects, and effects that specifically mention the Damage Step, flipping face-up, or battle destruction normally activate (unless printing "),
                        quote(&[qt_plain("(except during the Damage Step)")]),
                        t("). Attacked face-down monsters flip face-up "),
                        strong("Before Damage Calculation"),
                        t(" (not a "),
                        lesson_link(
                            "Flip Summon (3.5)",
                            BootcampChapterKey::Board,
                            "main-deck-summoning",
                        ),
                        t("), and "),
                        quote(&[qt_cond("FLIP"), qt_punct(":")]),
                        t(" effects activate "),
                        strong("After Damage Calculation"),
                        t(" even if destroyed in battle."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Assuming 0 ATK attacking 0 ATK destroys both monsters (neither is destroyed), or trying to manually switch a monster to Defense Position during Main Phase 2 after it attacked."),
        ],
        golden_takeaway: &[
            t("Track "),
            strong("Start → Battle → Damage → End Step"),
            t("; know ATK/DEF recoil and equal-ATK rules; a "),
            kw("Battle Replay"),
            t(" occurs whenever the opponent's available attack targets change during the Battle Step (never in the Damage Step)."),
        ],
    },
    BootcampLessonMeta {
        slug: "main-deck-summoning",
        code: "3.5",
        title: "Main Deck Summoning: Normal, Tribute, Flip, Inherent & Ritual",
        short_title: "Main Deck Summons",
        why_it_matters: &[
            t("You only get "),
            strong("one Normal Summon or Set per turn"),
            t(", while "),
            kw("Special Summons"),
            t(" are unlimited. Knowing which Main Deck summons consume that limit—and how Flip, Ritual, and Tokens behave—keeps your combos flowing."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("1/TURN"),
                    lead: "Normal Summon, Normal Set & Tribute Positions:",
                    body: &[
                        t("Your 1/turn Normal or Tribute Summon must be placed in "),
                        strong("face-up Attack Position"),
                        t(", while a Normal Set must be placed in "),
                        strong("face-down Defense Position"),
                        t(" (you can never Normal Summon in face-up Defense Position)."),
                    ],
                },
                StructuredListItem {
                    badge: Some("FLIP"),
                    lead: "Flip Summon vs. Attacked Face-Down:",
                    body: &[
                        t("A manual "),
                        kw("Flip Summon"),
                        t(" turns a previously Set monster to "),
                        strong("face-up Attack Position"),
                        t(" on a later Main Phase without using your Normal Summon. Being flipped by an opponent's attack still fires "),
                        quote(&[qt_cond("FLIP"), qt_punct(":")]),
                        t(" effects but does not count as a Flip Summon."),
                    ],
                },
                StructuredListItem {
                    badge: Some("FREE"),
                    lead: "Inherent vs. Activated Special Summons:",
                    body: &[
                        t("Special Summons let you pick either face-up Attack or face-up Defense Position (except "),
                        lesson_link(
                            "Link Monsters (4.5)",
                            BootcampChapterKey::Summoning,
                            "link-emz-colinking",
                        ),
                        t(", which have no DEF). Inherent summons have no "),
                        tag(": / ;"),
                        t(" and start no Chain ("),
                        lesson_link(
                            "The : / ; Chain Test (1.7)",
                            BootcampChapterKey::Anatomy,
                            "chain-litmus-test",
                        ),
                        t("), while Activated summons resolve inside a Chain—which controls when negation cards can stop them ("),
                        lesson_link(
                            "Summon Negation Windows (5.7)",
                            BootcampChapterKey::Rulings,
                            "summon-negation-windows",
                        ),
                        t("). Main Deck monsters printing "),
                        quote(&[qt_plain("Cannot be Normal Summoned/Set")]),
                        t(" follow the "),
                        lesson_link(
                            "Proper Summon Rule (4.1)",
                            BootcampChapterKey::Summoning,
                            "extra-deck-rules",
                        ),
                        t("."),
                    ],
                },
                StructuredListItem {
                    badge: Some("RITUAL"),
                    lead: "Ritual Summon Timing & Revival:",
                    body: &[
                        t("At resolution, Tribute monsters from your hand or field (not as cost) to summon a Ritual Monster from your hand—some Ritual Spells allow Levels equal or higher, while "),
                        card("Sprite's Blessing", 37626500),
                        t(" requires Levels that "),
                        strong("exactly equal"),
                        t(" the Ritual Monster's Level. Like Extra Deck monsters, Rituals obey the "),
                        lesson_link(
                            "Proper Summon Rule (4.1)",
                            BootcampChapterKey::Summoning,
                            "extra-deck-rules",
                        ),
                        t(" before you can revive them from the GY."),
                    ],
                },
                StructuredListItem {
                    badge: Some("TOKEN"),
                    lead: "Token Rules (Field-Only Normal Monsters):",
                    body: &[
                        t("Tokens count as "),
                        strong("Normal Monsters"),
                        t(" on the field and can be Tributed for costs or Tribute Summons, but vanish when leaving the field and can never be flipped face-down or banished face-down."),
                    ],
                },
            ]),
            WalkthroughBlock::Paragraph(&[
                t("Ready for Fusion, Synchro, Xyz, Link, and Pendulum? Continue to "),
                lesson_link(
                    "Extra Deck Rules (4.1)",
                    BootcampChapterKey::Summoning,
                    "extra-deck-rules",
                ),
                t(" right after the Board Playthrough Lab."),
            ]),
        ],
        common_mistake: &[
            t("Trying to Flip Summon a monster on the exact same turn you Set it, or trying to flip a "),
            kw("Token"),
            t(" face-down with "),
            card("Book of Moon", 14087893),
            t(" (Tokens can never be placed face-down)."),
        ],
        golden_takeaway: &[
            t("You get "),
            strong("1 Normal Summon/Set per turn"),
            t(" and unlimited Special Summons; Rituals live in the Main Deck; Tokens count as Normal Monsters and can be used for Tribute, Fusion, Synchro, and matching Link summons."),
        ],
    },
    BootcampLessonMeta {
        slug: "ritual-monsters",
        code: "3.6",
        title: "Ritual Monsters: Ritual Spells, Tribute Levels & Revival",
        short_title: "Ritual Monsters",
        why_it_matters: &[
            t("Ritual Monsters are blue-framed Main Deck monsters that "),
            strong("cannot be Normal Summoned or Set"),
            t(". They arrive only through a "),
            kw("Ritual Summon"),
            t(" performed by a matching Ritual Spell—so if you cannot read the pairing, the Level math, and the timing, the whole summon falls apart."),
        ],
        walkthrough: &[
            WalkthroughBlock::Paragraph(&[
                t("A Ritual Summon pairs a Ritual Monster in your hand with a Ritual Spell that is allowed to summon it. At resolution, the Spell Tributes monsters from your hand or field, then Special Summons the Ritual Monster. The Tributes are not a cost: they are chosen and sent only as the Spell resolves."),
            ]),
            WalkthroughBlock::StepList(&[
                StructuredListItem {
                    badge: Some("PAIR"),
                    lead: "Match the Ritual Spell to the Ritual Monster:",
                    body: &[
                        t("Read the Ritual Monster's first sentence. It either names an exact Ritual Spell—"),
                        card("Sauravis, the Ancient and Ascended", 4810828),
                        t(" pairs with "),
                        card("Sprite's Blessing", 37626500),
                        t("—or names a family, such as any \"Nekroz\" Ritual Spell. If the Spell cannot Ritual Summon that monster, the summon is illegal."),
                    ],
                },
                StructuredListItem {
                    badge: Some("LEVELS"),
                    lead: "Follow the Spell's Level requirement:",
                    body: &[
                        card("Sprite's Blessing", 37626500),
                        t(" demands Tributes whose total Levels "),
                        strong("exactly equal"),
                        t(" the Ritual Monster's Level, so Level 7 Sauravis needs exactly 7 Levels. "),
                        card("Chaos Form", 21082832),
                        t(" instead accepts total Levels "),
                        strong("equal to or higher"),
                        t(", and can even banish "),
                        card("Blue-Eyes White Dragon", 89631139),
                        t(" or "),
                        card("Dark Magician", 46986414),
                        t(" from your GY for the count."),
                    ],
                },
                StructuredListItem {
                    badge: Some("CHAIN"),
                    lead: "Activate first, Tribute at resolution:",
                    body: &[
                        t("A Ritual Spell is Spell Speed 1 and starts a Chain ("),
                        lesson_link(
                            "Spell Speeds (2.2)",
                            BootcampChapterKey::Chains,
                            "spell-speeds-damage-step",
                        ),
                        t("). Your opponent can respond, remove a planned Tribute, or negate the Spell before the Ritual Summon ever happens ("),
                        lesson_link(
                            "Summon Negation Windows (5.7)",
                            BootcampChapterKey::Rulings,
                            "summon-negation-windows",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("REVIVE"),
                    lead: "Proper Ritual Summon unlocks revival:",
                    body: &[
                        t("Ritual Monsters cannot be Special Summoned from the GY or Banishment until they have been properly Ritual Summoned once. A monster that says "),
                        quote(&[qt_plain("Must be Ritual Summoned")]),
                        t("—like "),
                        card("Blue-Eyes Chaos MAX Dragon", 55410871),
                        t("—cannot be brought back by "),
                        card("Monster Reborn", 83764718),
                        t(" even after a proper Ritual Summon, while a successfully Ritual Summoned Sauravis can be revived. This is the same "),
                        lesson_link(
                            "Proper Summon Rule (4.1)",
                            BootcampChapterKey::Summoning,
                            "extra-deck-rules",
                        ),
                        t(" that governs Extra Deck monsters."),
                    ],
                },
                StructuredListItem {
                    badge: Some("SEARCH"),
                    lead: "Assemble both halves of the combo:",
                    body: &[
                        t("Ritual decks stay consistent by searching the monster and the Spell. "),
                        card("Manju of the Ten Thousand Hands", 95492061),
                        t(" adds a Ritual Monster or Ritual Spell on Normal or Flip Summon, and "),
                        card("Pre-Preparation of Rites", 13048472),
                        t(" grabs a Ritual Spell plus the Ritual Monster named on it. Because a Ritual Summon is a Special Summon, it never uses your Normal Summon."),
                    ],
                },
            ]),
            WalkthroughBlock::Paragraph(&[
                t("Ritual Monsters are Main Deck monsters—never put them in the Extra Deck. Keep the monster and its Ritual Spell together in the Main Deck, then follow the "),
                lesson_link(
                    "Main Deck Summons (3.5)",
                    BootcampChapterKey::Board,
                    "main-deck-summoning",
                ),
                t(" rules for every other summon on the turn."),
            ]),
        ],
        common_mistake: &[
            t("Sending the Tribute monsters to the GY when you activate the Ritual Spell. Tributes are chosen and sent only as the Spell resolves, so a response that removes a monster can change whether the Ritual Summon is even possible."),
        ],
        golden_takeaway: &[
            t("A Ritual Summon is a Chain-resolving Special Summon: pair the Ritual Monster with a Ritual Spell, Tribute the Levels the Spell asks for at resolution, and Ritual Summon it properly before any GY revival. It never consumes your Normal Summon."),
        ],
    },
    BootcampLessonMeta {
        slug: "live-board-lab",
        code: "3.7",
        title: "Live Duel Board Playthrough Lab",
        short_title: "Live Board Lab",
        why_it_matters: &[
            t("Inspect how "),
            strong("board movement arcs"),
            t(", "),
            strong("Amber Cost vs. Sky Blue / Indigo Effect"),
            t(" highlights, "),
            tag("OPP ..."),
            t(" rim labels, and turn-phase badges animate on the YGO Card Compiler "),
            kw("Duel Board"),
            t(" across "),
            strong("6 cards"),
            t("—focusing strictly on zone movement (Extra Deck summoning rules come next in Module 04)."),
        ],
        walkthrough: &[
            WalkthroughBlock::StepList(&[
                StructuredListItem {
                    badge: Some("1–3"),
                    lead: "Deck Send, Discard Cost & Chain Negate:",
                    body: &[
                        t("Follow a Deck-to-GY send on "),
                        card("Foolish Burial", 81439173),
                        t(", compare the Amber Discard Cost (;) against the Indigo return-to-Deck arc on "),
                        card("Knightmare Unicorn", 38342335),
                        t(", and inspect a Chain negation + simultaneous destruction arc on "),
                        card("Baronne de Fleur", 84815190),
                        t("."),
                    ],
                },
                StructuredListItem {
                    badge: Some("4–6"),
                    lead: "Tribute Clear, Temporary Return & Column Negate:",
                    body: &[
                        t("Track a non-targeting Tribute clear + Token summon on "),
                        card("Nibiru, the Primal Being", 27204311),
                        t(", an "),
                        tag("↩ End Phase"),
                        t(" temporary-return arc on "),
                        card("S:P Little Knight", 29301450),
                        t(" (full temporary banish rulings are covered in "),
                        lesson_link(
                            "Zone & Flip Rules (5.8)",
                            BootcampChapterKey::Rulings,
                            "leaves-field-trigger-location",
                        ),
                        t("), and a vertical column Spell/Trap negate beam on "),
                        card("Infinite Impermanence", 10045474),
                        t("."),
                    ],
                },
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("Reading the Board Rim & Duration Badges: "),
                t("Opponent zones along the top rim are labeled "),
                tag("OPP MONSTER ZONES"),
                t(", "),
                tag("OPP SPELL / TRAP"),
                t(", "),
                tag("OPP FIELD"),
                t(", "),
                tag("OPP EXTRA"),
                t(", "),
                tag("OPP GY"),
                t(", "),
                tag("OPP BANISH"),
                t(", and "),
                tag("OPP DECK"),
                t(". Duration pills compress turn-phase clauses (see "),
                lesson_link(
                    "Turn Phases (3.2)",
                    BootcampChapterKey::Board,
                    "turn-phases",
                ),
                t(") into compact tags in the legend below."),
            ]),
        ],
        common_mistake: &[
            t("Watching only the final animation without checking whether an arc is "),
            strong("Amber"),
            t(" (Cost/Target paid at activation) vs. "),
            strong("Sky Blue / Indigo"),
            t(" (Effect at resolution—review "),
            lesson_link(
                "Cost vs. Effect (1.5)",
                BootcampChapterKey::Anatomy,
                "cost-vs-effect",
            ),
            t(")."),
        ],
        golden_takeaway: &[
            t("Every card movement on the Duel Board matches "),
            strong("the exact steps written on the card"),
            t("—step through one arc at a time."),
        ],
    },
];

pub const MODULE4_LESSONS: [BootcampLessonMeta; 6] = [
    BootcampLessonMeta {
        slug: "extra-deck-rules",
        code: "4.1",
        title: "Extra Deck Rules & Proper Summoning",
        short_title: "Extra Deck Rules",
        why_it_matters: &[
            t("Your "),
            strong("15-card Extra Deck"),
            t(" is a face-down toolbox you can access anytime you assemble the right materials—no luck of the draw needed. Learning the "),
            kw("Proper Summon Rule"),
            t(" and "),
            strong("Master Rule 5"),
            t(" (the current official rules) zone placement prevents the #1 Extra Deck ruling mistake."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("ZONES"),
                    lead: "Master Rule 5 Zone Placement:",
                    body: &[
                        kw("Fusion"),
                        t(", "),
                        kw("Synchro"),
                        t(", and "),
                        kw("Xyz"),
                        t(" monsters summoned from the Extra Deck can enter "),
                        strong("any open Main Monster Zone or Extra Monster Zone"),
                        t(". Only "),
                        lesson_link(
                            "Link Summoning (4.5)",
                            BootcampChapterKey::Summoning,
                            "link-emz-colinking",
                        ),
                        t(" and "),
                        lesson_link(
                            "Face-Up Extra Deck Pendulums (4.6)",
                            BootcampChapterKey::Summoning,
                            "pendulum-scales-extra-deck",
                        ),
                        t(" require an "),
                        tag("Extra Monster Zone"),
                        t(" or a Linked Zone."),
                    ],
                },
                StructuredListItem {
                    badge: Some("PROPER"),
                    lead: "Proper Summon / Revival Rule:",
                    body: &[
                        t("Every Extra Deck monster, Ritual Monster, and Main Deck Special Summon Monster (printing "),
                        quote(&[qt_plain("Cannot be Normal Summoned/Set. Must (first) be Special Summoned...")]),
                        t(") "),
                        strong("must be properly summoned first"),
                        t(" before it can ever be revived from the GY or Banishment. Sending it straight from the Extra Deck, if a Synchro, Xyz, or Link Monster has its summon negated ("),
                        lesson_link(
                            "Summon Negation Windows (5.7)",
                            BootcampChapterKey::Rulings,
                            "summon-negation-windows",
                        ),
                        t("), or summoning it via an effect that does not state "),
                        quote(&[qt_plain("This is treated as a Fusion/Synchro/Xyz/Link Summon")]),
                        t(" leaves it unrevivable—even by effects printing "),
                        quote(&[qt_plain("ignoring its summoning conditions")]),
                        t("."),
                    ],
                },
                StructuredListItem {
                    badge: Some("STRICT"),
                    lead: "Revivable vs. Strict Summoning Restrictions:",
                    body: &[
                        t("Monsters stating "),
                        quote(&[qt_plain("Must first be...")]),
                        t(" become revivable once properly summoned. Stricter monsters stating "),
                        quote(&[qt_plain("Must be Special Summoned...")]),
                        t(" (like "),
                        card("Elder Entity N'tss", 80532587),
                        t(") cannot be revived with "),
                        card("Monster Reborn", 83764718),
                        t(" even after a proper summon."),
                    ],
                },
                StructuredListItem {
                    badge: Some("RETURN"),
                    lead: "Returning to Hand or Deck:",
                    body: &[
                        t("If an Extra Deck monster is returned to the hand or Deck (see "),
                        lesson_link(
                            "Removal Ladder (5.1)",
                            BootcampChapterKey::Rulings,
                            "removal-hierarchy",
                        ),
                        t("), it returns face-down to the Extra Deck instead—wiping out every material spent to summon it."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Sending "),
            card("Garura, Wings of Resonant Life", 11765832),
            t(" directly from the Extra Deck with "),
            card("Nadir Servant", 1984618),
            t(" and trying to revive it with "),
            card("Monster Reborn", 83764718),
            t("—because it was never properly Fusion Summoned first, revival is illegal."),
        ],
        golden_takeaway: &[
            t("Fusion/Synchro/Xyz go to any Main Monster Zone or Extra Monster Zone; every Extra Deck monster must be "),
            strong("properly summoned first"),
            t(" before it can ever be revived from GY or Banishment."),
        ],
    },
    BootcampLessonMeta {
        slug: "fusion-summoning",
        code: "4.2",
        title: "Fusion Summoning",
        short_title: "Fusion",
        why_it_matters: &[
            t("Unlike Synchro, Xyz, and Link, "),
            kw("Fusion Summoning"),
            t(" always happens during a card effect's "),
            strong("resolution"),
            t("—unlocking unique advantages like sending materials "),
            quote(&[qt_cond("by a card effect")]),
            t(" and fusing "),
            strong("face-down monsters"),
            t("."),
        ],
        walkthrough: &[
            WalkthroughBlock::Paragraph(&[
                t("How a basic Fusion Summon works: activate a Fusion Spell such as "),
                card("Polymerization", 24094653),
                t(", send the monsters listed on line 1 of your Fusion Monster from your hand or field to the Graveyard at resolution, and Special Summon the Fusion Monster from your Extra Deck into any open Main Monster Zone or Extra Monster Zone."),
            ]),
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("EFFECT"),
                    lead: "Materials Move at Resolution:",
                    body: &[
                        t("Standard Fusion Spells send materials "),
                        strong("at resolution"),
                        t(" (not as activation cost—see "),
                        lesson_link(
                            "Cost vs. Effect (1.5)",
                            BootcampChapterKey::Anatomy,
                            "cost-vs-effect",
                        ),
                        t("). That means materials count as sent "),
                        quote(&[qt_cond("by a card effect")]),
                        t("—triggering Graveyard-effect decks like Shaddolls and Tearlaments."),
                    ],
                },
                StructuredListItem {
                    badge: Some("FACE-DOWN"),
                    lead: "Face-Down Monsters Can Be Fused:",
                    body: &[
                        t("Unique among all Extra Deck summons: you "),
                        strong("can"),
                        t(" use your own "),
                        kw("face-down"),
                        t(" monsters as Fusion Material (so flipping a monster face-down with "),
                        card("Book of Moon", 14087893),
                        t(" does not stop your own Fusion Summon)."),
                    ],
                },
                StructuredListItem {
                    badge: Some("MODERN"),
                    lead: "4 Modern Fusion Styles:",
                    body: &[
                        t("Modern Fusion effects expand well beyond hand and field: "),
                        strong("Deck Fusion"),
                        t(" sends materials straight from your Deck; "),
                        strong("GY-Return Fusion"),
                        t(" shuffles or places GY materials back to the bottom of the Deck; "),
                        strong("Opponent-Board Fusion"),
                        t(" uses opposing monsters (see "),
                        lesson_link(
                            "Spell Speeds (2.2)",
                            BootcampChapterKey::Chains,
                            "spell-speeds-damage-step",
                        ),
                        t("); and "),
                        kw("Contact Fusion"),
                        t(" is a built-in Special Summon procedure (not a Fusion Summon) that sends listed materials directly from the field with no Fusion Spell and no Chain ("),
                        lesson_link(
                            "The : / ; Chain Test (1.7)",
                            BootcampChapterKey::Anatomy,
                            "chain-litmus-test",
                        ),
                        t(")."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Flipping an opponent's monster face-down with "),
            card("Book of Moon", 14087893),
            t(" expecting to stop "),
            card("Polymerization", 24094653),
            t("—your opponent can still fuse their own face-down monsters."),
        ],
        golden_takeaway: &[
            t("Fusion Summons resolve "),
            strong("by card effect"),
            t(" (firing "),
            quote(&[qt_cond("by a card effect")]),
            t(" triggers) and are the "),
            strong("only"),
            t(" Extra Deck summon that accepts your own face-down monsters."),
        ],
    },
    BootcampLessonMeta {
        slug: "synchro-summoning",
        code: "4.3",
        title: "Synchro Summoning",
        short_title: "Synchro",
        why_it_matters: &[
            kw("Synchro Summoning"),
            t(" adds up monster Levels on your field into high-Level boss monsters like "),
            card("Baronne de Fleur", 84815190),
            t(" and "),
            card("Swordsoul Grandmaster - Chixiao", 69248256),
            t("—and even lets you summon during your opponent's turn with Quick Synchro effects."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("LEVELS"),
                    lead: "1 Face-Up Tuner + Non-Tuner(s) = Exact Level:",
                    body: &[
                        t("During your open Main Phase, send a face-up "),
                        kw("Tuner"),
                        t(" (any monster with "),
                        tag("Tuner"),
                        t(" printed on its Type line, e.g., "),
                        quote(&[qt_plain("[Spellcaster / Tuner / Effect]")]),
                        t(") plus face-up Non-Tuner(s) from your field to the GY whose Levels add up to the "),
                        strong("exact Level"),
                        t(" of the Synchro Monster (e.g., Lv 2 Tuner + Lv 8 Non-Tuner = Lv 10 "),
                        card("Baronne de Fleur", 84815190),
                        t("). Standard Synchro Summons are "),
                        kw("inherent"),
                        t(" (no Chain—see "),
                        lesson_link(
                            "The : / ; Chain Test (1.7)",
                            BootcampChapterKey::Anatomy,
                            "chain-litmus-test",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("LEGAL"),
                    lead: "What Can & Cannot Be Used:",
                    body: &[
                        t("Face-down monsters, "),
                        lesson_link(
                            "Xyz Monsters (4.4)",
                            BootcampChapterKey::Summoning,
                            "xyz-overlay-materials",
                        ),
                        t(" ("),
                        tag("Ranks"),
                        t("), and "),
                        lesson_link(
                            "Link Monsters (4.5)",
                            BootcampChapterKey::Summoning,
                            "link-emz-colinking",
                        ),
                        t(" ("),
                        tag("Link Ratings"),
                        t(") have no Level and cannot be used. "),
                        strong("Tokens can be used"),
                        t(" (see "),
                        lesson_link(
                            "Main Deck Summoning (3.5)",
                            BootcampChapterKey::Board,
                            "main-deck-summoning",
                        ),
                        t(")—which is how "),
                        card("Swordsoul of Mo Ye", 20001443),
                        t(" spawns a Lv 4 Tuner Token to make "),
                        card("Swordsoul Grandmaster - Chixiao", 69248256),
                        t(". Some modern Synchros like "),
                        card("Chaos Angel", 22850702),
                        t(" even bend the Tuner requirement via special material text."),
                    ],
                },
                StructuredListItem {
                    badge: Some("CLIMB"),
                    lead: "Synchro Climbing (Tuning Synchros Again):",
                    body: &[
                        t("Face-up Synchro Monsters have Levels and can be tuned again to step up into higher-Level bosses—including "),
                        strong("Synchro Tuners"),
                        t(" like "),
                        card("Formula Synchron", 50091196),
                        t(" (Lv 2) + "),
                        card("Swordsoul Grandmaster - Chixiao", 69248256),
                        t(" (Lv 8) → "),
                        card("Baronne de Fleur", 84815190),
                        t(" (Lv 10)."),
                    ],
                },
                StructuredListItem {
                    badge: Some("QUICK"),
                    lead: "Quick Synchro & Timing Watch-Out:",
                    body: &[
                        t("Synchro Tuners like "),
                        card("Formula Synchron", 50091196),
                        t(" can also Synchro Summon during the opponent's Main Phase via an activated Quick Effect. Watch out: Synchro Summoning at "),
                        tag("Chain Link 2+"),
                        t(" causes optional "),
                        quote(&[qt_cond("When")]),
                        t(" bosses to miss timing—see "),
                        lesson_link(
                            "Missing the Timing (2.7)",
                            BootcampChapterKey::Chains,
                            "conjunctions-missing-timing",
                        ),
                        t("."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Trying to use an Xyz Monster's Rank or a face-down monster for Synchro Levels, or Quick-Synchroing "),
            card("Black Rose Dragon", 73580471),
            t(" at "),
            tag("Chain Link 2"),
            t(" expecting its optional "),
            quote(&[qt_cond("When")]),
            t(" wipe to trigger."),
        ],
        golden_takeaway: &[
            t("Synchro adds "),
            strong("face-up Tuner + Non-Tuner Levels"),
            t(" (Tokens allowed, face-down/Xyz/Link banned) as an inherent summon."),
        ],
    },
    BootcampLessonMeta {
        slug: "xyz-overlay-materials",
        code: "4.4",
        title: "Xyz Summoning & Overlay Materials",
        short_title: "Xyz & Materials",
        why_it_matters: &[
            kw("Xyz Monsters"),
            t(" replace Levels with "),
            tag("Ranks"),
            t(" and stack their materials underneath as fuel. Mastering the "),
            strong("#1 Xyz Ruling"),
            t("—that attached materials are "),
            strong("not considered on the field"),
            t("—solves dozens of confusing tournament interactions."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("RANK"),
                    lead: "Same-Level Overlay → Rank (Not a Level):",
                    body: &[
                        t("Stack 2+ face-up monsters of the "),
                        strong("exact same Level"),
                        t(" (Tokens from "),
                        lesson_link(
                            "Main Deck Summoning (3.5)",
                            BootcampChapterKey::Board,
                            "main-deck-summoning",
                        ),
                        t(" cannot be Xyz Materials) into a matching "),
                        tag("Rank"),
                        t(" monster (e.g., two Lv 4s → Rank 4 "),
                        card("Number 41: Bagooska the Terribly Tired Tapir", 90590303),
                        t("). Because Xyz Monsters have "),
                        strong("no Level"),
                        t(", Level-based effects never apply to them. Standard Xyz Summons are "),
                        kw("inherent"),
                        t(" (they do not start a Chain—see "),
                        lesson_link(
                            "The : / ; Chain Test (1.7)",
                            BootcampChapterKey::Anatomy,
                            "chain-litmus-test",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("#1 RULE"),
                    lead: "Attached Materials Are Not on the Field:",
                    body: &[
                        t("Detaching a material never triggers "),
                        quote(&[qt_cond("If this card leaves the field")]),
                        t(" (see "),
                        lesson_link(
                            "Zone & Flip Rules (5.8)",
                            BootcampChapterKey::Rulings,
                            "leaves-field-trigger-location",
                        ),
                        t(") or "),
                        quote(&[qt_cond("sent from the field to the GY")]),
                        t("—because attached materials are not treated as being on the field. Plain "),
                        quote(&[qt_cond("If this card is sent to the GY")]),
                        t(" "),
                        strong("does"),
                        t(" trigger—and check which side of "),
                        tag(";"),
                        t(" the detach sits on ("),
                        lesson_link(
                            "Cost vs. Effect (1.5)",
                            BootcampChapterKey::Anatomy,
                            "cost-vs-effect",
                        ),
                        t(")—for example, "),
                        card("Time Thief Redoer", 55285840),
                        t(" detaches at resolution by effect, firing "),
                        quote(&[qt_cond("sent to the GY by a card effect")]),
                        t(" triggers."),
                    ],
                },
                StructuredListItem {
                    badge: Some("REMOVED"),
                    lead: "Leaving the Field, Flipping Face-Down & 0 Materials:",
                    body: &[
                        t("When an Xyz Monster leaves the field, its attached materials go to the GY by "),
                        strong("game mechanic"),
                        t(" (not destroyed, not by card effect), whereas flipping it face-down keeps its Xyz Materials attached underneath (see "),
                        lesson_link(
                            "Zone & Flip Rules (5.8)",
                            BootcampChapterKey::Rulings,
                            "leaves-field-trigger-location",
                        ),
                        t("). An Xyz Monster with 0 materials remains on the field normally, and reviving a properly summoned Xyz Monster from GY or Banishment brings it back with 0 materials unless an effect attaches new ones."),
                    ],
                },
                StructuredListItem {
                    badge: Some("1-CARD"),
                    lead: "Alternate 1-Material Overlays:",
                    body: &[
                        t("Some Xyz bosses include a printed alternate summon condition letting you stack them onto a single qualifying monster—keeping any existing materials underneath as extra fuel."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Expecting a monster detached from an Xyz stack to trigger "),
            quote(&[qt_cond("when this card leaves the field")]),
            t(", or trying to use an Xyz Monster's "),
            tag("Rank"),
            t(" as a Level for another summon."),
        ],
        golden_takeaway: &[
            t("Xyz Monsters have "),
            tag("Ranks"),
            t(" (not Levels), and attached Overlay Materials are "),
            strong("not considered on the field"),
            t("."),
        ],
    },
    BootcampLessonMeta {
        slug: "link-emz-colinking",
        code: "4.5",
        title: "Link Summoning, Extra Monster Zones & Co-Linking",
        short_title: "Link Summoning",
        why_it_matters: &[
            kw("Link Monsters"),
            t(" connect almost every modern deck's Extra Deck combos. Understanding "),
            strong("Link Climbing"),
            t(", why Links have "),
            strong("no DEF stat"),
            t(", and how "),
            kw("Extra Monster Zone"),
            t(" arrows unlock zones makes modern combos immediately readable."),
        ],
        walkthrough: &[
            WalkthroughBlock::Paragraph(&[
                t("How a basic Link Summon works: during your open Main Phase, send face-up monsters from your field to the Graveyard that match the printed recipe (for example, "),
                quote(&[qt_plain("2 Effect Monsters")]),
                t(") and sum to the Link Monster's exact "),
                strong("Link Rating"),
                t("—then place it from your Extra Deck into a legal Link zone. Standard Link Summons are "),
                kw("inherent"),
                t(" (they do not start a Chain—see "),
                lesson_link(
                    "The : / ; Chain Test (1.7)",
                    BootcampChapterKey::Anatomy,
                    "chain-litmus-test",
                ),
                t(")."),
            ]),
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("EXTRA ZONE"),
                    lead: "Extra Monster Zones, Arrow Zones, Co-Linking & Extra Link:",
                    body: &[
                        t("Link Monsters summoned from the Extra Deck must enter an "),
                        kw("Extra Monster Zone"),
                        t(" or any of your Main Monster Zones a Link Arrow points to—including an opponent's upward Link Arrow pointing into your Main Monster Zone. Once properly summoned, a Link Monster revived from the GY can enter any Main Monster Zone (see "),
                        lesson_link(
                            "Extra Deck Rules (4.1)",
                            BootcampChapterKey::Summoning,
                            "extra-deck-rules",
                        ),
                        t("). Each player normally uses at most "),
                        strong("1 of the 2 shared Extra Monster Zones"),
                        t(" at a time; the sole exception is an "),
                        strong("Extra Link (\"U-Link\")"),
                        t(", where one player occupies both Extra Monster Zones through a continuous chain of mutually "),
                        kw("Co-Linked"),
                        t(" Link Monsters pointing directly at each other (Co-Linking also unlocks bonuses like "),
                        card("Knightmare Unicorn", 38342335),
                        t("'s extra draw)."),
                    ],
                },
                StructuredListItem {
                    badge: Some("CLIMB"),
                    lead: "How Link Climbing Works:",
                    body: &[
                        t("Every monster counts as "),
                        tag("1"),
                        t(" material, or a Link Monster counts as either "),
                        tag("1"),
                        t(" or "),
                        tag("its Link Rating"),
                        t("—as long as you also meet the printed recipe (e.g., "),
                        quote(&[qt_plain("2+ Effect Monsters")]),
                        t("). That lets you "),
                        kw("Link Climb"),
                        t(" a Link-2 + Link-2 straight into Link-4 "),
                        card("Accesscode Talker", 86066372),
                        t(". Remember that Tokens count as Normal Monsters (see "),
                        lesson_link(
                            "Main Deck Summoning (3.5)",
                            BootcampChapterKey::Board,
                            "main-deck-summoning",
                        ),
                        t("), so they cannot match "),
                        quote(&[qt_plain("Effect Monsters")]),
                        t(" Link recipes like "),
                        card("S:P Little Knight", 29301450),
                        t(" or "),
                        card("Accesscode Talker", 86066372),
                        t("—only generic "),
                        quote(&[qt_plain("monsters")]),
                        t(" or "),
                        quote(&[qt_plain("Normal Monster")]),
                        t(" recipes. Like Synchro and Xyz, all Link Materials must be "),
                        strong("face-up"),
                        t(" monsters on the field—flipping a monster face-down stops it from being used as Link Material."),
                    ],
                },
                StructuredListItem {
                    badge: Some("NO DEF"),
                    lead: "Always Attack Position:",
                    body: &[
                        t("Link Monsters have "),
                        strong("no Level and no DEF"),
                        t("—they can never be placed in Defense Position or flipped face-down, making them immune to "),
                        card("Book of Moon", 14087893),
                        t(" and "),
                        card("Number 41: Bagooska the Terribly Tired Tapir", 90590303),
                        t(" ("),
                        lesson_link(
                            "Xyz & Materials (4.4)",
                            BootcampChapterKey::Summoning,
                            "xyz-overlay-materials",
                        ),
                        t(")."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Trying to target a Link Monster with "),
            card("Book of Moon", 14087893),
            t(", or forgetting that a Link-3 alone cannot summon a Link-3 whose recipe requires "),
            quote(&[qt_plain("2+ monsters")]),
            t("."),
        ],
        golden_takeaway: &[
            t("Links have "),
            strong("no DEF"),
            t(", enter an "),
            tag("Extra Monster Zone / Linked Zone"),
            t(" from the Extra Deck, and let a Link Monster count as "),
            tag("1 or its Link Rating"),
            t(" for Link Climbing."),
        ],
    },
    BootcampLessonMeta {
        slug: "pendulum-scales-extra-deck",
        code: "4.6",
        title: "Pendulum Summoning & Face-Up Extra Deck",
        short_title: "Pendulum Scales",
        why_it_matters: &[
            kw("Pendulum Monsters"),
            t(" are dual-box Monster/Spell hybrids. Separating their top Pendulum Spell box (labeled "),
            tag("P①"),
            t(" in YGO Card Compiler) from their bottom Monster box—and learning the "),
            strong("Face-Up Extra Deck Redirect"),
            t("—explains how Pendulum decks work."),
        ],
        walkthrough: &[
            WalkthroughBlock::Paragraph(&[
                t("Main Deck "),
                kw("Pendulum Monsters"),
                t(" start in your "),
                strong("Main Deck"),
                t(" just like regular monsters—they only enter the "),
                strong("Face-Up Extra Deck"),
                t(" when sent from the field to the Graveyard."),
            ]),
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("SCALE"),
                    lead: "Pendulum Zone = Spell Card (Top Box P①):",
                    body: &[
                        t("Activating a Pendulum Card like "),
                        card("Endymion, the Mighty Master of Magic", 3611830),
                        t(" from your hand into your leftmost or rightmost Spell & Trap Zone counts as "),
                        strong("activating a Spell Card"),
                        t("—it starts a "),
                        lesson_link(
                            "Chain (2.1)",
                            BootcampChapterKey::Chains,
                            "chains-lifo",
                        ),
                        t(" and uses only the top "),
                        tag("P①"),
                        t(" Pendulum Spell box (by contrast, card effects that "),
                        quote(&[qt_eff("place")]),
                        t(" a Pendulum Card into a Pendulum Zone—like "),
                        card("Astrograph Sorcerer", 76794549),
                        t("—do not count as Spell activations). Pendulum Cards must be activated face-up in your Pendulum Zones—they cannot be Set face-down there and cannot be manually replaced like Field Spells ("),
                        lesson_link(
                            "Playmat Zones (3.3)",
                            BootcampChapterKey::Board,
                            "playmat-zones-columns",
                        ),
                        t("). Summoned to a Main Monster Zone, a Pendulum Card uses only the bottom Monster box."),
                    ],
                },
                StructuredListItem {
                    badge: Some("SUMMON"),
                    lead: "1/Turn Pendulum Summon (Strictly Between Scales):",
                    body: &[
                        t("Once per turn, inherently Special Summon any number of monsters whose Levels fall "),
                        strong("strictly between"),
                        t(" your Left and Right Scale numbers (e.g., Scales 1 and 8 summon Levels 2–7). Monsters from Hand go to any Main Monster Zone; Pendulums from the "),
                        kw("Face-Up Extra Deck"),
                        t(" must enter an "),
                        tag("Extra Monster Zone"),
                        t(" or a Linked Zone (see "),
                        lesson_link(
                            "Link Summoning (4.5)",
                            BootcampChapterKey::Summoning,
                            "link-emz-colinking",
                        ),
                        t("—why "),
                        card("Heavymetalfoes Electrumite", 24094258),
                        t(" and "),
                        card("Beyond the Pendulum", 22125101),
                        t(" have downward Link Arrows). All Pendulum-Summoned monsters hit the field "),
                        strong("simultaneously"),
                        t(", so a single summon negate like "),
                        card("Solemn Judgment", 41420027),
                        t(" or "),
                        card("Solemn Strike", 40605147),
                        t(" stops the whole batch and sends all of them to the GY ("),
                        lesson_link(
                            "Summon Negation Windows (5.7)",
                            BootcampChapterKey::Rulings,
                            "summon-negation-windows",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("EXTRA DECK"),
                    lead: "Face-Up Extra Deck Redirect & Cost Edge Cases:",
                    body: &[
                        t("Any Pendulum Card that would move "),
                        strong("from the field to the GY"),
                        t(" redirects "),
                        kw("Face-Up to the Extra Deck"),
                        t(" instead—while cards sent from hand, Deck, detached "),
                        lesson_link(
                            "Xyz Materials (4.4)",
                            BootcampChapterKey::Summoning,
                            "xyz-overlay-materials",
                        ),
                        t(", or negated summons and negated Pendulum Scale Spell Card activations from hand ("),
                        lesson_link(
                            "Activation vs. Effect (5.6)",
                            BootcampChapterKey::Rulings,
                            "activation-vs-effect",
                        ),
                        t(") still go to the GY. Because of this redirect, Pendulum Cards on the field cannot pay activation costs requiring "),
                        quote(&[qt_cost("send ... to the GY"), qt_punct(";")]),
                        t(" (such as "),
                        card("Forbidden Droplet", 24299458),
                        t("), whereas discarding from hand or Tributing remains legal ("),
                        lesson_link(
                            "Floodgates & Conditions (5.3)",
                            BootcampChapterKey::Rulings,
                            "floodgates-disruption",
                        ),
                        t("). Banish-replacement effects like "),
                        card("Dimension Shifter", 91800273),
                        t(" take priority over the Extra Deck redirect and banish the Pendulum Card instead."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Trying to Pendulum Summon a Level 1 or Level 8 with Scales 1 & 8 (Levels must be "),
            strong("strictly between"),
            t(" scales: 2–7), or putting a discarded Pendulum from your hand into the Face-Up Extra Deck instead of the GY."),
        ],
        golden_takeaway: &[
            t("Scales act as Spells ("),
            tag("P①"),
            t("), summon Levels "),
            strong("strictly between"),
            t(" them, and field-to-GY Pendulums redirect "),
            strong("Face-Up to the Extra Deck"),
            t("."),
        ],
    },
];

pub const MODULE5_LESSONS: [BootcampLessonMeta; 8] = [
    BootcampLessonMeta {
        slug: "removal-hierarchy",
        code: "5.1",
        title: "The Removal Ladder: 6 Levels of Removal Strength",
        short_title: "Removal Ladder",
        why_it_matters: &[
            t("Two cards that both remove an opponent's monster can produce completely different outcomes. Climbing the "),
            strong("6-rung Removal Ladder"),
            t(" lets you choose the exact answer that bypasses a boss monster's protection and Graveyard trigger effects."),
        ],
        walkthrough: &[
            WalkthroughBlock::Paragraph(&[
                t("Each rung climbs higher in strength—and remember that "),
                lesson_link(
                    "Non-Targeting (1.6)",
                    BootcampChapterKey::Anatomy,
                    "targeting-vs-nontargeting",
                ),
                t(" lets you bypass Target Immunity at "),
                strong("any"),
                t(" rung on the ladder:"),
            ]),
            WalkthroughBlock::LadderList(&[
                StructuredListItem {
                    badge: Some("RUNG 1"),
                    lead: "Destroy (\"Pop\" / \"Wipe\"):",
                    body: &[
                        strong("Weakest rung: "),
                        t("triggers "),
                        quote(&[qt_cond("if destroyed")]),
                        t(", "),
                        quote(&[qt_cond("if this card is sent to the GY")]),
                        t(", and "),
                        quote(&[qt_cond("if this card leaves the field")]),
                        t(" "),
                        kw("GY trigger effects"),
                        t(" (such as searchers, recovery, disruption, or replacement floaters), and is stopped by destruction protection (see "),
                        lesson_link(
                            "Boss Protections (5.2)",
                            BootcampChapterKey::Rulings,
                            "boss-protections",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("RUNG 2"),
                    lead: "Send to GY (Non-Destruction):",
                    body: &[
                        strong("Skips destruction: "),
                        t("moves the monster straight to the GY without destroying it, dodging "),
                        quote(&[qt_cond("if destroyed")]),
                        t(" effects—though it still triggers "),
                        quote(&[qt_cond("sent to the GY")]),
                        t(" and "),
                        quote(&[qt_cond("leaves the field")]),
                        t(" effects."),
                    ],
                },
                StructuredListItem {
                    badge: Some("RUNG 3"),
                    lead: "Bounce (to Hand) / Spin (to Deck):",
                    body: &[
                        strong("Skips GY triggers completely: "),
                        t("Extra Deck monsters return face-down to the Extra Deck, shutting off "),
                        lesson_link(
                            "leaves-the-field triggers (5.8)",
                            BootcampChapterKey::Rulings,
                            "leaves-field-trigger-location",
                        ),
                        t(". Specialty removal—such as placing a monster into the Spell & Trap Zone as a Continuous Spell, or "),
                        kw("Equip Removal"),
                        t(" absorbing it as an Equip Spell—similarly avoids destruction and GY triggers."),
                    ],
                },
                StructuredListItem {
                    badge: Some("RUNG 4"),
                    lead: "Banish (Face-Up):",
                    body: &[
                        strong("Removes from the GY loop: "),
                        t("cuts off Graveyard revival and GY triggers for most decks, though banish-focused engines can still recover face-up banished cards."),
                    ],
                },
                StructuredListItem {
                    badge: Some("RUNG 5"),
                    lead: "Banish Face-Down:",
                    body: &[
                        strong("Near-permanent removal: "),
                        t("face-down banished cards have no public name, type, or stats and almost never trigger or return ("),
                        lesson_link(
                            "Zone & Flip Rules (5.8)",
                            BootcampChapterKey::Rulings,
                            "leaves-field-trigger-location",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("RUNG 6"),
                    lead: "Tribute Removal (Kaiju):",
                    body: &[
                        strong("Removes even Unaffected bosses with no Chain"),
                        t(" (see "),
                        lesson_link(
                            "The : / ; Chain Test (1.7)",
                            BootcampChapterKey::Anatomy,
                            "chain-litmus-test",
                        ),
                        t(" and "),
                        lesson_link(
                            "Boss Protections (5.2)",
                            BootcampChapterKey::Rulings,
                            "boss-protections",
                        ),
                        t(") because Tributing is a summoning cost rather than a card effect. Note the trade-off: "),
                        strong("Tribute removal still sends the monster to the GY"),
                        t(", so "),
                        quote(&[qt_cond("sent to the GY")]),
                        t(" and "),
                        quote(&[qt_cond("leaves the field")]),
                        t(" triggers still activate."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Firing a "),
            tag("RUNG 1"),
            t(" Destroy effect into a monster with Destruction Immunity or Replacement instead of climbing to "),
            tag("RUNG 2+"),
            t(" (Send, Bounce, Spin, or Banish)."),
        ],
        golden_takeaway: &[
            t("Climb the ladder to match the threat: "),
            strong("Destroy < Send < Bounce/Spin < Banish < Banish Face-Down < Tribute Removal (Kaiju)"),
            t("."),
        ],
    },
    BootcampLessonMeta {
        slug: "boss-protections",
        code: "5.2",
        title: "Boss Protections & How to Beat Them",
        short_title: "Boss Protections",
        why_it_matters: &[
            t("Modern boss monsters guard themselves with distinct types of protection. Reading which exact type a monster has tells you immediately which counterplay still works—saving you from wasting removal on an immune body."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("TARGET"),
                    lead: "Target & Destruction Immunity:",
                    body: &[
                        t("Some bosses combine both protections at once. Target Immunity is bypassed by any "),
                        lesson_link(
                            "Non-Targeting (1.6)",
                            BootcampChapterKey::Anatomy,
                            "targeting-vs-nontargeting",
                        ),
                        t(" card, while Destruction Immunity is bypassed by any "),
                        tag("RUNG 2+"),
                        t(" non-destruction removal on the "),
                        lesson_link(
                            "Removal Ladder (5.1)",
                            BootcampChapterKey::Rulings,
                            "removal-hierarchy",
                        ),
                        t("."),
                    ],
                },
                StructuredListItem {
                    badge: Some("REPLACE"),
                    lead: "Destruction Replacement:",
                    body: &[
                        t("Substitutes another action—such as detaching an "),
                        lesson_link(
                            "Xyz Material (4.4)",
                            BootcampChapterKey::Summoning,
                            "xyz-overlay-materials",
                        ),
                        t("—instead of destruction with "),
                        strong("no Chain"),
                        t(". Answer it with Send, Bounce, Spin, or Banish, or negate the monster's effects before attempting to destroy it."),
                    ],
                },
                StructuredListItem {
                    badge: Some("TOWERS"),
                    lead: "Unaffected (\"Towers\"):",
                    body: &[
                        t("Monsters unaffected by opponent's card effects ignore normal removal and negation. Clear them with an inherent Kaiju Tribute, higher ATK in battle, or player-affecting forced actions like "),
                        card("Evenly Matched", 15693423),
                        t(" or "),
                        card("Herald of the Abyss", 94016752),
                        t(" (which compel the opponent player to remove their own monster)."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Trying to target or destroy "),
            card("Blue-Eyes Chaos MAX Dragon", 55410871),
            t(" with standard removal, or firing card-effect removal at an Unaffected "),
            card("Expurrely Noir", 83827392),
            t(" instead of using a Kaiju or battle."),
        ],
        golden_takeaway: &[
            t("Match your answer to the shield: "),
            strong("Non-Target"),
            t(" beats Target Immunity; "),
            strong("Send/Spin/Banish"),
            t(" beats Destruction & Replacement; "),
            strong("Kaijus & Battle"),
            t(" beat Unaffected Towers."),
        ],
    },
    BootcampLessonMeta {
        slug: "floodgates-disruption",
        code: "5.3",
        title: "Floodgates, Lingering Locks & Conditions",
        short_title: "Floodgates & Conditions",
        why_it_matters: &[
            t("Stopping a "),
            kw("Continuous Floodgate"),
            t(" works completely differently from dealing with a "),
            kw("Rest-of-Turn Lingering Lock"),
            t(" or a built-in "),
            kw("Condition"),
            t(". Mixing these 3 ongoing rule types up causes players to waste removal on locks that have already resolved—or expect effect negation to turn off a built-in Condition."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("ON FIELD"),
                    lead: "Continuous Floodgates (Active Only While Face-Up):",
                    body: &[
                        t("Continuous floodgates apply only while face-up and unnegated on the field—removing or negating them ends the lock immediately. Under "),
                        card("Skill Drain", 82732705),
                        t(", monsters can still activate effects and pay "),
                        lesson_link(
                            "Costs (1.4)",
                            BootcampChapterKey::Anatomy,
                            "cost-target-semicolon",
                        ),
                        t(" ("),
                        tag(";"),
                        t(")—so "),
                        card("Lonefire Blossom", 48686504),
                        t(" Tributing itself for cost leaves the field before resolution and resolves unnegated (see "),
                        lesson_link(
                            "Zone & Flip Rules (5.8)",
                            BootcampChapterKey::Rulings,
                            "leaves-field-trigger-location",
                        ),
                        t("). Under summon-restriction floodgates ("),
                        card("Gozen Match", 53334471),
                        t(", "),
                        card("Rivalry of Warlords", 90846359),
                        t(", "),
                        card("There Can Be Only One", 24207889),
                        t("), you cannot even "),
                        strong("attempt to summon"),
                        t(" a restricted Attribute or Type—even by Tributing or using your current monster as material."),
                    ],
                },
                StructuredListItem {
                    badge: Some("LINGER"),
                    lead: "Rest-of-Turn Lingering Effects:",
                    body: &[
                        t("Lingering locks apply only if their effect resolves—negating them on the Chain prevents the lock, whereas removing the source afterward does not lift it. Under banish redirects like "),
                        card("Dimension Shifter", 91800273),
                        t(", costs specifically requiring "),
                        quote(&[qt_cost("send ... to the GY"), qt_punct(";")]),
                        t(" ("),
                        card("Effect Veiler", 97268402),
                        t(", "),
                        card("Droll & Lock Bird", 94145021),
                        t(") cannot be paid, while "),
                        quote(&[qt_cost("Discard"), qt_punct(";")]),
                        t(" costs ("),
                        card("Ash Blossom & Joyous Spring", 14558127),
                        t(") remain legal ("),
                        lesson_link(
                            "Cost vs. Effect (1.5)",
                            BootcampChapterKey::Anatomy,
                            "cost-vs-effect",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("RULE"),
                    lead: "Card Conditions (Built-In Rules, Not Effects):",
                    body: &[
                        t("Printed "),
                        kw("Conditions"),
                        t("—such as "),
                        quote(&[qt_plain("You can only control 1...")]),
                        t(", "),
                        quote(&[qt_plain("Must be Ritual Summoned.")]),
                        t(", or "),
                        quote(&[qt_plain("the turn you activate this card")]),
                        t("—are built-in restrictions rather than effects, so effect negation cannot turn them off. Even if a Spell's effect is negated on the Chain, its "),
                        quote(&[qt_plain("the turn you activate this card")]),
                        t(" Condition still locks you—only negating the activation itself ("),
                        lesson_link(
                            "Activation vs. Effect (5.6)",
                            BootcampChapterKey::Rulings,
                            "activation-vs-effect",
                        ),
                        t(") prevents it."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Assuming "),
            card("Ash Blossom & Joyous Spring", 14558127),
            t(" negating "),
            card("Branded Fusion", 44362883),
            t(" or "),
            card("Pot of Duality", 98645731),
            t(" lifts its "),
            quote(&[qt_plain("the turn you activate this card")]),
            t(" Condition—or trying to remove a "),
            card("Dimension Shifter", 91800273),
            t(" lock after it resolves."),
        ],
        golden_takeaway: &[
            kw("Continuous Floodgates"),
            t(" end when removed; "),
            kw("Lingering Effects"),
            t(" lock only if they resolve; "),
            kw("Conditions"),
            t(" are built-in rules that effect negation cannot turn off."),
        ],
    },
    BootcampLessonMeta {
        slug: "hand-traps-counterplay",
        code: "5.4",
        title: "Hand Traps & Counterplay",
        short_title: "Hand Traps",
        why_it_matters: &[
            t("In modern Yu-Gi-Oh!, a Turn 1 combo can assemble multiple negates before the Going 2nd player ever takes a turn. "),
            kw("Hand Traps"),
            t("—disruptive cards activated straight from your hand—let you break up your opponent's Turn 1 setup, stop a key play outright, or protect your own turn without waiting to Set a Trap."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("SPOT"),
                    lead: "How to Spot a Hand Trap:",
                    body: &[
                        t("Look for a "),
                        quote(&[qt_cond("(Quick Effect)")]),
                        t(" monster that discards or sends itself from your hand as activation cost, or a Trap with a line letting you activate it from hand under a condition. Most Hand Traps act at "),
                        lesson_link(
                            "Spell Speed 2 (2.2)",
                            BootcampChapterKey::Chains,
                            "spell-speeds-damage-step",
                        ),
                        t(" on either player's turn—including your opponent's Turn 1 (while a few are Spell Speed 1 Trigger Effects like "),
                        card("Ghost Mourner & Moonlit Chill", 52038441),
                        t(" or Spell Speed 3 Counter Traps like "),
                        card("Red Reboot", 23002292),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("META"),
                    lead: "Main Deck Staples vs. Side Deck Silver Bullets:",
                    body: &[
                        t("Competitive lists divide every deck into its "),
                        kw("Engine"),
                        t(" (core combo and archetype cards) and "),
                        kw("Non-Engine"),
                        t(" (generic defensive cards like Hand Traps and Board Breakers), splitting Hand Traps into two tiers. "),
                        strong("Consistent 1-for-1 staples"),
                        t(" trade reliably against almost every strategy and stay in Main Decks across formats. "),
                        strong("High-impact silver bullets"),
                        t("—"),
                        lesson_link(
                            "lingering turn-stoppers (5.3)",
                            BootcampChapterKey::Rulings,
                            "floodgates-disruption",
                        ),
                        t(", board wipes, and "),
                        lesson_link(
                            "Graveyard disruption (5.8)",
                            BootcampChapterKey::Rulings,
                            "leaves-field-trigger-location",
                        ),
                        t("—can shut down a turn against specific engines but blank against others, so players rotate them between "),
                        lesson_link(
                            "Main and Side Decks (3.1)",
                            BootcampChapterKey::Board,
                            "duel-setup-win-conditions",
                        ),
                        t(" depending on the "),
                        kw("Metagame"),
                        t(" (the top decks played in the current format)."),
                    ],
                },
                StructuredListItem {
                    badge: Some("TIMING"),
                    lead: "Reading Chokepoints vs. Bait:",
                    body: &[
                        t("Save 1-for-1 negates for a deck's real bottleneck instead of an expendable starter ("),
                        strong("bait"),
                        t("), fire lingering turn-stoppers at the earliest legal window, and chain field/GY removal mid-Chain so Chain Link 1 resolves without effect ("),
                        lesson_link(
                            "Resolving Without Effect (2.5)",
                            BootcampChapterKey::Chains,
                            "fizzling-resolving-without-effect",
                        ),
                        t("). Remember the Draw Phase split: "),
                        card("Ash Blossom & Joyous Spring", 14558127),
                        t(" can negate effect draws even during the Draw Phase (drawing counts as adding from Deck to hand), whereas "),
                        card("Droll & Lock Bird", 94145021),
                        t(" only triggers outside the Draw Phase."),
                    ],
                },
                StructuredListItem {
                    badge: Some("COUNTER"),
                    lead: "Counterplay Against Hand Traps:",
                    body: &[
                        t("Combo decks protect their Turn 1 lines with dedicated anti-Hand Trap spells—banishing discarded monster Hand Traps or matching Deck copies, punishing Main Phase monster Hand Traps for card advantage, and shielding key searches with "),
                        lesson_link(
                            "Chain Blocking (2.4)",
                            BootcampChapterKey::Chains,
                            "chain-blocking-segoc",
                        ),
                        t("."),
                    ],
                },
                StructuredListItem {
                    badge: Some("BREAKERS"),
                    lead: "Hand Traps vs. Board Breakers (Going 2nd Styles):",
                    body: &[
                        t("Going 2nd decks balance two disruption styles: "),
                        kw("Hand Traps"),
                        t(" interrupt Turn 1 combos before the final board forms (strong against fragile single-chokepoint decks, weaker against resilient extenders), while "),
                        kw("Board Breakers"),
                        t("—such as "),
                        card("Dark Ruler No More", 54693926),
                        t(", "),
                        card("Forbidden Droplet", 24299458),
                        t(", "),
                        card("Evenly Matched", 15693423),
                        t(", and "),
                        card("Gameciel, the Sea Turtle Kaiju", 55063751),
                        t("—let the opponent finish building, then dismantle the established board on Turn 2."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Firing "),
            card("Ash Blossom & Joyous Spring", 14558127),
            t(" on the first search your opponent plays instead of waiting for their deck's main bottleneck—or trying to use "),
            card("Called by the Grave", 24224830),
            t(" on "),
            card("Infinite Impermanence", 10045474),
            t(" (which is a Trap, not a monster)."),
        ],
        golden_takeaway: &[
            t("Match the "),
            kw("Hand Trap"),
            t(" to the combo's choke point—and protect your own lines with "),
            card("Called by the Grave", 24224830),
            t(", "),
            card("Crossout Designator", 65681983),
            t(", "),
            card("Triple Tactics Talent", 25311006),
            t(", and "),
            lesson_link(
                "Chain Blocking (2.4)",
                BootcampChapterKey::Chains,
                "chain-blocking-segoc",
            ),
            t("."),
        ],
    },
    BootcampLessonMeta {
        slug: "opt-rules",
        code: "5.5",
        title: "Once-Per-Turn Limits: Soft, Hard, Chain & Duel",
        short_title: "Once-Per-Turn Limits",
        why_it_matters: &[
            t("Modern cards enforce "),
            strong("6 distinct once-per-turn limits"),
            t(". Spotting whether a limit tracks "),
            strong("one copy on the field"),
            t(" vs. "),
            strong("every copy of that card name"),
            t(" tells you when flipping face-down, temporarily banishing and returning it, or playing a second copy resets the effect."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("SOFT"),
                    lead: "Soft Once Per Turn (Per Copy on Field):",
                    body: &[
                        t("Prints "),
                        quote(&[qt_cond("Once per turn"), qt_punct(":")]),
                        t(" without the card's name. Tracks each face-up copy separately—so playing a second copy, flipping it face-down ("),
                        lesson_link(
                            "Zone & Flip Rules (5.8)",
                            BootcampChapterKey::Rulings,
                            "leaves-field-trigger-location",
                        ),
                        t("), or re-summoning it grants a fresh use."),
                    ],
                },
                StructuredListItem {
                    badge: Some("HARD"),
                    lead: "Hard Once Per Turn (All Copies of That Name):",
                    body: &[
                        t("Printing the card's exact name caps all copies across the whole turn (for how "),
                        quote(&[qt_plain("only activate")]),
                        t(" vs. "),
                        quote(&[qt_plain("only use")]),
                        t(" behave when an activation is negated, see "),
                        lesson_link(
                            "Activation vs. Effect (5.6)",
                            BootcampChapterKey::Rulings,
                            "activation-vs-effect",
                        ),
                        t("). On multi-effect monsters, watch the wording closely: "),
                        card("Kashtira Fenrir", 32909498),
                        t("'s "),
                        quote(&[qt_plain("You can only use each of the following effects ... once per turn")]),
                        t(" lets you use "),
                        strong("both"),
                        t(" effects in the same turn, whereas "),
                        card("Swordsoul Grandmaster - Chixiao", 69248256),
                        t("'s "),
                        quote(&[qt_plain("You can only use 1 \"...\" effect per turn, and only once that turn")]),
                        t(" locks out the second effect once you use the first."),
                    ],
                },
                StructuredListItem {
                    badge: Some("SPECIAL"),
                    lead: "1/Chain, Once While Face-Up & 1/Duel:",
                    body: &[
                        tag("1/Chain"),
                        t(" prevents chaining the same effect to itself in one Chain; "),
                        tag("Once while face-up"),
                        t(" does not reset each turn automatically and resets only if the card leaves the field or flips face-down (even in the same turn); "),
                        tag("1/Duel"),
                        t(" lasts the entire Duel and resets only in the next game of a Match."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Confusing "),
            kw("Soft Once Per Turn"),
            t(" (resets per copy or flip face-down) with "),
            kw("Hard Once Per Turn"),
            t(" (names the card and caps all copies across your entire turn)."),
        ],
        golden_takeaway: &[
            t("No card name = "),
            kw("Soft Once Per Turn"),
            t(" (per copy on field); exact card name = "),
            kw("Hard Once Per Turn"),
            t(" (all copies). Watch for "),
            tag("1/Chain"),
            t(", "),
            tag("Once while face-up"),
            t(", and "),
            tag("1/Duel"),
            t("."),
        ],
    },
    BootcampLessonMeta {
        slug: "activation-vs-effect",
        code: "5.6",
        title: "Activation vs. Effect (& Negate Activation vs. Negate Effect)",
        short_title: "Activation vs. Effect",
        why_it_matters: &[
            t("The difference between "),
            kw("Negate the Activation"),
            t(" and "),
            kw("Negate the Effect"),
            t("—plus "),
            strong("Spell/Trap Card"),
            t(" vs. "),
            strong("Spell/Trap Effect"),
            t(" activations—decides five critical rulings: "),
            lesson_link(
                "Once-Per-Turn Limits (5.5)",
                BootcampChapterKey::Rulings,
                "opt-rules",
            ),
            t(" retries, Damage Step legality, whether a Continuous or Field Spell even reaches the field, which negates can stop it, and whether Spell Counters get placed (see "),
            lesson_link(
                "Zone & Flip Rules (5.8)",
                BootcampChapterKey::Rulings,
                "leaves-field-trigger-location",
            ),
            t(")."),
        ],
        walkthrough: &[
            WalkthroughBlock::Paragraph(&[
                strong("Declaring an Activation vs. Resolving an Effect: "),
                t("Placing a card or effect onto a Chain Link is its "),
                strong("Activation"),
                t("; applying the text after "),
                tag(";"),
                t(" when the Chain unwinds is its "),
                strong("Effect"),
                t(". Negating an activation erases the declaration itself; negating an effect—just like "),
                lesson_link(
                    "Resolving Without Effect (2.5)",
                    BootcampChapterKey::Chains,
                    "fizzling-resolving-without-effect",
                ),
                t("—lets the activation stand while blanking resolution."),
            ]),
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("LIMITS"),
                    lead: "The Per-Turn Limit Split (Activate vs. Use):",
                    body: &[
                        t("When a card prints "),
                        quote(&[qt_plain("You can only activate 1 ... per turn")]),
                        t(", having its "),
                        strong("activation negated"),
                        t(" lets you play a 2nd copy that turn, while having only its "),
                        strong("effect negated"),
                        t(" locks you out. Against "),
                        tag("Hard 1/Turn ('Only Use')"),
                        t(", both kinds of negation lock you out for the turn."),
                    ],
                },
                StructuredListItem {
                    badge: Some("DAMAGE"),
                    lead: "Damage Step Legality:",
                    body: &[
                        t("Cards that "),
                        strong("negate activations"),
                        t(" are legal inside the Damage Step (see "),
                        lesson_link(
                            "Battle Phase & Replay (3.4)",
                            BootcampChapterKey::Board,
                            "battle-phase-combat-replay",
                        ),
                        t("); cards that only "),
                        strong("negate effects"),
                        t(" generally cannot activate there."),
                    ],
                },
                StructuredListItem {
                    badge: Some("FIELD"),
                    lead: "Field Presence & Follow-Up Checks:",
                    body: &[
                        t("If a Continuous, Field, or Equip Spell has its "),
                        strong("activation negated"),
                        t(", it "),
                        strong("never legally hits the field"),
                        t("—going straight to GY without triggering "),
                        quote(&[qt_cond("leaves the field")]),
                        t(" ("),
                        lesson_link(
                            "Zone & Flip Rules (5.8)",
                            BootcampChapterKey::Rulings,
                            "leaves-field-trigger-location",
                        ),
                        t(") or satisfying "),
                        quote(&[qt_cond("if you activated...")]),
                        t(" checks. If only its "),
                        strong("effect"),
                        t(" is negated, it remains face-up on the field (whereas Normal and Quick-Play Spells still go to GY after the Chain ends)."),
                    ],
                },
            ]),
            WalkthroughBlock::Paragraph(&[
                strong("Spell/Trap Card Activation vs. Spell/Trap Effect Activation: "),
                t("Playing a Spell/Trap from hand or flipping a Set one face-up is a "),
                strong("Spell/Trap Card Activation"),
                t("; activating an effect of an already face-up Spell/Trap (like "),
                card("Dragon Ravine", 62265044),
                t(") or a GY Spell/Trap effect is a "),
                strong("Spell/Trap Effect Activation"),
                t(". Negates printing "),
                quote(&[qt_cond("a Spell/Trap Card")]),
                t(" stop only the initial card activation, whereas "),
                quote(&[qt_cond("a card or effect")]),
                t(" stops both—and Spell Counters ("),
                lesson_link(
                    "Zone & Flip Rules (5.8)",
                    BootcampChapterKey::Rulings,
                    "leaves-field-trigger-location",
                ),
                t(") count only "),
                strong("Spell Card"),
                t(" activations."),
            ]),
        ],
        common_mistake: &[
            t("Assuming "),
            card("Solemn Judgment", 41420027),
            t(" lets you replay a "),
            tag("Hard 1/Turn ('Only Use')"),
            t(" card (only "),
            tag("Hard 1/Turn ('Only Activate')"),
            t(" retries), or thinking "),
            card("Ash Blossom & Joyous Spring", 14558127),
            t(" removes "),
            card("Fire Formation - Tenki", 57103969),
            t(" from the field."),
        ],
        golden_takeaway: &[
            kw("Negate Activation"),
            t(" erases the activation (retries Hard 'only activate', works in Damage Step, card never hits field); "),
            kw("Negate Effect"),
            t(" only blanks resolution (locks all Hard once-per-turn limits; Continuous/Field/Equip stays on field); and cards saying "),
            quote(&[qt_cond("Spell/Trap Card")]),
            t(" stop only new card activations (from hand or flipped face-up), not face-up or GY Spell/Trap effects."),
        ],
    },
    BootcampLessonMeta {
        slug: "summon-negation-windows",
        code: "5.7",
        title: "Summon Negation Windows: Inherent vs. Effect Summons",
        short_title: "Summon Negation",
        why_it_matters: &[
            t("Why can "),
            card("Solemn Judgment", 41420027),
            t(" or "),
            card("Solemn Strike", 40605147),
            t(" negate an inherent Synchro or Link Summon directly, yet "),
            strong("cannot"),
            t(" negate a monster Special Summoned by "),
            card("Monster Reborn", 83764718),
            t(" or "),
            card("Polymerization", 24094653),
            t("? Because no card can activate while a Chain is resolving."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("OPEN"),
                    lead: "Summons Outside a Resolving Chain (Window Open):",
                    body: &[
                        lesson_link(
                            "Normal, Tribute, Flip (3.5)",
                            BootcampChapterKey::Board,
                            "main-deck-summoning",
                        ),
                        t(", "),
                        lesson_link(
                            "Pendulum (4.6)",
                            BootcampChapterKey::Summoning,
                            "pendulum-scales-extra-deck",
                        ),
                        t(", "),
                        lesson_link(
                            "Synchro (4.3)",
                            BootcampChapterKey::Summoning,
                            "synchro-summoning",
                        ),
                        t(", "),
                        lesson_link(
                            "Xyz (4.4)",
                            BootcampChapterKey::Summoning,
                            "xyz-overlay-materials",
                        ),
                        t(", "),
                        lesson_link(
                            "Link (4.5)",
                            BootcampChapterKey::Summoning,
                            "link-emz-colinking",
                        ),
                        t(", "),
                        lesson_link(
                            "Contact Fusion (4.2)",
                            BootcampChapterKey::Summoning,
                            "fusion-summoning",
                        ),
                        t(", and Inherent Special Summons ("),
                        lesson_link(
                            "The : / ; Chain Test (1.7)",
                            BootcampChapterKey::Anatomy,
                            "chain-litmus-test",
                        ),
                        t(") pause briefly in a "),
                        kw("Summon Negation Window"),
                        t(" before reaching the field. "),
                        card("Solemn Judgment", 41420027),
                        t(" negates any of these summons, whereas "),
                        card("Solemn Strike", 40605147),
                        t(" negates only Special Summons outside a Chain. If negated, the monster never legally hits the field, triggers no on-summon or "),
                        quote(&[qt_cond("leaves the field")]),
                        t(" effects ("),
                        lesson_link(
                            "Zone & Flip Rules (5.8)",
                            BootcampChapterKey::Rulings,
                            "leaves-field-trigger-location",
                        ),
                        t("), and Extra Deck monsters do not count as properly summoned ("),
                        lesson_link(
                            "Extra Deck Rules (4.1)",
                            BootcampChapterKey::Summoning,
                            "extra-deck-rules",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("CLOSED"),
                    lead: "Summons Inside a Resolving Chain (No Window):",
                    body: &[
                        t("Effect summons happen mid-resolution when no card can activate ("),
                        lesson_link(
                            "Chains & Resolve Backwards (2.1)",
                            BootcampChapterKey::Chains,
                            "chains-lifo",
                        ),
                        t("), so you must negate the "),
                        strong("summoning card or effect while it is still on the Chain"),
                        t("—matching your negation card to whether the summon comes from a Spell/Trap Card, a monster effect, or a Deck-touching effect."),
                    ],
                },
                StructuredListItem {
                    badge: Some("CHAIN LINK"),
                    lead: "Quick Synchro / Link Nuance (Chain Link 1 vs. Chain Link 2+):",
                    body: &[
                        t("Effects reading "),
                        quote(&[qt_eff("Immediately after this effect resolves, Link/Synchro Summon")]),
                        t(" pause in an open Summon Negation Window when resolving at "),
                        tag("Chain Link 1"),
                        t(" (because the Chain has ended), but cannot be summon-negated when resolving at "),
                        tag("Chain Link 2+"),
                        t(" because "),
                        tag("Chain Link 1"),
                        t(" is still waiting to resolve."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Waiting for "),
            card("Branded Fusion", 44362883),
            t(" or "),
            card("Monster Reborn", 83764718),
            t(" to resolve and then trying to flip "),
            card("Solemn Strike", 40605147),
            t(" on the summoned monster—by the time the Chain ends, the monster is already on the field."),
        ],
        golden_takeaway: &[
            t("Inherent & procedure summons outside a Chain can be "),
            strong("summon-negated"),
            t("; effect summons inside a Chain must be stopped by "),
            strong("negating the card or effect on the Chain"),
            t("."),
        ],
    },
    BootcampLessonMeta {
        slug: "leaves-field-trigger-location",
        code: "5.8",
        title: "Leaving the Field, Trigger Location & Flipping Face-Down",
        short_title: "Zone & Flip Rules",
        why_it_matters: &[
            t("When a card moves zones or flips face-down, five core rules take over: hidden destinations cancel "),
            quote(&[qt_cond("leaves the field")]),
            t(" triggers, cards must stay in their "),
            strong("trigger zone"),
            t(" until the next Chain builds, effects resolve in the "),
            strong("location where they were activated"),
            t(", and leaving or flipping face-down wipes "),
            kw("Counters"),
            t(" and "),
            kw("Equip Cards"),
            t(" while sending cards back to their "),
            strong("Owner"),
            t("."),
        ],
        walkthrough: &[
            WalkthroughBlock::BulletList(&[
                StructuredListItem {
                    badge: Some("LEAVES"),
                    lead: "Leaves-the-Field Destination Rule:",
                    body: &[
                        t("Returning a monster "),
                        strong("face-down to the Main Deck or Extra Deck"),
                        t("—or "),
                        strong("banishing it face-down"),
                        t("—prevents "),
                        quote(&[qt_cond("leaves the field")]),
                        t(" triggers from activating (compare destinations on the "),
                        lesson_link(
                            "Removal Ladder (5.1)",
                            BootcampChapterKey::Rulings,
                            "removal-hierarchy",
                        ),
                        t("), whereas sending to GY, banishing face-up, or bouncing a Main Deck monster to hand still triggers."),
                    ],
                },
                StructuredListItem {
                    badge: Some("ZONE"),
                    lead: "Trigger Location Rule:",
                    body: &[
                        t("A card whose trigger condition was met mid-Chain "),
                        strong("must still be in its trigger location"),
                        t(" when the next Chain starts building—removing it from the GY mid-Chain stops that GY trigger from activating."),
                    ],
                },
                StructuredListItem {
                    badge: Some("WHERE"),
                    lead: "Where Effects Resolve (Field Negates vs. GY Triggers):",
                    body: &[
                        t("Effects always resolve in the "),
                        strong("location where they were activated"),
                        t(". On-field negates never stop GY or hand triggers—if "),
                        card("Sangan", 26202165),
                        t(" is negated on field and sent to the GY, its GY trigger still resolves (whereas "),
                        card("Called by the Grave", 24224830),
                        t(" negates that name everywhere). Dodging also differs: "),
                        card("Skill Drain", 82732705),
                        t(" ("),
                        lesson_link(
                            "Floodgates & Conditions (5.3)",
                            BootcampChapterKey::Rulings,
                            "floodgates-disruption",
                        ),
                        t(") checks face-up presence at resolution, whereas once "),
                        card("Effect Veiler", 97268402),
                        t(" or "),
                        card("Infinite Impermanence", 10045474),
                        t(" resolves on a monster, its on-field effect stays negated unless it leaves the field or flips face-down "),
                        strong("before"),
                        t(" they resolve."),
                    ],
                },
                StructuredListItem {
                    badge: Some("RESETS"),
                    lead: "Flipping Face-Down, Temporary Banish, Counters & Equips:",
                    body: &[
                        t("Flipping a monster face-down or temporarily banishing it clears applied effect negations and temporary ATK/DEF modifiers. Returning a temporarily banished monster is "),
                        strong("not a Special Summon"),
                        t("—it triggers no summon effects, cannot be Summon-negated, bypasses Special Summon locks, and places returning Links into any Main Monster Zone (or GY if all 5 are full). "),
                        strong("Counters"),
                        t(" vanish when a card leaves the field, flips face-down, or has its Counter-holding effect negated. "),
                        strong("Equip Cards"),
                        t(" are destroyed by "),
                        strong("game rule"),
                        t(" (no Chain, not "),
                        quote(&[qt_cond("by a card effect")]),
                        t(") if the equipped monster leaves or flips face-down—unlike "),
                        kw("Xyz Materials"),
                        t(", which stay attached face-down ("),
                        lesson_link(
                            "Xyz & Materials (4.4)",
                            BootcampChapterKey::Summoning,
                            "xyz-overlay-materials",
                        ),
                        t(")."),
                    ],
                },
                StructuredListItem {
                    badge: Some("OWNER"),
                    lead: "Owner vs. Controller (Where Cards Return):",
                    body: &[
                        strong("Owner"),
                        t(" (whose Deck the card started in) and "),
                        strong("Controller"),
                        t(" (whose field it sits on) determine destination: whenever a card (such as "),
                        card("Gameciel, the Sea Turtle Kaiju", 55063751),
                        t(") leaves the field, it returns to—and triggers GY or leaves-field effects for—its "),
                        strong("Owner"),
                        t("."),
                    ],
                },
            ]),
        ],
        common_mistake: &[
            t("Activating "),
            card("Mirrorjade the Iceblade Dragon", 44146295),
            t("'s End Phase wipe after it was bounced face-down to the Extra Deck, expecting a GY trigger after "),
            card("D.D. Crow", 24508238),
            t(" banished it mid-Chain, or assuming Counters/Equip Cards survive "),
            card("Book of Moon", 14087893),
            t(" (unlike Xyz Materials, which stay attached)."),
        ],
        golden_takeaway: &[
            t("Hidden face-down destinations cancel "),
            quote(&[qt_cond("leaves the field")]),
            t("; triggers need their card to "),
            strong("stay in its trigger zone"),
            t("; effects resolve where activated (field negates never stop GY triggers); leaving or flipping face-down resets Counters and Equip Cards; and cards always return to—and trigger for—their "),
            strong("Owner"),
            t("."),
        ],
    },
];

// ============================================================================
// Module 01: Card Anatomy, Frames, Property Icons & Card-Reading Lab
// ============================================================================

/// Armageddon Knight — Level 4 DARK Warrior Effect Monster (ATK 1400 / DEF 1200, 1 clean sentence).
pub const ANATOMY_MONSTER_CARD_ID: u32 = 28985331;

/// Reinforcement of the Army — Normal Spell with blank `[SPELL CARD]` Property Icon slot.
pub const ANATOMY_NORMAL_SPELL_CARD_ID: u32 = 32807846;

/// Mystical Space Typhoon — Quick-Play Spell with authentic `[SPELL CARD ⚡]` Property Icon.
pub const ANATOMY_SPELL_CARD_ID: u32 = 5318639;

/// Fire Formation - Tenki — Continuous Spell with `[SPELL CARD ∞]` Property Icon.
pub const ANATOMY_CONTINUOUS_SPELL_CARD_ID: u32 = 57103969;

/// Dragon Ravine — Field Spell with `[SPELL CARD ✦]` Property Icon.
pub const ANATOMY_FIELD_SPELL_CARD_ID: u32 = 62265044;

/// United We Stand — Equip Spell with `[SPELL CARD ✚]` Property Icon.
pub const ANATOMY_EQUIP_SPELL_CARD_ID: u32 = 56747793;

/// Chaos Form — Ritual Spell with `[SPELL CARD 🔥]` Property Icon.
pub const ANATOMY_RITUAL_SPELL_CARD_ID: u32 = 21082832;

/// Sauravis, the Ancient and Ascended — Level 7 LIGHT Dragon Ritual Effect Monster (2600/2800).
pub const ANATOMY_RITUAL_MONSTER_CARD_ID: u32 = 4810828;

/// Compulsory Evacuation Device — Normal Trap with blank `[TRAP CARD]` Property Icon slot.
pub const ANATOMY_NORMAL_TRAP_CARD_ID: u32 = 94192409;

/// Skill Drain — Continuous Trap with `[TRAP CARD ∞]` Property Icon.
pub const ANATOMY_CONTINUOUS_TRAP_CARD_ID: u32 = 82732705;

/// Solemn Judgment — Counter Trap with Magenta frame, `[TRAP]` orb, and `[TRAP CARD ↩]` Property Icon.
pub const ANATOMY_TRAP_CARD_ID: u32 = 41420027;

/// Exact Series-10 (`viewBox="0 0 813 1185"`) spotlight region on a card frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnatomyLandmark {
    pub number: u8,
    pub label: &'static str,
    pub description: &'static str,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub pin_x: u32,
    pub pin_y: u32,
    pub secondary_rect: Option<(u32, u32, u32, u32)>,
}

pub const ANATOMY_LANDMARKS: [AnatomyLandmark; 7] = [
    AnatomyLandmark {
        number: 1,
        label: "Card Name",
        description: "Identifies the exact card (referenced by card effects).",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "Attribute",
        description: "Elemental trait (DARK, LIGHT, FIRE, WATER, EARTH, WIND, DIVINE) checked by effects.",
        x: 672,
        y: 49,
        w: 88,
        h: 88,
        pin_x: 778,
        pin_y: 32,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Level Stars",
        description: "4 stars = free Normal Summon (Lv 1–4 free, Lv 5–6 = 1 Tribute, Lv 7+ = 2 Tributes).",
        x: 520,
        y: 140,
        w: 212,
        h: 52,
        pin_x: 766,
        pin_y: 166,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Artwork",
        description: "Visual identity (makes cards recognizable at a glance on the field).",
        x: 92,
        y: 212,
        w: 629,
        h: 629,
        pin_x: 96,
        pin_y: 244,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Type & Ability Line",
        description: "[Warrior / Effect]: Monster Type (Warrior) + whether it has an effect (Effect) vs. flavor text (Normal).",
        x: 54,
        y: 886,
        w: 410,
        h: 34,
        pin_x: 496,
        pin_y: 890,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 6,
        label: "Text Box",
        description: "The actual rules of the card; punctuation here controls exact timing and rulings.",
        x: 54,
        y: 920,
        w: 705,
        h: 154,
        pin_x: 776,
        pin_y: 966,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 7,
        label: "ATK / DEF",
        description: "Battle stats: Attack (ATK) when vertical, Defense (DEF) when horizontal.",
        x: 420,
        y: 1074,
        w: 338,
        h: 42,
        pin_x: 422,
        pin_y: 1095,
        secondary_rect: None,
    },
];

/// Exact Series-10 (`viewBox="0 0 813 1185"`) spotlight regions on Reinforcement of the Army (32807846).
pub const NORMAL_SPELL_ANATOMY_LANDMARKS: [AnatomyLandmark; 5] = [
    AnatomyLandmark {
        number: 1,
        label: "Card Name",
        description: "Identifies the exact Spell Card so you can track it in your hand, Deck, or Graveyard.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "[SPELL] Orb",
        description: "Teal Spell orb identifies a Spell Card playable straight from your hand during your Main Phase.",
        x: 672,
        y: 49,
        w: 88,
        h: 88,
        pin_x: 778,
        pin_y: 32,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Blank Property Slot [SPELL CARD]",
        description: "Replaces Level stars: no icon next to [SPELL CARD] marks a Normal Spell.",
        x: 428,
        y: 134,
        w: 326,
        h: 68,
        pin_x: 400,
        pin_y: 168,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Artwork",
        description: "Instant visual identifier when played into your Spell & Trap Zone.",
        x: 92,
        y: 212,
        w: 629,
        h: 629,
        pin_x: 96,
        pin_y: 244,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Effect Text Box",
        description: "Full rules box (no ATK/DEF footer): adds 1 Level 4 or lower Warrior monster from your Deck to your hand.",
        x: 54,
        y: 884,
        w: 705,
        h: 234,
        pin_x: 776,
        pin_y: 966,
        secondary_rect: None,
    },
];

/// Exact Series-10 (`viewBox="0 0 813 1185"`) spotlight regions on Mystical Space Typhoon (5318639).
pub const SPELL_ANATOMY_LANDMARKS: [AnatomyLandmark; 5] = [
    AnatomyLandmark {
        number: 1,
        label: "Card Name",
        description: "Identifies the exact Spell Card so you can recognize it on the field or when referenced in card text.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "[SPELL] Orb",
        description: "Teal Spell orb identifies the card's primary Spell Card type at a glance.",
        x: 672,
        y: 49,
        w: 88,
        h: 88,
        pin_x: 778,
        pin_y: 32,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Type & Property Icon [SPELL CARD ⚡]",
        description: "Replaces Level stars on Spells & Traps: the lightning icon marks a Quick-Play Spell.",
        x: 394,
        y: 134,
        w: 360,
        h: 68,
        pin_x: 368,
        pin_y: 168,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Artwork",
        description: "Instant visual identifier when the card sits in your Spell & Trap Zone.",
        x: 92,
        y: 212,
        w: 629,
        h: 629,
        pin_x: 96,
        pin_y: 244,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Effect Text Box",
        description: "Full rules box (no ATK/DEF footer): targets and destroys 1 Spell/Trap on the field.",
        x: 54,
        y: 884,
        w: 705,
        h: 234,
        pin_x: 776,
        pin_y: 966,
        secondary_rect: None,
    },
];

/// Exact Series-10 (`viewBox="0 0 813 1185"`) spotlight regions on Fire Formation - Tenki (57103969).
pub const CONTINUOUS_SPELL_ANATOMY_LANDMARKS: [AnatomyLandmark; 5] = [
    AnatomyLandmark {
        number: 1,
        label: "Card Name",
        description: "Identifies the exact Continuous Spell Card while it stays active on your board or in your Deck.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "[SPELL] Orb",
        description: "Teal Spell orb identifies a Spell Card playable straight from your hand during your Main Phase.",
        x: 672,
        y: 49,
        w: 88,
        h: 88,
        pin_x: 778,
        pin_y: 32,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Type & Property Icon [SPELL CARD ∞]",
        description: "Replaces Level stars: the infinity icon marks a Continuous Spell that stays face-up on the field.",
        x: 394,
        y: 134,
        w: 360,
        h: 68,
        pin_x: 368,
        pin_y: 168,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Artwork",
        description: "Visual identifier while the Continuous Spell remains face-up in your Spell & Trap Zone.",
        x: 92,
        y: 212,
        w: 629,
        h: 629,
        pin_x: 96,
        pin_y: 244,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Effect Text Box",
        description: "Full rules box (no ATK/DEF footer): searches 1 Level 4 or lower Beast-Warrior on activation and gives all Beast-Warriors you control +100 ATK while face-up.",
        x: 54,
        y: 884,
        w: 705,
        h: 234,
        pin_x: 776,
        pin_y: 966,
        secondary_rect: None,
    },
];

/// Exact Series-10 (`viewBox="0 0 813 1185"`) spotlight regions on Dragon Ravine (62265044).
pub const FIELD_SPELL_ANATOMY_LANDMARKS: [AnatomyLandmark; 5] = [
    AnatomyLandmark {
        number: 1,
        label: "Card Name",
        description: "Identifies the exact Field Spell Card sitting in your dedicated Field Zone.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "[SPELL] Orb",
        description: "Teal Spell orb identifies a Spell Card playable straight from your hand during your Main Phase.",
        x: 672,
        y: 49,
        w: 88,
        h: 88,
        pin_x: 778,
        pin_y: 32,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Type & Property Icon [SPELL CARD ✦]",
        description: "Replaces Level stars: the compass-star icon marks a Field Spell played in its own Field Zone.",
        x: 394,
        y: 134,
        w: 360,
        h: 68,
        pin_x: 368,
        pin_y: 168,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Artwork",
        description: "Visual identifier while the Field Spell stays active in your Field Zone.",
        x: 92,
        y: 212,
        w: 629,
        h: 629,
        pin_x: 96,
        pin_y: 244,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Effect Text Box",
        description: "Full rules box (no ATK/DEF footer): once per turn, discard 1 card to either add a Level 4 or lower Dragunity monster from your Deck to your hand or send 1 Dragon monster from your Deck to the Graveyard.",
        x: 54,
        y: 884,
        w: 705,
        h: 234,
        pin_x: 776,
        pin_y: 966,
        secondary_rect: None,
    },
];

/// Exact Series-10 (`viewBox="0 0 813 1185"`) spotlight regions on United We Stand (56747793).
pub const EQUIP_SPELL_ANATOMY_LANDMARKS: [AnatomyLandmark; 5] = [
    AnatomyLandmark {
        number: 1,
        label: "Card Name",
        description: "Identifies the exact Equip Spell Card attached to a face-up monster on the field.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "[SPELL] Orb",
        description: "Teal Spell orb identifies a Spell Card playable straight from your hand during your Main Phase.",
        x: 672,
        y: 49,
        w: 88,
        h: 88,
        pin_x: 778,
        pin_y: 32,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Type & Property Icon [SPELL CARD ✚]",
        description: "Replaces Level stars: the cross icon marks an Equip Spell that always targets 1 face-up monster on activation and stays equipped on the field.",
        x: 394,
        y: 134,
        w: 360,
        h: 68,
        pin_x: 368,
        pin_y: 168,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Artwork",
        description: "Visual identifier while the Equip Spell stays attached in your Spell & Trap Zone.",
        x: 92,
        y: 212,
        w: 629,
        h: 629,
        pin_x: 96,
        pin_y: 244,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Effect Text Box",
        description: "Full rules box (no ATK/DEF footer): boosts the equipped monster by 800 ATK/DEF for each face-up monster you control.",
        x: 54,
        y: 884,
        w: 705,
        h: 234,
        pin_x: 776,
        pin_y: 966,
        secondary_rect: None,
    },
];

/// Exact Series-10 (`viewBox="0 0 813 1185"`) spotlight regions on Chaos Form (21082832).
pub const RITUAL_SPELL_ANATOMY_LANDMARKS: [AnatomyLandmark; 5] = [
    AnatomyLandmark {
        number: 1,
        label: "Card Name",
        description: "Identifies the exact Ritual Spell Card needed to pair with a matching Ritual Monster.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "[SPELL] Orb",
        description: "Teal Spell orb identifies a Spell Card playable straight from your hand during your Main Phase.",
        x: 672,
        y: 49,
        w: 88,
        h: 88,
        pin_x: 778,
        pin_y: 32,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Type & Property Icon [SPELL CARD 🔥]",
        description: "Replaces Level stars: the flame icon marks a Ritual Spell played in your Main Phase to Ritual Summon a blue-frame Ritual Monster.",
        x: 394,
        y: 134,
        w: 360,
        h: 68,
        pin_x: 368,
        pin_y: 168,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Artwork",
        description: "Visual identifier when played to Ritual Summon a Chaos or Black Luster Soldier Ritual Monster.",
        x: 92,
        y: 212,
        w: 629,
        h: 629,
        pin_x: 96,
        pin_y: 244,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Effect Text Box",
        description: "Full rules box (no ATK/DEF footer): names the eligible Ritual Monsters and the exact Level Tributing or GY banishing required at resolution.",
        x: 54,
        y: 884,
        w: 705,
        h: 234,
        pin_x: 776,
        pin_y: 966,
        secondary_rect: None,
    },
];

/// Exact Series-10 (`viewBox="0 0 813 1185"`) spotlight regions on Compulsory Evacuation Device (94192409).
pub const NORMAL_TRAP_ANATOMY_LANDMARKS: [AnatomyLandmark; 5] = [
    AnatomyLandmark {
        number: 1,
        label: "Card Name",
        description: "Identifies the exact Normal Trap Card once flipped face-up in your Spell & Trap Zone.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "[TRAP] Orb",
        description: "Magenta Trap orb identifies a Trap Card that must be Set face-down first before flipping next turn.",
        x: 672,
        y: 49,
        w: 88,
        h: 88,
        pin_x: 778,
        pin_y: 32,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Blank Property Slot [TRAP CARD]",
        description: "Replaces Level stars: no icon next to [TRAP CARD] marks a Normal Trap.",
        x: 428,
        y: 134,
        w: 326,
        h: 68,
        pin_x: 400,
        pin_y: 168,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Artwork",
        description: "Visual identifier once the Set Normal Trap flips face-up during either player's turn.",
        x: 92,
        y: 212,
        w: 629,
        h: 629,
        pin_x: 96,
        pin_y: 244,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Effect Text Box",
        description: "Full rules box (no ATK/DEF footer): targets 1 monster on the field and returns it to the hand.",
        x: 54,
        y: 884,
        w: 705,
        h: 234,
        pin_x: 776,
        pin_y: 966,
        secondary_rect: None,
    },
];

/// Exact Series-10 (`viewBox="0 0 813 1185"`) spotlight regions on Skill Drain (82732705).
pub const CONTINUOUS_TRAP_ANATOMY_LANDMARKS: [AnatomyLandmark; 5] = [
    AnatomyLandmark {
        number: 1,
        label: "Card Name",
        description: "Identifies the exact Continuous Trap Card while it stays face-up in your Spell & Trap Zone.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "[TRAP] Orb",
        description: "Magenta Trap orb identifies a Trap Card that must be Set face-down first before flipping next turn.",
        x: 672,
        y: 49,
        w: 88,
        h: 88,
        pin_x: 778,
        pin_y: 32,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Type & Property Icon [TRAP CARD ∞]",
        description: "Replaces Level stars: the infinity icon marks a Continuous Trap that stays face-up on the field.",
        x: 394,
        y: 134,
        w: 360,
        h: 68,
        pin_x: 368,
        pin_y: 168,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Artwork",
        description: "Visual identifier while the Continuous Trap stays face-up in your Spell & Trap Zone.",
        x: 92,
        y: 212,
        w: 629,
        h: 629,
        pin_x: 96,
        pin_y: 244,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Effect Text Box",
        description: "Full rules box (no ATK/DEF footer): activates by paying 1000 Life Points (LP), then negates the effects of all face-up monsters while they are face-up on the field.",
        x: 54,
        y: 884,
        w: 705,
        h: 234,
        pin_x: 776,
        pin_y: 966,
        secondary_rect: None,
    },
];

/// Exact Series-10 (`viewBox="0 0 813 1185"`) spotlight regions on Solemn Judgment (41420027).
pub const TRAP_ANATOMY_LANDMARKS: [AnatomyLandmark; 5] = [
    AnatomyLandmark {
        number: 1,
        label: "Card Name",
        description: "Identifies the exact Trap Card once flipped face-up in your Spell & Trap Zone.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "[TRAP] Orb",
        description: "Magenta Trap orb identifies a Trap Card that must be Set face-down first before flipping next turn.",
        x: 672,
        y: 49,
        w: 88,
        h: 88,
        pin_x: 778,
        pin_y: 32,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Type & Property Icon [TRAP CARD ↩]",
        description: "Replaces Level stars: the curved arrow marks a Counter Trap.",
        x: 394,
        y: 134,
        w: 360,
        h: 68,
        pin_x: 368,
        pin_y: 168,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Artwork",
        description: "Visual identifier once the Set Trap flips face-up to interrupt a Summon or Spell/Trap Card.",
        x: 92,
        y: 212,
        w: 629,
        h: 629,
        pin_x: 96,
        pin_y: 244,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Effect Text Box",
        description: "Full rules box (no ATK/DEF footer): when a monster(s) would be Summoned, or a Spell/Trap Card is activated, pay half your Life Points to negate the Summon or activation and destroy it.",
        x: 54,
        y: 884,
        w: 705,
        h: 234,
        pin_x: 776,
        pin_y: 966,
        secondary_rect: None,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpellTrapAnatomyTab {
    pub tab_label: &'static str,
    pub card_id: u32,
    pub default_idx: usize,
    pub svg_id_prefix: &'static str,
    pub list_aria_label: &'static str,
    pub landmarks: &'static [AnatomyLandmark; 5],
}

pub const SPELL_TRAP_ANATOMY_TABS: [SpellTrapAnatomyTab; 9] = [
    SpellTrapAnatomyTab {
        tab_label: "Normal Spell",
        card_id: ANATOMY_NORMAL_SPELL_CARD_ID,
        default_idx: 2,
        svg_id_prefix: "anatomy-norm-spell-",
        list_aria_label: "5 Normal Spell Card Landmarks",
        landmarks: &NORMAL_SPELL_ANATOMY_LANDMARKS,
    },
    SpellTrapAnatomyTab {
        tab_label: "Quick-Play Spell ⚡",
        card_id: ANATOMY_SPELL_CARD_ID,
        default_idx: 2,
        svg_id_prefix: "anatomy-spell-",
        list_aria_label: "5 Quick-Play Spell Card Landmarks",
        landmarks: &SPELL_ANATOMY_LANDMARKS,
    },
    SpellTrapAnatomyTab {
        tab_label: "Continuous Spell ∞",
        card_id: ANATOMY_CONTINUOUS_SPELL_CARD_ID,
        default_idx: 2,
        svg_id_prefix: "anatomy-cont-spell-",
        list_aria_label: "5 Continuous Spell Card Landmarks",
        landmarks: &CONTINUOUS_SPELL_ANATOMY_LANDMARKS,
    },
    SpellTrapAnatomyTab {
        tab_label: "Field Spell ✦",
        card_id: ANATOMY_FIELD_SPELL_CARD_ID,
        default_idx: 2,
        svg_id_prefix: "anatomy-field-spell-",
        list_aria_label: "5 Field Spell Card Landmarks",
        landmarks: &FIELD_SPELL_ANATOMY_LANDMARKS,
    },
    SpellTrapAnatomyTab {
        tab_label: "Equip Spell ✚",
        card_id: ANATOMY_EQUIP_SPELL_CARD_ID,
        default_idx: 2,
        svg_id_prefix: "anatomy-equip-spell-",
        list_aria_label: "5 Equip Spell Card Landmarks",
        landmarks: &EQUIP_SPELL_ANATOMY_LANDMARKS,
    },
    SpellTrapAnatomyTab {
        tab_label: "Ritual Spell 🔥",
        card_id: ANATOMY_RITUAL_SPELL_CARD_ID,
        default_idx: 2,
        svg_id_prefix: "anatomy-ritual-spell-",
        list_aria_label: "5 Ritual Spell Card Landmarks",
        landmarks: &RITUAL_SPELL_ANATOMY_LANDMARKS,
    },
    SpellTrapAnatomyTab {
        tab_label: "Normal Trap",
        card_id: ANATOMY_NORMAL_TRAP_CARD_ID,
        default_idx: 2,
        svg_id_prefix: "anatomy-norm-trap-",
        list_aria_label: "5 Normal Trap Card Landmarks",
        landmarks: &NORMAL_TRAP_ANATOMY_LANDMARKS,
    },
    SpellTrapAnatomyTab {
        tab_label: "Continuous Trap ∞",
        card_id: ANATOMY_CONTINUOUS_TRAP_CARD_ID,
        default_idx: 2,
        svg_id_prefix: "anatomy-cont-trap-",
        list_aria_label: "5 Continuous Trap Card Landmarks",
        landmarks: &CONTINUOUS_TRAP_ANATOMY_LANDMARKS,
    },
    SpellTrapAnatomyTab {
        tab_label: "Counter Trap ↩",
        card_id: ANATOMY_TRAP_CARD_ID,
        default_idx: 2,
        svg_id_prefix: "anatomy-trap-",
        list_aria_label: "5 Counter Trap Card Landmarks",
        landmarks: &TRAP_ANATOMY_LANDMARKS,
    },
];

/// Mirrorjade the Iceblade Dragon — Level 8 DARK Wyrm Fusion Effect Monster (3000/2500).
pub const ANATOMY_FUSION_CARD_ID: u32 = 44146295;
/// Swordsoul Grandmaster - Chixiao — Level 8 LIGHT Wyrm Synchro Effect Monster (2800/1000).
pub const ANATOMY_SYNCHRO_CARD_ID: u32 = 69248256;
/// Dingirsu, the Orcust of the Evening Star — Rank 8 DARK Machine Xyz Effect Monster (2600/2100).
pub const ANATOMY_XYZ_CARD_ID: u32 = 93854893;
/// Knightmare Unicorn — Link-3 DARK Fiend Link Effect Monster (ATK 2200, arrows ◀ ▼ ▶).
pub const ANATOMY_LINK_CARD_ID: u32 = 38342335;
/// Odd-Eyes Pendulum Dragon — Level 7 Scale 4/4 DARK Dragon Pendulum Effect Monster (2500/2000).
pub const ANATOMY_PENDULUM_CARD_ID: u32 = 16178681;

pub const FUSION_ANATOMY_LANDMARKS: [AnatomyLandmark; 7] = [
    AnatomyLandmark {
        number: 1,
        label: "Purple Frame & Card Name",
        description: "Purple frame identifies an Extra Deck Fusion Monster that starts face-down in your Extra Deck.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "Attribute",
        description: "Elemental Attribute (DARK) checked by Fusion recipes like Super Polymerization and Branded effects.",
        x: 672,
        y: 49,
        w: 88,
        h: 88,
        pin_x: 778,
        pin_y: 32,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Right-Aligned Level 8 Stars",
        description: "Fusion Monsters still have standard right-aligned Level stars (checked by Synchro/Xyz/Level rules).",
        x: 308,
        y: 140,
        w: 424,
        h: 52,
        pin_x: 766,
        pin_y: 166,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Type [Wyrm / Fusion / Effect]",
        description: "Confirms Fusion card type (must be properly Fusion Summoned before reviving from GY).",
        x: 54,
        y: 886,
        w: 470,
        h: 34,
        pin_x: 556,
        pin_y: 890,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Line 1: Fusion Material Recipe",
        description: "Exact ingredients ('Fallen of Albaz' + 1 Fusion, Synchro, Xyz, or Link Monster) fused at resolution.",
        x: 54,
        y: 916,
        w: 705,
        h: 22,
        pin_x: 776,
        pin_y: 927,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 6,
        label: "Effect Box",
        description: "Quick Effect non-targeting banish (sending an Extra Deck Fusion as cost before ';') plus end-phase wipe.",
        x: 54,
        y: 938,
        w: 705,
        h: 136,
        pin_x: 776,
        pin_y: 1005,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 7,
        label: "ATK / DEF",
        description: "3000 ATK / 2500 DEF battle stats.",
        x: 420,
        y: 1074,
        w: 338,
        h: 42,
        pin_x: 422,
        pin_y: 1095,
        secondary_rect: None,
    },
];

pub const SYNCHRO_ANATOMY_LANDMARKS: [AnatomyLandmark; 6] = [
    AnatomyLandmark {
        number: 1,
        label: "White Frame & Card Name",
        description: "White frame marks a Synchro Monster waiting face-down in your Extra Deck.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "Right-Aligned Level 8 Stars",
        description: "Target Level sum (8): your face-up Tuner + non-Tuner Levels must add up to exactly 8.",
        x: 308,
        y: 140,
        w: 424,
        h: 52,
        pin_x: 766,
        pin_y: 166,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Type [Wyrm / Synchro / Effect]",
        description: "Identifies Synchro card type — summoned inherently during your open Main Phase (no Chain).",
        x: 54,
        y: 886,
        w: 480,
        h: 34,
        pin_x: 566,
        pin_y: 890,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Line 1: 1 Tuner + 1+ non-Tuner",
        description: "Material recipe on line 1 ('1 Tuner + 1+ non-Tuner Wyrm monsters') — Tokens are legal Synchro material!",
        x: 54,
        y: 916,
        w: 705,
        h: 22,
        pin_x: 776,
        pin_y: 927,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Effect Box",
        description: "On-Synchro-Summon search trigger plus a Quick Effect monster negate.",
        x: 54,
        y: 938,
        w: 705,
        h: 136,
        pin_x: 776,
        pin_y: 1005,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 6,
        label: "ATK / DEF",
        description: "2800 ATK / 1000 DEF battle stats.",
        x: 420,
        y: 1074,
        w: 338,
        h: 42,
        pin_x: 422,
        pin_y: 1095,
        secondary_rect: None,
    },
];

pub const XYZ_ANATOMY_LANDMARKS: [AnatomyLandmark; 6] = [
    AnatomyLandmark {
        number: 1,
        label: "Black Frame & Card Name",
        description: "Black starfield frame identifies an Xyz Monster that stacks materials underneath it.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "Left-Aligned Rank 8 Stars",
        description: "Black-and-gold Rank stars align on the left — Ranks are not Levels, so Level-based effects never apply.",
        x: 78,
        y: 140,
        w: 436,
        h: 52,
        pin_x: 536,
        pin_y: 166,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Type [Machine / Xyz / Effect]",
        description: "Confirms Machine Type and Xyz Effect Monster card type.",
        x: 54,
        y: 886,
        w: 470,
        h: 34,
        pin_x: 556,
        pin_y: 890,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Line 1: 2 Level 8 Monsters",
        description: "Overlay requirement on line 1 (matching-Level monsters, plus Dingirsu's alternate 1-Orcust-Link overlay!).",
        x: 54,
        y: 916,
        w: 705,
        h: 20,
        pin_x: 776,
        pin_y: 927,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Detach / Attach Effect Box",
        description: "On-summon non-targeting send or attach banished Machine, plus no-Chain detach destruction replacement.",
        x: 54,
        y: 936,
        w: 705,
        h: 138,
        pin_x: 776,
        pin_y: 1005,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 6,
        label: "ATK / DEF",
        description: "2600 ATK / 2100 DEF battle stats.",
        x: 420,
        y: 1074,
        w: 338,
        h: 42,
        pin_x: 422,
        pin_y: 1095,
        secondary_rect: None,
    },
];

pub const LINK_ANATOMY_LANDMARKS: [AnatomyLandmark; 6] = [
    AnatomyLandmark {
        number: 1,
        label: "Cobalt Frame & Name (No Stars!)",
        description: "Dark blue hexagon frame with zero Level or Rank stars — Link Monsters have no Level at all.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "Active Link Arrows Ring (◀ ▼ ▶)",
        description: "Red directional arrows around the art frame unlock Linked Monster Zones and form Co-Links when pointing face-to-face.",
        x: 52,
        y: 170,
        w: 710,
        h: 710,
        pin_x: 220,
        pin_y: 854,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Type [Fiend / Link / Effect]",
        description: "Identifies Link card type — summoned from the Extra Deck into an Extra Monster Zone or a Linked Monster Zone.",
        x: 54,
        y: 886,
        w: 460,
        h: 34,
        pin_x: 548,
        pin_y: 890,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Line 1: Material Recipe",
        description: "Printed recipe ('2+ monsters with different names') must be met alongside total Link Rating 3.",
        x: 54,
        y: 916,
        w: 705,
        h: 20,
        pin_x: 776,
        pin_y: 927,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Co-Link Effect Box",
        description: "Discards 1 as cost (;) to return any card to the Deck, and draws 1 extra card if Co-Linked!",
        x: 54,
        y: 936,
        w: 705,
        h: 138,
        pin_x: 776,
        pin_y: 1005,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 6,
        label: "LINK-3 Replacing DEF",
        description: "Link Rating replaces DEF completely — Link Monsters can never be placed in Defense Position or flipped face-down.",
        x: 642,
        y: 1074,
        w: 116,
        h: 42,
        pin_x: 776,
        pin_y: 1095,
        secondary_rect: None,
    },
];

pub const PENDULUM_ANATOMY_LANDMARKS: [AnatomyLandmark; 7] = [
    AnatomyLandmark {
        number: 1,
        label: "Dual Orange / Teal Frame & Name",
        description: "Half Effect Monster (top), half Spell Card (bottom) — functions as a Spell in a Pendulum Zone or a Monster in a Main Monster Zone.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "Level 7 Stars",
        description: "Right-aligned Level 7 determines when this monster can be Pendulum Summoned (e.g., between Scales 1 and 8).",
        x: 360,
        y: 140,
        w: 372,
        h: 52,
        pin_x: 766,
        pin_y: 166,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Left & Right Scale Diamonds (4 / 4)",
        description: "Blue left & red right Scale Diamonds set the number range for your once-per-turn Pendulum Summon.",
        x: 48,
        y: 744,
        w: 74,
        h: 123,
        pin_x: 52,
        pin_y: 728,
        secondary_rect: Some((692, 744, 74, 123)),
    },
    AnatomyLandmark {
        number: 4,
        label: "Top Pendulum Effect Box (P①)",
        description: "Active only while placed in your Left or Right Pendulum Zone as a Spell Card (labeled P① in YGO Card Compiler).",
        x: 121,
        y: 746,
        w: 571,
        h: 119,
        pin_x: 406,
        pin_y: 724,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Type [Dragon / Pendulum / Effect]",
        description: "Confirms Pendulum hybrid type — redirects Face-Up to the Extra Deck whenever sent from the field to the GY.",
        x: 54,
        y: 886,
        w: 495,
        h: 34,
        pin_x: 584,
        pin_y: 890,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 6,
        label: "Bottom Monster Effect Box",
        description: "Active only while summoned as a Monster in a Monster Zone (ignored while sitting in a Pendulum Scale Zone).",
        x: 54,
        y: 918,
        w: 705,
        h: 156,
        pin_x: 776,
        pin_y: 966,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 7,
        label: "ATK / DEF",
        description: "2500 ATK / 2000 DEF — battle stats used while summoned to a Main Monster Zone or Extra Monster Zone.",
        x: 420,
        y: 1074,
        w: 338,
        h: 42,
        pin_x: 422,
        pin_y: 1095,
        secondary_rect: None,
    },
];

/// Sauravis, the Ancient and Ascended — blue-framed Main Deck Ritual Monster (4810828).
pub const RITUAL_MONSTER_ANATOMY_LANDMARKS: [AnatomyLandmark; 7] = [
    AnatomyLandmark {
        number: 1,
        label: "Blue Frame & Card Name",
        description: "Blue frame marks a Ritual Monster that lives in the Main Deck—never in the Extra Deck.",
        x: 50,
        y: 46,
        w: 622,
        h: 90,
        pin_x: 36,
        pin_y: 36,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 2,
        label: "Attribute",
        description: "LIGHT Attribute. Some Ritual Spells, such as Sprite's Blessing, only Ritual Summon LIGHT monsters.",
        x: 672,
        y: 49,
        w: 88,
        h: 88,
        pin_x: 778,
        pin_y: 32,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 3,
        label: "Right-Aligned Level 7 Stars",
        description: "Level 7 is the amount of Tribute Levels the Ritual Spell must supply (Sprite's Blessing requires exactly 7).",
        x: 308,
        y: 140,
        w: 424,
        h: 52,
        pin_x: 766,
        pin_y: 166,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 4,
        label: "Type [Dragon / Ritual / Effect]",
        description: "The Ritual card type confirms it must be Ritual Summoned before it can be revived from the Graveyard.",
        x: 54,
        y: 886,
        w: 470,
        h: 34,
        pin_x: 556,
        pin_y: 890,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 5,
        label: "Line 1: Ritual Spell Pairing",
        description: "Names the Ritual Spell that can summon it: 'You can Ritual Summon this card with Sprite's Blessing.'",
        x: 54,
        y: 916,
        w: 705,
        h: 22,
        pin_x: 776,
        pin_y: 927,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 6,
        label: "Effect Box",
        description: "Sauravis's Quick Effect banishes itself from the hand to negate an effect that targets a monster you control.",
        x: 54,
        y: 938,
        w: 705,
        h: 136,
        pin_x: 776,
        pin_y: 1005,
        secondary_rect: None,
    },
    AnatomyLandmark {
        number: 7,
        label: "ATK / DEF",
        description: "2600 ATK / 2800 DEF battle stats.",
        x: 420,
        y: 1074,
        w: 338,
        h: 42,
        pin_x: 422,
        pin_y: 1095,
        secondary_rect: None,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameColorMeta {
    pub name: &'static str,
    pub slug: &'static str,
    pub deck: &'static str,
    pub note: &'static str,
}

/// Core 4 Main Deck card families taught first in Module 01 (ZERO Extra Deck / Pendulum overload).
pub const CORE_MAIN_DECK_FRAMES: [FrameColorMeta; 4] = [
    FrameColorMeta {
        name: "Normal Monster",
        slug: "normal",
        deck: "Main",
        note: "Yellow frame · No effect; italic flavor text only.",
    },
    FrameColorMeta {
        name: "Effect Monster",
        slug: "effect",
        deck: "Main",
        note: "Orange frame · Has official rules and abilities printed in the text box.",
    },
    FrameColorMeta {
        name: "Spell Card",
        slug: "spell",
        deck: "Main",
        note: "Teal frame · Played directly from your hand during your Main Phase.",
    },
    FrameColorMeta {
        name: "Trap Card",
        slug: "trap",
        deck: "Main",
        note: "Magenta frame · Set face-down for 1 turn first, then flip to disrupt on your opponent's turn.",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PropertyIconMeta {
    pub name: &'static str,
    pub icon_url: &'static str,
    pub speed: &'static str,
    pub note: &'static str,
}

pub const PROPERTY_ICONS: [PropertyIconMeta; 6] = [
    PropertyIconMeta {
        name: "Quick-Play",
        icon_url: "/s10/icon-quickplay.webp",
        speed: "Fast (Chainable)",
        note: "Play from hand any phase on your turn; once Set, cannot activate that same turn.",
    },
    PropertyIconMeta {
        name: "Continuous",
        icon_url: "/s10/icon-continuous.webp",
        speed: "Spell: Slow / Trap: Fast",
        note: "Stays face-up on the field; must remain face-up to resolve.",
    },
    PropertyIconMeta {
        name: "Counter",
        icon_url: "/s10/icon-counter.webp",
        speed: "Fastest (Counter Only)",
        note: "Fastest cards in Yu-Gi-Oh! Only another Counter Trap can chain.",
    },
    PropertyIconMeta {
        name: "Equip",
        icon_url: "/s10/icon-equip.webp",
        speed: "Slow (Your Main Phase)",
        note: "Targets & attaches to 1 face-up monster; destroyed if it leaves.",
    },
    PropertyIconMeta {
        name: "Field",
        icon_url: "/s10/icon-field.webp",
        speed: "Slow (Your Main Phase)",
        note: "Sits in your dedicated Field Zone; both players can control an active Field Spell at once.",
    },
    PropertyIconMeta {
        name: "Ritual",
        icon_url: "/s10/icon-ritual.webp",
        speed: "Slow (Your Main Phase)",
        note: "Tributes monsters from hand/field to Ritual Summon from hand.",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DissectorPreset {
    pub card_id: u32,
    pub tab_label: &'static str,
    pub concept_badge: &'static str,
    pub prompt: &'static [RichSpan],
}

pub const PSCT_DISSECTOR_CARDS: [DissectorPreset; 5] = [
    DissectorPreset {
        card_id: 40605147,
        tab_label: "1. Solemn Strike",
        concept_badge: "Full : Condition · ; LP Cost · Effect",
        prompt: &[
            t("One Counter Trap sentence lighting up all 3 stages immediately — Sky Condition ("),
            tag(":"),
            t("), Amber "),
            quote(&[qt_cost("Pay 1500 LP"), qt_punct(";")]),
            t(" Cost, and Emerald negate + destroy resolution."),
        ],
    },
    DissectorPreset {
        card_id: 97268402,
        tab_label: "2. Effect Veiler",
        concept_badge: ": Condition · ; Cost + Target · Effect",
        prompt: &[
            t("A Quick Effect monster: Condition ("),
            tag(":"),
            t(") during opponent's Main Phase, Cost & Target ("),
            tag(";"),
            t(") sending itself to GY and targeting a face-up monster, then Effect negating it."),
        ],
    },
    DissectorPreset {
        card_id: 14558127,
        tab_label: "3. Ash Blossom",
        concept_badge: ": Condition · ; Cost · Trigger List ●",
        prompt: &[
            t("A hand-activated Quick Effect: Sky Condition ("),
            tag(":"),
            t("), Amber Discard Cost ("),
            tag(";"),
            t("), and Emerald Negate Effect — with ● bullets listing which Deck-touching triggers qualify."),
        ],
    },
    DissectorPreset {
        card_id: 24299458,
        tab_label: "4. Forbidden Droplet",
        concept_badge: "Cost Send (;) · Non-Targeting (choose)",
        prompt: &[
            t("Everything before "),
            tag(";"),
            t(" is paid as Cost immediately. Notice it writes "),
            quote(&[qt_eff("choose")]),
            t(" (not "),
            quote(&[qt_target("target")]),
            t(") after "),
            tag(";"),
            t(" — bypassing Target Immunity!"),
        ],
    },
    DissectorPreset {
        card_id: 32909498,
        tab_label: "5. Kashtira Fenrir",
        concept_badge: "Inherent Summon · ① ② Multi-Effect · Archetype",
        prompt: &[
            t("All concepts together: zero-punctuation Inherent Special Summon from hand, a once-per-turn card-name limit, ① Condition ("),
            tag(":"),
            t(") searching a "),
            quote(&[qt_plain("\"Kashtira\" monster")]),
            t(", and ② Condition ("),
            tag(":"),
            t(") + Target ("),
            tag(";"),
            t(") banish face-down!"),
        ],
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProofCardEntry {
    pub card_id: u32,
    pub label: &'static str,
    pub takeaway: &'static str,
}

pub const MODULE1_COND_PROOFS: [ProofCardEntry; 2] = [
    ProofCardEntry {
        card_id: 10802915,
        label: "Condition (:)",
        takeaway: "'When this card is Normal Summoned:' — triggers only on a Normal Summon.",
    },
    ProofCardEntry {
        card_id: 40044918,
        label: "Broad Trigger (:)",
        takeaway: "'When this card is Normal or Special Summoned:' — triggers on either summon!",
    },
];

pub const MODULE1_COST_PROOFS: [ProofCardEntry; 2] = [
    ProofCardEntry {
        card_id: 2295440,
        label: "Send Cost (;)",
        takeaway: "Sends 1 monster from your hand to the GY before ';' as activation cost—paid upfront even if negated.",
    },
    ProofCardEntry {
        card_id: 97631303,
        label: "Setup Cost (;)",
        takeaway: "Sends a Level 6+ Spellcaster from the Deck to the GY as cost—the GY setup stays even if the Summon is negated.",
    },
];

pub const MODULE1_PROOF_CARDS: [ProofCardEntry; 2] = [
    ProofCardEntry {
        card_id: 24299458,
        label: "Cost Send (;)",
        takeaway: "Sends cards before ';' as activation cost — does not trigger 'sent to GY by a card effect'.",
    },
    ProofCardEntry {
        card_id: 572850,
        label: "Effect Send",
        takeaway: "Sends a monster at resolution (no ';') — triggers 'sent to GY by a card effect'.",
    },
];

pub const MODULE1_TARGETING_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 5318639,
        label: "Targets (Before ;)",
        takeaway: "Literally writes 'Target 1 Spell/Trap;' — opponent sees the exact card before chaining.",
    },
    ProofCardEntry {
        card_id: 14087893,
        label: "Target & Dodge Tool",
        takeaway: "Targets 1 face-up monster — and flipping your own monster face-down dodges face-up-only targets!",
    },
    ProofCardEntry {
        card_id: 24299458,
        label: "Non-Targeting ('choose')",
        takeaway: "Chooses monsters after ';' at resolution — opponent responds blind and Target Immunity fails.",
    },
    ProofCardEntry {
        card_id: 12580477,
        label: "Non-Targeting (Board Clear)",
        takeaway: "No 'target' word and no ';' — clears all opponent monsters at resolution, ignoring Target Immunity.",
    },
];

pub const MODULE1_LITMUS_PROOFS: [ProofCardEntry; 2] = [
    ProofCardEntry {
        card_id: 70095154,
        label: "NO : or ; → No Chain",
        takeaway: "Inherent Special Summon — drops directly onto the field without starting a Chain.",
    },
    ProofCardEntry {
        card_id: 62265044,
        label: "HAS : / ; → Starts a Chain",
        takeaway: "Already face-up on the field, Dragon Ravine's 'Once per turn: ... ;' effect starts a Chain your opponent can respond to.",
    },
];

pub const MODULE1_EFFECT_TYPES_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 77585513,
        label: "Continuous (No Chain)",
        takeaway: "Jinzo has no ':' or ';' — negates all Traps on the field immediately while face-up.",
    },
    ProofCardEntry {
        card_id: 48686504,
        label: "Ignition (Main Phase · Slow)",
        takeaway: "Lonefire Blossom activates manually during your open Main Phase to Tribute and summon a Plant.",
    },
    ProofCardEntry {
        card_id: 28985331,
        label: "Trigger (Event-Based · Slow)",
        takeaway: "Armageddon Knight has an optional ('You can') Trigger Effect on summon to send 1 DARK monster from your Deck to the GY.",
    },
    ProofCardEntry {
        card_id: 97268402,
        label: "Quick Effect (Fast · Chainable)",
        takeaway: "Effect Veiler explicitly prints '(Quick Effect)' — chains during your opponent's Main Phase.",
    },
];

pub const MODULE1_SYNTAX_PROOFS: [ProofCardEntry; 2] = [
    ProofCardEntry {
        card_id: 44362883,
        label: "Mentions Exact Name",
        takeaway: "Branded Fusion checks for Fusion Monsters that explicitly print \"Fallen of Albaz\" in their text box.",
    },
    ProofCardEntry {
        card_id: 25311006,
        label: "Activate 1 of These Effects;",
        takeaway: "Triple Tactics Talent uses a semicolon after Activate 1 of these effects; — locking your chosen ● option upfront before your opponent chains.",
    },
];

pub const MODULE2_PRIORITY_PROOFS: [ProofCardEntry; 3] = [
    ProofCardEntry {
        card_id: 27204311,
        label: "End of Main Phase Window",
        takeaway: "Nibiru can fire when the Turn Player passes priority to leave Main Phase 1 after 5+ summons.",
    },
    ProofCardEntry {
        card_id: 14087893,
        label: "Closed Response (Spell Speed 2)",
        takeaway: "Book of Moon activates as Chain Link 1 in the response window after a Normal/Inherent Summon or when the opponent passes priority to exit Main Phase.",
    },
    ProofCardEntry {
        card_id: 10045474,
        label: "Wait for Priority Pass",
        takeaway: "Infinite Impermanence cannot fire at the start of opponent's Main Phase 1 before the Turn Player acts or passes.",
    },
];

pub const MODULE3_SETUP_PROOFS: [ProofCardEntry; 2] = [
    ProofCardEntry {
        card_id: 33396948,
        label: "Alternate Win Condition",
        takeaway: "Exodia the Forbidden One wins the Duel immediately when all 5 pieces are in your hand.",
    },
    ProofCardEntry {
        card_id: 12580477,
        label: "Going 2nd Field Clear",
        takeaway: "Going 2nd draws a 6th card and gets the first Battle Phase—board clears like Raigeki sweep an opponent's established monsters before you attack.",
    },
];

pub const MODULE3_PLAYMAT_PROOFS: [ProofCardEntry; 2] = [
    ProofCardEntry {
        card_id: 10045474,
        label: "Vertical Column Negate",
        takeaway: "Set Infinite Impermanence negates all other Spell/Trap effects in its vertical column for the rest of the turn.",
    },
    ProofCardEntry {
        card_id: 62265044,
        label: "Independent Field Zone",
        takeaway: "Each player controls their own Field Zone; activating a new Field Spell sends the old one to GY by game mechanic.",
    },
];

pub const MODULE3_BATTLE_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 55410871,
        label: "Double Piercing",
        takeaway: "Blue-Eyes Chaos MAX Dragon inflicts double (ATK − DEF) damage when attacking a Defense Position monster.",
    },
    ProofCardEntry {
        card_id: 3717252,
        label: "FLIP in Damage Step",
        takeaway: "Shaddoll Beast flips face-up Before Damage Calculation and triggers its FLIP draw After Damage Calculation.",
    },
    ProofCardEntry {
        card_id: 15693423,
        label: "End of Battle Phase",
        takeaway: "Evenly Matched activates in the End Step of the Battle Phase to banish an opponent's board face-down.",
    },
    ProofCardEntry {
        card_id: 94192409,
        label: "Triggers Battle Replay",
        takeaway: "Compulsory Evacuation Device returning a defender to hand during the Battle Step changes monster count and triggers a Battle Replay.",
    },
];

pub const MODULE3_RITUAL_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 4810828,
        label: "Revivable Ritual",
        takeaway: "Sauravis pairs with Sprite's Blessing (exact Levels) and can be revived by Monster Reborn after a proper Ritual Summon.",
    },
    ProofCardEntry {
        card_id: 55410871,
        label: "Must be Ritual Summoned",
        takeaway: "Blue-Eyes Chaos MAX Dragon's 'Must be Ritual Summoned' text keeps it a 4000 ATK boss that Monster Reborn cannot bring back.",
    },
    ProofCardEntry {
        card_id: 52068432,
        label: "Family Ritual",
        takeaway: "Nekroz of Trishula is Ritual Summoned with any 'Nekroz' Ritual Spell, so one Spell family can summon several different Ritual Monsters.",
    },
    ProofCardEntry {
        card_id: 69815951,
        label: "Modern Ritual Boss",
        takeaway: "Drytron Meteonis Draconids is a Level 12 Ritual Monster—Ritual Summoning it is still a Special Summon that leaves your Normal Summon free.",
    },
];

pub const MODULE2_CHAIN_BLOCK_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 69248256,
        label: "Chain Link 1 Key Search",
        takeaway: "Swordsoul Grandmaster - Chixiao searches on Synchro Summon — put it at Chain Link 1 to shield it!",
    },
    ProofCardEntry {
        card_id: 93490856,
        label: "Chain Link 2 Shield Trigger",
        takeaway: "Swordsoul Strategist Longyuan triggers in the GY for 1200 damage at the same time — place it at Chain Link 2 so Ash Blossom cannot even activate!",
    },
    ProofCardEntry {
        card_id: 14558127,
        label: "Blocked ('When...')",
        takeaway: "Ash Blossom only responds to the immediately previous Chain Link (Chain Link 2) — cannot reach Chain Link 1!",
    },
    ProofCardEntry {
        card_id: 97268402,
        label: "Bypasses (Targets Field)",
        takeaway: "Effect Veiler targets Chixiao directly on the field as Chain Link 3, bypassing the Chain Block.",
    },
];

pub const MODULE2_FIZZLE_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 5318639,
        label: "Mystical Space Typhoon vs. Continuous",
        takeaway: "Mystical Space Typhoon destroys a Continuous/Field/Equip Spell before resolution so it resolves without effect.",
    },
    ProofCardEntry {
        card_id: 57103969,
        label: "Needs Field Presence",
        takeaway: "Fire Formation - Tenki must remain face-up on the field at resolution to search—and its once-per-turn 'activate' limit is still spent if destroyed.",
    },
    ProofCardEntry {
        card_id: 24224830,
        label: "Banish Lost Target",
        takeaway: "Called by the Grave banishes a GY target out of its zone before resolution, making GY revival targets resolve without effect.",
    },
    ProofCardEntry {
        card_id: 32807846,
        label: "Normal Spell Still Resolves",
        takeaway: "Reinforcement of the Army is a Normal Spell and does not need to stay on the field—destroying it with Mystical Space Typhoon still lets it search.",
    },
];

pub const MODULE2_TIMING_PROOFS: [ProofCardEntry; 3] = [
    ProofCardEntry {
        card_id: 40044918,
        label: "Optional 'When' — Chain Link 2 Risk",
        takeaway: "Elemental HERO Stratos's 'When this card is Normal or Special Summoned: You can...' misses timing if summoned at Chain Link 2 by Call of the Haunted because Chain Link 1 resolves afterward.",
    },
    ProofCardEntry {
        card_id: 46239604,
        label: "Optional 'When' — 'then' Risk",
        takeaway: "Dupe Frog's 'When this card is sent from the field to the GY: You can...' misses timing if destroyed by a 'then' effect.",
    },
    ProofCardEntry {
        card_id: 81510157,
        label: "One-After-Another ('then') Cause",
        takeaway: "Soul Taker destroys a monster, then opponent gains 1000 LP — gaining LP is the final event, causing optional 'When' GY triggers to miss.",
    },
];

// ============================================================================
// Module 02: Chains, Spell Speed & PSCT Conjunctions
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainCardRef {
    pub link_num: u8,
    pub spell_speed: &'static str,
    pub controller: &'static str,
    pub is_opponent: bool,
    pub card_id: u32,
    pub short_name: &'static str,
    pub role: &'static str,
    pub action_summary: &'static str,
    pub empty_prompt: &'static str,
}

pub const CHAIN_LIFO_CARDS: [ChainCardRef; 3] = [
    ChainCardRef {
        link_num: 1,
        spell_speed: "Slow",
        controller: "YOU",
        is_opponent: false,
        card_id: 32807846,
        short_name: "Reinforcement of the Army",
        role: "Normal Spell",
        action_summary: "Adds 1 Level 4 or lower Warrior from your Deck to hand",
        empty_prompt: "Chain Link 1 — Starts the Chain",
    },
    ChainCardRef {
        link_num: 2,
        spell_speed: "Fast",
        controller: "OPPONENT",
        is_opponent: true,
        card_id: 14558127,
        short_name: "Ash Blossom & Joyous Spring",
        role: "Quick Effect",
        action_summary:
            "Discarded to GY as cost (;) to negate Reinforcement of the Army's Deck search",
        empty_prompt: "Open Response Slot — Opponent can chain a Fast Effect",
    },
    ChainCardRef {
        link_num: 3,
        spell_speed: "Fastest",
        controller: "YOU",
        is_opponent: false,
        card_id: 40605147,
        short_name: "Solemn Strike",
        role: "Counter Trap",
        action_summary: "Pays 1500 LP (8000 → 6500) as cost (;) to negate Ash's activation",
        empty_prompt: "Open Response Slot — A Counter Trap can answer Link 2",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainPhaseKind {
    Build,
    Resolve,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainLifoStep {
    pub step_num: u8,
    pub phase: ChainPhaseKind,
    pub active_link: u8,
    pub cl2_negated: bool,
    pub scrubber_label: &'static str,
    pub scrubber_short: &'static str,
    pub headline: &'static str,
    pub detail: &'static str,
    pub ruling_callout: &'static str,
    pub lp_state: &'static str,
    pub lp_changed: bool,
    pub opp_gy_state: &'static str,
    pub rota_outcome: &'static str,
    pub chain_complete: bool,
}

pub const CHAIN_LIFO_STEPS: [ChainLifoStep; 6] = [
    ChainLifoStep {
        step_num: 1,
        phase: ChainPhaseKind::Build,
        active_link: 1,
        cl2_negated: false,
        scrubber_label: "Link 1 Spell",
        scrubber_short: "Link 1",
        headline: "Build Link 1 — You Activate Reinforcement of the Army",
        detail: "During your open Main Phase 1, you place Reinforcement of the Army on the field. The Chain starts at Chain Link 1 — Link 2 and Link 3 are still empty.",
        ruling_callout: "Reinforcement of the Army does not search yet! First your opponent gets a chance to respond with a fast effect.",
        lp_state: "8000",
        lp_changed: false,
        opp_gy_state: "In Opp. Hand",
        rota_outcome: "Pending Link 1",
        chain_complete: false,
    },
    ChainLifoStep {
        step_num: 2,
        phase: ChainPhaseKind::Build,
        active_link: 2,
        cl2_negated: false,
        scrubber_label: "Link 2 Ash",
        scrubber_short: "Link 2",
        headline: "Build Link 2 — Opponent Chains Ash Blossom (Fast Effect)",
        detail: "Opponent responds from their hand with Ash Blossom's Quick Effect, discarding it to the GY immediately as activation cost (;).",
        ruling_callout: "Because Ash Blossom is a fast effect, it can legally chain on top of a slow Normal Spell like Reinforcement of the Army.",
        lp_state: "8000",
        lp_changed: false,
        opp_gy_state: "Discarded to GY (cost)",
        rota_outcome: "Threatened by Link 2",
        chain_complete: false,
    },
    ChainLifoStep {
        step_num: 3,
        phase: ChainPhaseKind::Build,
        active_link: 3,
        cl2_negated: false,
        scrubber_label: "Link 3 Strike",
        scrubber_short: "Link 3",
        headline: "Build Link 3 — You Chain Solemn Strike (Counter Trap)",
        detail: "You flip Set Solemn Strike (a Counter Trap) and pay 1500 LP immediately as cost (8000 → 6500) to negate Ash Blossom's monster effect activation.",
        ruling_callout: "Counter Traps sit at the fastest speed — only another Counter Trap could legally become Chain Link 4.",
        lp_state: "6500 (−1500 cost)",
        lp_changed: true,
        opp_gy_state: "Discarded to GY (cost)",
        rota_outcome: "Pending Link 1",
        chain_complete: false,
    },
    ChainLifoStep {
        step_num: 4,
        phase: ChainPhaseKind::Resolve,
        active_link: 3,
        cl2_negated: true,
        scrubber_label: "Link 3 OK",
        scrubber_short: "Link 3",
        headline: "Resolve 1st (Link 3) — Solemn Strike Negates Ash",
        detail: "No one chains further, so the Chain locks shut and resolves backwards from the top down. Chain Link 3 resolves first and negates Ash Blossom's activation.",
        ruling_callout: "No new cards or effects can ever be activated in the middle of a resolving Chain.",
        lp_state: "6500 (−1500 cost)",
        lp_changed: true,
        opp_gy_state: "In GY (activation negated)",
        rota_outcome: "Protected — waits for Link 1",
        chain_complete: false,
    },
    ChainLifoStep {
        step_num: 5,
        phase: ChainPhaseKind::Resolve,
        active_link: 2,
        cl2_negated: true,
        scrubber_label: "Link 2 ✕",
        scrubber_short: "Link 2 ✕",
        headline: "Resolve 2nd (Link 2) — Ash Blossom Is Skipped",
        detail: "Resolution steps down to Chain Link 2. Because Link 3 negated Ash Blossom's activation, Link 2 is skipped with zero effect.",
        ruling_callout: "Opponent's Ash Blossom stays in the GY — costs paid before ';' are never refunded.",
        lp_state: "6500 (−1500 cost)",
        lp_changed: true,
        opp_gy_state: "Stays in GY (cost kept)",
        rota_outcome: "Up next — Link 1 resolves last",
        chain_complete: false,
    },
    ChainLifoStep {
        step_num: 6,
        phase: ChainPhaseKind::Resolve,
        active_link: 1,
        cl2_negated: true,
        scrubber_label: "Link 1 ✓",
        scrubber_short: "Link 1 ✓",
        headline: "Resolve Last (Link 1) — Warrior Search Succeeds",
        detail: "Finally Chain Link 1 resolves at the bottom of the stack: you add 1 Level 4 or lower Warrior monster from your Deck to your hand.",
        ruling_callout: "The Chain is now complete; only now can any Trigger Effects met during resolution start a brand-new Chain.",
        lp_state: "6500 (−1500 cost)",
        lp_changed: true,
        opp_gy_state: "Stays in GY (cost kept)",
        rota_outcome: "+1 Warrior added to Hand ✓",
        chain_complete: true,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpellSpeedTier {
    pub badge: &'static str,
    pub slug: &'static str,
    pub title: &'static str,
    pub members: &'static str,
    pub rule: &'static str,
    pub example_card_id: u32,
}

pub const SPELL_SPEED_TIERS: [SpellSpeedTier; 4] = [
    SpellSpeedTier {
        badge: "SPEED 3",
        slug: "ss3",
        title: "Spell Speed 3 (Fastest)",
        members: "Counter Trap Card activations only (↩ icon; GY effects are Spell Speed 2)",
        rule: "Answers Spell Speed 1, 2, or 3; only another Counter Trap Card can chain, and legal in the Damage Step.",
        example_card_id: 41420027,
    },
    SpellSpeedTier {
        badge: "SPEED 2",
        slug: "ss2",
        title: "Spell Speed 2 (Fast)",
        members: "Quick-Play Spell Cards · Trap Cards · Face-up Continuous Trap & Trap GY effects (including Counter Trap GY) · (Quick Effect) Monsters",
        rule: "Chains to Spell Speed 1 or 2 on either player's turn (never to Speed 3); Trap GY effects need no 1-turn Set wait.",
        example_card_id: 14558127,
    },
    SpellSpeedTier {
        badge: "SPEED 1",
        slug: "ss1",
        title: "Spell Speed 1 (Slow)",
        members: "Normal / Continuous / Equip / Field / Ritual Spells · Face-up Spell & Spell GY effects (including Quick-Play GY) · Ignition & Trigger Effects",
        rule: "Starts Chains on your Main Phase (or either turn for Trigger Effects); cannot manually chain to other cards.",
        example_card_id: 32807846,
    },
    SpellSpeedTier {
        badge: "NO CHAIN",
        slug: "none",
        title: "Continuous & Inherent",
        members: "Continuous Monster effects · Conditions · Inherent Special Summons",
        rule: "Applies immediately without starting a Chain; cannot be chained to.",
        example_card_id: 70095154,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConjunctionInfo {
    pub key: &'static str,
    pub phrase: &'static str,
    pub compiler_tag: &'static str,
    pub timeline: &'static str,
    pub causation: &'static str,
    pub if_a_fails: &'static str,
    pub missing_timing: bool,
    pub timing_verdict: &'static str,
    pub explanation: &'static str,
    pub example_card_id: u32,
    pub example_note: &'static str,
}

pub const PSCT_CONJUNCTIONS: [ConjunctionInfo; 5] = [
    ConjunctionInfo {
        key: "and-if-you-do",
        phrase: "and if you do",
        compiler_tag: "Same time · Needs A",
        timeline: "Same time",
        causation: "A required for B",
        if_a_fails: "No — B does not happen.",
        missing_timing: false,
        timing_verdict: "Safe — A & B happen at the same time.",
        explanation: "A must succeed for B to happen, and both are treated as happening at the exact same time.",
        example_card_id: 84815190,
        example_note: "Baronne de Fleur: negate the activation, and if you do, destroy that card.",
    },
    ConjunctionInfo {
        key: "then",
        phrase: "then",
        compiler_tag: "After A · Needs A",
        timeline: "One after another (B after A)",
        causation: "A required for B",
        if_a_fails: "No — B does not happen.",
        missing_timing: true,
        timing_verdict: "Timing Risk — optional 'When... you can' on A misses timing.",
        explanation: "A must succeed for B, and B happens after A — so B is the final event of the Chain Link.",
        example_card_id: 10045474,
        example_note: "Infinite Impermanence: negate the targeted monster, then (if Set) negate all other Spell/Trap effects in Impermanence's column.",
    },
    ConjunctionInfo {
        key: "also",
        phrase: "also",
        compiler_tag: "Same time · Either works",
        timeline: "Same time",
        causation: "Independent",
        if_a_fails: "Yes — still do B even if A fails.",
        missing_timing: false,
        timing_verdict: "Safe — A & B happen at the same time.",
        explanation: "Do as much as you can: A and B are independent and happen at the exact same time.",
        example_card_id: 24299458,
        example_note: "Forbidden Droplet: halve their ATK, also their effects are negated.",
    },
    ConjunctionInfo {
        key: "also-after-that",
        phrase: "also, after that",
        compiler_tag: "After A · Either works",
        timeline: "One after another (B after A)",
        causation: "Independent",
        if_a_fails: "Yes — still do B even if A fails.",
        missing_timing: true,
        timing_verdict: "Timing Risk — optional 'When... you can' on A misses timing.",
        explanation: "B still happens even if A fails, but B occurs after A so B is the last event.",
        example_card_id: 98645731,
        example_note: "Pot of Duality: add 1 excavated (revealed from the top of your Deck) card, also, after that, shuffle the rest back.",
    },
    ConjunctionInfo {
        key: "and",
        phrase: "and",
        compiler_tag: "Same time · Needs both",
        timeline: "Same time",
        causation: "Both A & B required",
        if_a_fails: "Neither happens — both must be possible.",
        missing_timing: false,
        timing_verdict: "Safe — A & B resolve at the same time.",
        explanation: "Both A and B must be possible to perform; if either cannot happen, you do neither.",
        example_card_id: 47222536,
        example_note: "Dark Magical Circle: reveal 1 matching card, and add it to your hand.",
    },
];

// ============================================================================
// Module 03: Board Zones, Turn Phases, Modern Summoning & Live Playthroughs
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurnPhaseEntry {
    pub code: &'static str,
    pub name: &'static str,
    pub timing_note: &'static str,
    pub summary: &'static str,
}

pub const TURN_PHASE_REFERENCE: [TurnPhaseEntry; 6] = [
    TurnPhaseEntry {
        code: "DP",
        name: "Draw Phase",
        timing_note: "No Turn 1 Draw",
        summary: "Turn player draws 1 card for turn (skipped by Going 1st). Fast effects may activate afterward.",
    },
    TurnPhaseEntry {
        code: "SP",
        name: "Standby Phase",
        timing_note: "Maintenance & Triggers",
        summary: "Resolve Standby triggers, delayed returns, and maintenance costs (recurring upkeep such as paying LP or detaching a material to keep a card on the field).",
    },
    TurnPhaseEntry {
        code: "MP1",
        name: "Main Phase 1",
        timing_note: "Primary Setup",
        summary: "Conduct Normal/Tribute/Flip/Special Summons, activate Spell Speed 1 effects, and Set Spells or Traps.",
    },
    TurnPhaseEntry {
        code: "BP",
        name: "Battle Phase",
        timing_note: "Skipped Turn 1",
        summary: "Optional phase to declare attacks and enter the Damage Step. Going 1st cannot enter Battle Phase.",
    },
    TurnPhaseEntry {
        code: "MP2",
        name: "Main Phase 2",
        timing_note: "Requires Battle Phase",
        summary: "Only available if you entered Battle Phase. Use it to build follow-up boards or Set defensive Spells or Traps.",
    },
    TurnPhaseEntry {
        code: "EP",
        name: "End Phase",
        timing_note: "Hand Limit: 6",
        summary: "Resolve End Phase triggers, let end-of-turn effects expire, and then discard down to 6 cards in hand.",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TemporalBadgeEntry {
    pub code: &'static str,
    pub label: &'static str,
    pub kind_slug: &'static str,
}

pub const TEMPORAL_BADGE_LEGEND: [TemporalBadgeEntry; 13] = [
    TemporalBadgeEntry {
        code: "DP",
        label: "Draw Phase",
        kind_slug: "phase",
    },
    TemporalBadgeEntry {
        code: "SP",
        label: "Standby Phase",
        kind_slug: "phase",
    },
    TemporalBadgeEntry {
        code: "MP1",
        label: "Main Phase 1",
        kind_slug: "phase",
    },
    TemporalBadgeEntry {
        code: "BP",
        label: "Battle Phase",
        kind_slug: "phase",
    },
    TemporalBadgeEntry {
        code: "DS",
        label: "Damage Step",
        kind_slug: "danger",
    },
    TemporalBadgeEntry {
        code: "MP2",
        label: "Main Phase 2",
        kind_slug: "phase",
    },
    TemporalBadgeEntry {
        code: "EP",
        label: "End Phase",
        kind_slug: "phase",
    },
    TemporalBadgeEntry {
        code: "EOT",
        label: "Until End of Turn",
        kind_slug: "expiry",
    },
    TemporalBadgeEntry {
        code: "NEXT EOT",
        label: "Until End of Next Turn",
        kind_slug: "expiry",
    },
    TemporalBadgeEntry {
        code: "2ND SP",
        label: "2nd Standby Phase",
        kind_slug: "expiry",
    },
    TemporalBadgeEntry {
        code: "⏱",
        label: "Delayed Trigger",
        kind_slug: "marker",
    },
    TemporalBadgeEntry {
        code: "⌛",
        label: "Duration Timer",
        kind_slug: "marker",
    },
    TemporalBadgeEntry {
        code: "↩",
        label: "Temporary Return",
        kind_slug: "marker",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SummoningMechanicEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub badge_label: &'static str,
    pub swatch_slug: Option<&'static str>,
    pub formula: &'static str,
    pub ruling_tip: &'static str,
    pub card_id: u32,
}

pub const SUMMONING_MECHANICS: [SummoningMechanicEntry; 4] = [
    SummoningMechanicEntry {
        id: "normal-tribute",
        name: "Normal & Tribute Summon",
        badge_label: "1/TURN · MAIN",
        swatch_slug: Some("effect"),
        formula: "Lv 1–4 free; Lv 5–6 = 1 Tribute; Lv 7+ = 2 Tributes",
        ruling_tip: "Uses your single Normal Summon or Set per turn; Tribute monsters are sent from field to GY.",
        card_id: 9748752,
    },
    SummoningMechanicEntry {
        id: "inherent-special",
        name: "Inherent Special Summon",
        badge_label: "UNLIMITED · FREE",
        swatch_slug: Some("effect"),
        formula: "Special Summons itself from hand without a Spell or Chain",
        ruling_tip: "Inherent Special Summons have no ':' or ';' and do not start a Chain—preserving your Normal Summon.",
        card_id: 32909498,
    },
    SummoningMechanicEntry {
        id: "flip",
        name: "Flip Summon",
        badge_label: "FLIP",
        swatch_slug: Some("effect"),
        formula: "Flip a face-down Defense monster to face-up Attack in your Main Phase",
        ruling_tip: "Fires 'FLIP:' Trigger Effects (cannot Flip Summon the turn it was Set).",
        card_id: 3717252,
    },
    SummoningMechanicEntry {
        id: "tokens",
        name: "Tokens",
        badge_label: "TOKEN",
        swatch_slug: None,
        formula: "Field-only Normal Monsters created by card effects",
        ruling_tip: "Treated as Normal Monsters and usable for Tributes. Vanish off-field; cannot be flipped face-down or banished face-down.",
        card_id: 27204311,
    },
];

pub const RITUAL_EXAMPLE_CARD_ID: u32 = ANATOMY_RITUAL_MONSTER_CARD_ID;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardSpotlightScenario {
    pub id: &'static str,
    pub tab_label: &'static str,
    pub concept_tag: &'static str,
    pub card_id: u32,
    pub initial_effect_index: usize,
    pub initial_stop_offset: usize,
    pub what_to_watch: &'static str,
}

pub const BOARD_SPOTLIGHT_SCENARIOS: [BoardSpotlightScenario; 6] = [
    BoardSpotlightScenario {
        id: "dump",
        tab_label: "1. Deck → GY Send",
        concept_tag: "DECK → GY",
        card_id: 81439173,
        initial_effect_index: 0,
        initial_stop_offset: 0,
        what_to_watch: "Watch the Sky Blue Deck-to-Graveyard arc — sending a chosen monster straight from Deck to GY at resolution.",
    },
    BoardSpotlightScenario {
        id: "spin",
        tab_label: "2. Cost + Return to Deck",
        concept_tag: "FIELD → DECK",
        card_id: 38342335,
        initial_effect_index: 0,
        initial_stop_offset: 0,
        what_to_watch: "Compare the Amber Discard Cost (;) and Target highlight against the Indigo return-to-Deck arc at resolution.",
    },
    BoardSpotlightScenario {
        id: "omni",
        tab_label: "3. Chain Negate + Destroy",
        concept_tag: "CHAIN LINK + DESTROY",
        card_id: 84815190,
        initial_effect_index: 1,
        initial_stop_offset: 0,
        what_to_watch: "Watch the center Chain Link negation + simultaneous destruction ('and if you do'), plus its Standby Phase return-and-revive effect.",
    },
    BoardSpotlightScenario {
        id: "wipe",
        tab_label: "4. Non-Target Wipe",
        concept_tag: "TRIBUTE + TOKEN",
        card_id: 27204311,
        initial_effect_index: 0,
        initial_stop_offset: 0,
        what_to_watch: "No semicolon! Nibiru Tributes all face-up monsters on the field by effect at resolution, summons itself, then gives the opponent a Token.",
    },
    BoardSpotlightScenario {
        id: "boomerang",
        tab_label: "5. Temporary Banish",
        concept_tag: "BANISH ↩ END PHASE",
        card_id: 29301450,
        initial_effect_index: 1,
        initial_stop_offset: 2,
        what_to_watch: "Temporary banish returning both cards at the End Phase after locking onto two targets at activation (;).",
    },
    BoardSpotlightScenario {
        id: "column",
        tab_label: "6. Column Lock",
        concept_tag: "COLUMN SPELL/TRAP NEGATE",
        card_id: 10045474,
        initial_effect_index: 0,
        initial_stop_offset: 2,
        what_to_watch: "Set Column Spell/Trap Negate: when activated after being Set, a vertical column beam negates all other Spell/Trap effects in that column for the rest of the turn.",
    },
];

/// Lesson 1.5 (Cost vs. Effect) inline live Duel Board scenarios — Module 01 zero-Link/Pendulum rule preserved.
pub const INLINE_BOARD_COST_VS_EFFECT: [BoardSpotlightScenario; 2] = [
    BoardSpotlightScenario {
        id: "inline-cost-send",
        tab_label: "1. Cost Send (One for One)",
        concept_tag: "COST SEND (;)",
        card_id: 2295440,
        initial_effect_index: 0,
        initial_stop_offset: 0,
        what_to_watch: "Amber Cost Send (;): sending 1 monster from Hand to the GY happens immediately at activation before the summon resolves.",
    },
    BoardSpotlightScenario {
        id: "inline-effect-send",
        tab_label: "2. Effect Send (Scheiren)",
        concept_tag: "EFFECT SEND",
        card_id: 572850,
        initial_effect_index: 0,
        initial_stop_offset: 0,
        what_to_watch: "Sky Blue Effect Send: sends from hand and sends the top 3 cards of your Deck to the Graveyard at resolution, triggering card-effect abilities.",
    },
];

/// Lesson 1.6 (Targeting vs. Non-Targeting) inline live Duel Board scenarios — Module 01 zero-Link/Pendulum rule preserved.
pub const INLINE_BOARD_TARGETING: [BoardSpotlightScenario; 2] = [
    BoardSpotlightScenario {
        id: "inline-targeting-mst",
        tab_label: "1. Targeting (Mystical Space Typhoon)",
        concept_tag: "TARGET BEFORE ;",
        card_id: 5318639,
        initial_effect_index: 0,
        initial_stop_offset: 0,
        what_to_watch:
            "Targeting (;): notice the lock-on target reticle placed before destruction resolves.",
    },
    BoardSpotlightScenario {
        id: "inline-nontarget-raigeki",
        tab_label: "2. Non-Targeting (Raigeki)",
        concept_tag: "NON-TARGETING",
        card_id: 12580477,
        initial_effect_index: 0,
        initial_stop_offset: 0,
        what_to_watch:
            "Non-Targeting: sweeps opponent monsters directly at resolution with no target reticle.",
    },
];

/// Lesson 4.4 (Xyz Overlay Materials) inline live Duel Board scenario.
pub const INLINE_BOARD_XYZ_OVERLAY: [BoardSpotlightScenario; 1] = [
    BoardSpotlightScenario {
        id: "inline-xyz-dingirsu",
        tab_label: "Dingirsu Overlay & Send",
        concept_tag: "XYZ ATTACH / SEND",
        card_id: 93854893,
        initial_effect_index: 2,
        initial_stop_offset: 1,
        what_to_watch: "Dingirsu's flexible resolution — attaching 1 banished Machine as Xyz Material (labeled OVL for Overlay) or choosing a non-targeting Send to GY.",
    },
];

/// Lesson 5.3 (Floodgates, Lingering Locks & Conditions) inline live Duel Board scenarios.
pub const INLINE_BOARD_FLOODGATES: [BoardSpotlightScenario; 2] = [
    BoardSpotlightScenario {
        id: "inline-floodgate-shifter",
        tab_label: "1. Lingering Redirect (Shifter)",
        concept_tag: "GY → BANISH STREAM",
        card_id: 91800273,
        initial_effect_index: 0,
        initial_stop_offset: 1,
        what_to_watch: "Lingering Redirect: after paying its Hand → GY send cost (;), Dimension Shifter opens a GY → Banished replacement stream lasting until the end of the next turn.",
    },
    BoardSpotlightScenario {
        id: "inline-lingering-nadir",
        tab_label: "2. Rest-of-Turn Lock (Nadir)",
        concept_tag: "EXTRA DECK LOCK",
        card_id: 1984618,
        initial_effect_index: 0,
        initial_stop_offset: 0,
        what_to_watch: "Rest-of-Turn Lock: sends from Extra Deck, searches, and locks Extra Deck summons only if the spell resolves.",
    },
];

/// Lesson 5.4 (Hand Traps & Counterplay) inline live Duel Board scenarios.
pub const INLINE_BOARD_HAND_TRAPS: [BoardSpotlightScenario; 2] = [
    BoardSpotlightScenario {
        id: "inline-ht-ash",
        tab_label: "1. Hand Trap Negate (Ash)",
        concept_tag: "HAND → LINK 2 NEGATE",
        card_id: 14558127,
        initial_effect_index: 0,
        initial_stop_offset: 1,
        what_to_watch: "Hand Trap Negate: discards itself from Hand to GY as cost (;), then negates the opponent's Chain Link while the FROM HAND badge stays lit.",
    },
    BoardSpotlightScenario {
        id: "inline-ht-nibiru",
        tab_label: "2. Board Wipe (Nibiru)",
        concept_tag: "TRIBUTE ALL + TOKEN",
        card_id: 27204311,
        initial_effect_index: 0,
        initial_stop_offset: 0,
        what_to_watch: "Hand Trap Board Wipe: Tributes all face-up monsters on the field from Hand, summons itself, then spawns an Opponent Token.",
    },
];

// ============================================================================
// Module 04: Extra Deck & Pendulum Mastery Proof Cards (4.1–4.6)
// ============================================================================

pub const MODULE4_ED_PROOFS: [ProofCardEntry; 3] = [
    ProofCardEntry {
        card_id: 1984618,
        label: "Direct Extra Deck Send",
        takeaway: "Nadir Servant sends an Extra Deck monster straight to GY — it was never properly summoned so it cannot be revived.",
    },
    ProofCardEntry {
        card_id: 11765832,
        label: "Extra Deck Send Payoff",
        takeaway: "Garura, Wings of Resonant Life draws 1 card when sent to GY, but because Nadir Servant did not properly Fusion Summon it, Monster Reborn cannot revive it afterward.",
    },
    ProofCardEntry {
        card_id: 83764718,
        label: "Revival Check",
        takeaway: "Monster Reborn can revive any Extra Deck monster only if it was properly summoned first.",
    },
];

pub const MODULE4_FUSION_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 24094653,
        label: "Standard Fusion",
        takeaway: "Polymerization sends materials from hand/field at resolution (counts as 'by a card effect' and allows face-down monsters).",
    },
    ProofCardEntry {
        card_id: 44362883,
        label: "Deck Fusion",
        takeaway: "Branded Fusion fuses materials straight from the Main Deck, trading an Extra Deck Fusion lock for card advantage.",
    },
    ProofCardEntry {
        card_id: 48130397,
        label: "Unrespondable Fusion",
        takeaway: "Super Polymerization fuses opponent's monsters off the board at Spell Speed 2 with zero response allowed!",
    },
    ProofCardEntry {
        card_id: 44146295,
        label: "Modern Fusion Boss",
        takeaway: "Mirrorjade the Iceblade Dragon pairs Non-Targeting Banish with an Extra Deck send cost and End Phase board wipe.",
    },
];

pub const MODULE4_SYNCHRO_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 84815190,
        label: "Lv 10 Synchro Boss",
        takeaway: "Baronne de Fleur (1 Tuner + 1+ non-Tuners = Lv 10) negates any card or effect once while face-up and swaps back to the Extra Deck to revive a monster.",
    },
    ProofCardEntry {
        card_id: 69248256,
        label: "Token Synchro",
        takeaway: "Swordsoul Grandmaster - Chixiao is routinely made using a Lv 4 Tuner Token spawned by Swordsoul of Mo Ye!",
    },
    ProofCardEntry {
        card_id: 50091196,
        label: "Quick Synchro",
        takeaway: "Formula Synchron draws on summon and Quick-Synchros during the opponent's Main Phase (watch out for Chain Link 2 timing!).",
    },
    ProofCardEntry {
        card_id: 22850702,
        label: "Flexible Tuner Rule",
        takeaway: "Chaos Angel bends standard Synchro rules by letting any LIGHT or DARK monster count as its Tuner!",
    },
];

pub const MODULE4_XYZ_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 93854893,
        label: "Rank 8 + 1-Card Overlay",
        takeaway: "Dingirsu overlays 2 Lv 8s or 1 Orcust Link, and detaches materials instead of destruction (materials are not on the field).",
    },
    ProofCardEntry {
        card_id: 90448279,
        label: "Post-Battle Overlay",
        takeaway: "Divine Arsenal AA-ZEUS stacks onto any Xyz Monster you control after an Xyz Monster battled this turn, then can detach 2 materials (Quick Effect) to send all other cards on the field to the GY.",
    },
    ProofCardEntry {
        card_id: 90590303,
        label: "Rank 4 Defense Lock",
        takeaway: "While in face-up Defense Position, Number 41: Bagooska changes all face-up monsters on the field to Defense Position and negates the activated effects of monsters that were in Defense Position when activated.",
    },
    ProofCardEntry {
        card_id: 55285840,
        label: "Effect Detach (No ';')",
        takeaway: "Time Thief Redoer detaches materials at resolution (no ';') — triggering 'sent to GY by a card effect' monsters.",
    },
];

pub const MODULE4_LINK_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 38342335,
        label: "Co-Link Deck Return",
        takeaway: "Knightmare Unicorn (Link-3) returns any card to the Deck and draws 1 extra card if Co-Linked with another Link.",
    },
    ProofCardEntry {
        card_id: 29301450,
        label: "Extra Zone Quick Disruption",
        takeaway: "S:P Little Knight (Link-2) rewards linking with an Extra Deck material and temporarily banishes 2 monsters until the End Phase.",
    },
    ProofCardEntry {
        card_id: 65741786,
        label: "Opponent-Turn Link",
        takeaway: "I:P Masquerena Quick-Links during the opponent's Main Phase and prevents the Link Monster it makes from being destroyed by your opponent's card effects!",
    },
    ProofCardEntry {
        card_id: 86066372,
        label: "Link-4 Finisher",
        takeaway: "Accesscode Talker climbs Link-2 + Link-2 (or Link-3 + 1) into high ATK and card destruction effects your opponent cannot chain to.",
    },
];

pub const MODULE4_PENDULUM_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 3611830,
        label: "Dual-Box Hybrid",
        takeaway: "Endymion uses its top P① box as a Scale-8 Spell in the Pendulum Zone and its bottom Monster box when summoned.",
    },
    ProofCardEntry {
        card_id: 24094258,
        label: "Downward Extra Zone Arrows",
        takeaway: "Heavymetalfoes Electrumite opens 2 Linked Monster Zones for Face-Up Extra Deck Pendulum Summons while destroying Scales to draw.",
    },
    ProofCardEntry {
        card_id: 22125101,
        label: "Pendulum Link Support",
        takeaway: "Beyond the Pendulum searches any missing Scale piece and points down-left / down-right to unlock 2 Extra Deck slots.",
    },
    ProofCardEntry {
        card_id: 76794549,
        label: "Face-Up Extra Deck Payoff",
        takeaway: "Astrograph Sorcerer triggers when your cards on field are destroyed — right as destroyed Pendulums hit Face-Up Extra Deck!",
    },
];

// ============================================================================
// Module 04: Removal Hierarchy Ladder, Protections/Floodgates & OPT Taxonomy
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemovalProofCard {
    pub rung: &'static str,
    pub slug: &'static str,
    pub label: &'static str,
    pub card_id: u32,
    pub note: &'static str,
}

pub const REMOVAL_PROOF_CARDS: [RemovalProofCard; 8] = [
    RemovalProofCard {
        rung: "RUNG 1",
        slug: "pop",
        label: "Destroy (Pop)",
        card_id: 84815190,
        note: "Blocked by destruction immunity and triggers 'if destroyed' effects.",
    },
    RemovalProofCard {
        rung: "RUNG 1",
        slug: "wipe",
        label: "Field Wipe (Pop All)",
        card_id: 73580471,
        note: "Non-targeting mass destruction — still stopped by destruction protection.",
    },
    RemovalProofCard {
        rung: "RUNG 2",
        slug: "send",
        label: "Send to GY (Non-Target)",
        card_id: 93854893,
        note: "Bypasses both Target Immunity and Destruction Immunity.",
    },
    RemovalProofCard {
        rung: "RUNG 3",
        slug: "bounce",
        label: "Bounce (to Hand)",
        card_id: 94192409,
        note: "Returns to Hand (or Extra Deck for Extra Deck monsters), dodging GY triggers.",
    },
    RemovalProofCard {
        rung: "RUNG 3",
        slug: "spin",
        label: "Spin (to Deck)",
        card_id: 38342335,
        note: "Shuffles into Main/Extra Deck — denies hand follow-up & GY recovery.",
    },
    RemovalProofCard {
        rung: "RUNG 4",
        slug: "banish",
        label: "Banish (Face-Up)",
        card_id: 29301450,
        note: "Removes from play entirely, denying GY triggers and most recovery.",
    },
    RemovalProofCard {
        rung: "RUNG 5",
        slug: "banish-fd",
        label: "Banish Face-Down",
        card_id: 32909498,
        note: "Hides name, type, and stats — almost impossible to recover or trigger.",
    },
    RemovalProofCard {
        rung: "RUNG 6",
        slug: "kaiju",
        label: "Tribute Removal (Kaiju)",
        card_id: 55063751,
        note:
            "Inherent summoning procedure — clears even 'Unaffected' boss monsters with no Chain!",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtectionFloodgateCard {
    pub id: &'static str,
    pub category: &'static str,
    pub title: &'static str,
    pub slug: &'static str,
    pub summary: &'static str,
    pub counterplay: &'static str,
    pub card_id: u32,
}

pub const PROTECTION_FLOODGATE_CARDS: [ProtectionFloodgateCard; 6] = [
    ProtectionFloodgateCard {
        id: "target-destruction",
        category: "PROTECTION",
        title: "Target & Destruction Immunity",
        slug: "target-destruction",
        summary: "Cannot be targeted or destroyed by your opponent's card effects.",
        counterplay: "Use non-targeting, non-destruction removal (Send, Bounce, Spin, Banish, or Kaiju Tribute) or non-targeting negation like Forbidden Droplet.",
        card_id: 55410871,
    },
    ProtectionFloodgateCard {
        id: "replacement",
        category: "PROTECTION",
        title: "Destruction Replacement",
        slug: "replacement",
        summary: "Detaches an Xyz Material instead of destruction without starting a Chain.",
        counterplay: "Use non-destruction removal (Send, Bounce, Spin, Banish) or negate its effects first.",
        card_id: 93854893,
    },
    ProtectionFloodgateCard {
        id: "towers",
        category: "PROTECTION",
        title: "Unaffected ('Towers')",
        slug: "towers",
        summary: "Immune to opponent's activated card effects while its condition holds.",
        counterplay: "Remove it with inherent Tribute summons (Kaijus), battle over it, or player-affecting rules like Evenly Matched or Herald of the Abyss.",
        card_id: 83827392,
    },
    ProtectionFloodgateCard {
        id: "skill-drain",
        category: "FLOODGATE",
        title: "Continuous Floodgate",
        slug: "floodgate",
        summary: "Negates face-up on-field monster effects at resolution while active.",
        counterplay: "Monsters can still activate & pay costs (;) — if they leave the field before resolution, they still resolve!",
        card_id: 82732705,
    },
    ProtectionFloodgateCard {
        id: "shifter",
        category: "FLOODGATE",
        title: "Lingering GY Redirect",
        slug: "lingering",
        summary: "Redirects every card sent to the GY to Banishment until the end of the next turn.",
        counterplay: "Even removing the monster won't lift it — you must negate its activation/effect or play around banishment.",
        card_id: 91800273,
    },
    ProtectionFloodgateCard {
        id: "condition-lock",
        category: "CONDITION",
        title: "Condition (Not an Effect)",
        slug: "condition",
        summary: "Printed rules like 'the turn you activate this card' or 'You can only control 1' are Conditions—not effects—so effect negation cannot stop them.",
        counterplay: "If Ash Blossom negates Branded Fusion's effect, you remain Fusion-locked; only negating its activation (Solemn Judgment) frees you.",
        card_id: 44362883,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandTrapRoleCard {
    pub id: &'static str,
    pub badge: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub when_to_fire: &'static str,
    pub examples: &'static [(&'static str, u32)],
}

pub const HANDTRAP_ROLE_CARDS: [HandTrapRoleCard; 4] = [
    HandTrapRoleCard {
        id: "ht-negates",
        badge: "MAIN DECK · 1-FOR-1 STAPLES",
        title: "Point-Blank Effect Negates",
        summary: "Consistent 1-for-1 staples that stop a key opening card or boss search on the Chain in almost any format.",
        when_to_fire: "Hold for your opponent's true choke point (e.g., Deck Fusion or Extra Deck search) instead of firing on the first low-priority bait starter.",
        examples: &[
            ("Ash Blossom & Joyous Spring", 14558127),
            ("Effect Veiler", 97268402),
            ("Infinite Impermanence", 10045474),
        ],
    },
    HandTrapRoleCard {
        id: "ht-lingering",
        badge: "META CALL · TURN-STOPPERS",
        title: "Lingering Turn-Stoppers",
        summary: "High-impact, format-dependent locks that apply for the rest of the turn (or next turn) to shut down entire combo engines at once.",
        when_to_fire: "Fire Dimension Shifter at the earliest legal window with an empty GY, or Droll & Lock Bird right after their first search or draw outside the Draw Phase.",
        examples: &[
            ("Dimension Shifter", 91800273),
            ("Droll & Lock Bird", 94145021),
        ],
    },
    HandTrapRoleCard {
        id: "ht-wipes",
        badge: "META CALL · WIPES & POPS",
        title: "Board Wipes & Field Pops",
        summary: "Punish over-extended combo boards by Tributing every face-up monster or destroying monsters and already face-up Continuous/Field Spells.",
        when_to_fire: "Drop Nibiru right before an opponent summons their monster negate (after 5+ summons), or Ghost Ogre monsters and already face-up Continuous/Field Spells like Dragon Ravine or Runick Fountain.",
        examples: &[
            ("Nibiru, the Primal Being", 27204311),
            ("Ghost Ogre & Snow Rabbit", 59438930),
        ],
    },
    HandTrapRoleCard {
        id: "ht-gy-banishers",
        badge: "META CALL · GY BANISHERS",
        title: "Graveyard Banishers",
        summary: "Meta-dependent disruption that banishes a targeted monster out of the Graveyard mid-Chain so revival or fusion triggers resolve without effect.",
        when_to_fire: "Chain directly to a Monster Reborn, fusion trigger, or GY self-revival to remove the target before Chain Link 1 resolves.",
        examples: &[
            ("D.D. Crow", 24508238),
            ("Bystial Magnamhut", 33854624),
        ],
    },
];

pub const MODULE5_HANDTRAP_COUNTER_PROOFS: [ProofCardEntry; 3] = [
    ProofCardEntry {
        card_id: 24224830,
        label: "Banish & Negate Hand Trap",
        takeaway: "Called by the Grave banishes a discarded monster Hand Trap from GY and negates its effect (and copies until end of next turn).",
    },
    ProofCardEntry {
        card_id: 65681983,
        label: "Mirror Counter",
        takeaway: "Crossout Designator banishes a matching copy from your own Deck to negate any Hand Trap—including Infinite Impermanence or Nibiru.",
    },
    ProofCardEntry {
        card_id: 25311006,
        label: "Punish Monster Hand Trap",
        takeaway: "Triple Tactics Talent turns an opponent's Main Phase monster Hand Trap into Draw 2, shuffling 1 card from their hand into the Deck, or taking control of a monster.",
    },
];

pub const MODULE5_OPT_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 48686504,
        label: "Soft Once Per Turn",
        takeaway: "Prints Once per turn without the card's name — so each copy or flipping face-down resets the limit.",
    },
    ProofCardEntry {
        card_id: 14558127,
        label: "Hard ('Only Use')",
        takeaway: "Names the card with only use once per turn — locked across every copy even if negated.",
    },
    ProofCardEntry {
        card_id: 25311006,
        label: "Hard ('Only Activate')",
        takeaway: "Names the card with only activate 1 per turn — caps activations across all copies (retryable only if activation is negated).",
    },
    ProofCardEntry {
        card_id: 25716180,
        label: "Once While Face-Up",
        takeaway: "Limits the effect to once while face-up on the field with no Hard once-per-turn cap — so flipping face-down or re-summoning resets it even in the same turn.",
    },
];

pub const MODULE5_ACTIVATION_EFFECT_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 41420027,
        label: "Negate Activation",
        takeaway: "Solemn Judgment erases the activation — lets Hard ('only activate') retry and works inside the Damage Step!",
    },
    ProofCardEntry {
        card_id: 14558127,
        label: "Negate Effect",
        takeaway: "Ash Blossom only negates resolution — locks both Hard ('only activate') and Hard ('only use'), and cannot fire in the Damage Step.",
    },
    ProofCardEntry {
        card_id: 25311006,
        label: "Hard ('Only Activate') Target",
        takeaway: "Retryable after Solemn Judgment negates its activation, but locked out for the turn if Ash Blossom negates its effect.",
    },
    ProofCardEntry {
        card_id: 57103969,
        label: "Field-Presence Split",
        takeaway: "If Fire Formation - Tenki's activation is negated, it never hits the field; if Ash negates its effect, it stays on field!",
    },
];

pub const MODULE5_SUMMON_NEGATE_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 41420027,
        label: "Negates Summons & Spell/Trap Cards",
        takeaway: "Solemn Judgment negates inherent summons directly or negates Spell/Trap Card activations (like Monster Reborn or Branded Fusion) on the Chain.",
    },
    ProofCardEntry {
        card_id: 40605147,
        label: "Inherent Summon / Monsters",
        takeaway: "Solemn Strike negates Special Summons outside a Chain and monster effects—cannot negate Spell Cards.",
    },
    ProofCardEntry {
        card_id: 84749824,
        label: "Stops Summon Effects",
        takeaway: "Solemn Warning negates inherent summons and Spell/Trap Card or monster effect activations that Special Summon (not already face-up/GY Spell/Trap effects).",
    },
    ProofCardEntry {
        card_id: 65741786,
        label: "Chain Link 1 vs. Chain Link 2+ Summon",
        takeaway: "I:P Masquerena at Chain Link 1 creates a Summon Negation Window after the Chain; at Chain Link 2+ it cannot be summon-negated.",
    },
];

pub const MODULE5_STATE_RESET_PROOFS: [ProofCardEntry; 4] = [
    ProofCardEntry {
        card_id: 44146295,
        label: "Face-Down Extra Deck Stops Trigger",
        takeaway: "Mirrorjade's End Phase wipe does not activate if returned face-down to the Extra Deck or banished face-down.",
    },
    ProofCardEntry {
        card_id: 94192409,
        label: "Bypasses 'Leaves Field'",
        takeaway: "Compulsory Evacuation Device returns an Extra Deck boss face-down to the Extra Deck without triggering it.",
    },
    ProofCardEntry {
        card_id: 24508238,
        label: "Banish Before It Triggers",
        takeaway: "D.D. Crow banishing a monster out of the GY before the new Chain builds stops its GY trigger from activating.",
    },
    ProofCardEntry {
        card_id: 3611830,
        label: "Counters Reset on Flip/Leave",
        takeaway: "Spell Counters on Endymion vanish if it leaves the field, flips face-down, or has its effects negated.",
    },
];

// ============================================================================
// Module 06: Searchable Interactive Yu-Gi-Oh! Glossary (140 Terms)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlossaryCategory {
    All,
    Removal,
    Advantage,
    Disruption,
    SummoningRoles,
    ZonesTimers,
}

impl GlossaryCategory {
    pub const ALL: [GlossaryCategory; 6] = [
        GlossaryCategory::All,
        GlossaryCategory::Removal,
        GlossaryCategory::Advantage,
        GlossaryCategory::Disruption,
        GlossaryCategory::SummoningRoles,
        GlossaryCategory::ZonesTimers,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            GlossaryCategory::All => "All Terms",
            GlossaryCategory::Removal => "Removal",
            GlossaryCategory::Advantage => "Advantage & Resources",
            GlossaryCategory::Disruption => "Disruption & Negation",
            GlossaryCategory::SummoningRoles => "Summoning & Roles",
            GlossaryCategory::ZonesTimers => "Zones & Timers",
        }
    }

    pub const fn css_slug(self) -> &'static str {
        match self {
            GlossaryCategory::All => "all",
            GlossaryCategory::Removal => "removal",
            GlossaryCategory::Advantage => "advantage",
            GlossaryCategory::Disruption => "disruption",
            GlossaryCategory::SummoningRoles => "summoning",
            GlossaryCategory::ZonesTimers => "zones",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlossaryTerm {
    pub id: &'static str,
    pub term: &'static str,
    pub aliases: &'static [&'static str],
    pub category: GlossaryCategory,
    pub visual_cue: &'static str,
    pub summary: &'static str,
    pub app_where: &'static str,
    pub example_card_id: Option<u32>,
    pub related_lesson: Option<(BootcampChapterKey, &'static str)>,
}

pub const GLOSSARY_TERMS: &[GlossaryTerm] = &[
    // --- Removal (13 terms) ---
    GlossaryTerm {
        id: "pop",
        term: "Pop",
        aliases: &["Destroy", "Pop 1", "Pop all"],
        category: GlossaryCategory::Removal,
        visual_cue: "FIELD ✕ → GY",
        summary: "Destroy a card on the field and send it to the Graveyard; stopped by destruction protection and triggers 'if destroyed' effects.",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(84815190),
        related_lesson: Some((BootcampChapterKey::Rulings, "removal-hierarchy")),
    },
    GlossaryTerm {
        id: "send-to-gy",
        term: "Send to GY (Non-Destruction)",
        aliases: &["Send", "Non-Destruction Removal", "Send to Graveyard"],
        category: GlossaryCategory::Removal,
        visual_cue: "FIELD → GY (NO POP)",
        summary: "Move a card to the Graveyard without destroying it, bypassing destruction immunity and dodging 'if destroyed' floating triggers.",
        app_where: "Rulings · Removal Ladder",
        example_card_id: Some(93854893),
        related_lesson: Some((BootcampChapterKey::Rulings, "removal-hierarchy")),
    },
    GlossaryTerm {
        id: "bounce",
        term: "Bounce",
        aliases: &["Return to Hand", "Compulse"],
        category: GlossaryCategory::Removal,
        visual_cue: "FIELD → HAND",
        summary: "Return a card from the field back to its owner's hand (or Extra Deck for Extra Deck monsters), bypassing destruction immunity and GY triggers.",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(94192409),
        related_lesson: Some((BootcampChapterKey::Rulings, "removal-hierarchy")),
    },
    GlossaryTerm {
        id: "spin",
        term: "Spin",
        aliases: &[
            "Shuffle into Deck",
            "Return to Deck",
            "Bottom-Deck",
            "Deck Spin",
            "Shuffle Back",
        ],
        category: GlossaryCategory::Removal,
        visual_cue: "FIELD → DECK",
        summary: "Return a card from the field, GY, or hand back into the Main or Extra Deck, denying both hand follow-up and Graveyard recovery.",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(38342335),
        related_lesson: Some((BootcampChapterKey::Rulings, "removal-hierarchy")),
    },
    GlossaryTerm {
        id: "banish",
        term: "Banish",
        aliases: &["Banishment", "Remove from Play", "RFG"],
        category: GlossaryCategory::Removal,
        visual_cue: "ANY → BANISH",
        summary: "Move a card to Banishment (face-up by default), keeping it out of the Graveyard loop and harder for most decks to recover.",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(29301450),
        related_lesson: Some((BootcampChapterKey::Rulings, "removal-hierarchy")),
    },
    GlossaryTerm {
        id: "banish-fd",
        term: "Banish FD",
        aliases: &["Face-Down Banish", "Banish (FD)"],
        category: GlossaryCategory::Removal,
        visual_cue: "ANY → BANISH [FD]",
        summary: "Banish a card face-down so its name, type, and stats become hidden; almost impossible to interact with or trigger.",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(32909498),
        related_lesson: Some((BootcampChapterKey::Rulings, "removal-hierarchy")),
    },
    GlossaryTerm {
        id: "temp-banish",
        term: "Temporary Banish",
        aliases: &["Temp. Banish", "Boomerang", "Banish until EP", "EOT ↩"],
        category: GlossaryCategory::Removal,
        visual_cue: "FIELD → BANISH ↩ END PHASE",
        summary: "Temporarily banish until End/Standby Phase; returning is not a Special Summon (no Special Summon triggers or locks; Links return to Main Monster Zone, or GY if full).",
        app_where: "Duel Board · Duration Badges",
        example_card_id: Some(29301450),
        related_lesson: Some((BootcampChapterKey::Rulings, "leaves-field-trigger-location")),
    },
    GlossaryTerm {
        id: "board-wipe",
        term: "Board Wipe",
        aliases: &["Field Wipe", "Nuke", "Pop all opp."],
        category: GlossaryCategory::Removal,
        visual_cue: "ALL FIELD ✕ → GY",
        summary: "Clear multiple cards or an entire side of the field at once without targeting individual monsters or backrow.",
        app_where: "Tactical Roles · Effect Recipes",
        example_card_id: Some(73580471),
        related_lesson: Some((BootcampChapterKey::Rulings, "removal-hierarchy")),
    },
    GlossaryTerm {
        id: "tribute-removal",
        term: "Tribute Removal",
        aliases: &["Kaiju", "Tribute opp. monster"],
        category: GlossaryCategory::Removal,
        visual_cue: "OPPONENT MONSTER → GY (TRIBUTE)",
        summary: "Tribute an opponent's monster as an inherent summoning procedure, clearing even 'Unaffected' boss monsters without starting a Chain.",
        app_where: "Tactical Roles · Duel Board",
        example_card_id: Some(55063751),
        related_lesson: Some((BootcampChapterKey::Rulings, "removal-hierarchy")),
    },
    GlossaryTerm {
        id: "control-take",
        term: "Control Take",
        aliases: &["Snatch", "Steal", "Change Control"],
        category: GlossaryCategory::Removal,
        visual_cue: "OPPONENT MONSTER → YOUR SIDE",
        summary: "Move an opponent's monster onto your side of the field, turning their threat into battle damage or Link/Synchro material.",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(25311006),
        related_lesson: Some((BootcampChapterKey::Rulings, "leaves-field-trigger-location")),
    },
    GlossaryTerm {
        id: "equip-removal",
        term: "Equip Removal",
        aliases: &["Absorb", "Equip opp. monster"],
        category: GlossaryCategory::Removal,
        visual_cue: "OPPONENT MONSTER → YOUR SPELL/TRAP",
        summary: "Absorb an opponent's monster into your Spell & Trap Zone as an Equip Spell, dodging destruction immunity and GY triggers.",
        app_where: "Removal · Equip Absorption",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Rulings, "removal-hierarchy")),
    },
    GlossaryTerm {
        id: "non-target-removal",
        term: "Non-Target vs. Target Removal",
        aliases: &["Targeting", "Choose at Resolution"],
        category: GlossaryCategory::Removal,
        visual_cue: "BEFORE ; vs AFTER ;",
        summary: "Modern cards only target if the word 'target' appears before ';' (plus Equip Spell activations). Choosing cards at resolution bypasses 'cannot be targeted' protections completely.",
        app_where: "Effect Breakdown · Ruling Callouts",
        example_card_id: Some(93854893),
        related_lesson: Some((BootcampChapterKey::Anatomy, "targeting-vs-nontargeting")),
    },
    GlossaryTerm {
        id: "place-in-st",
        term: "Place in S/T",
        aliases: &["Push to Backrow", "Crystalize", "Place in Pend. Zone"],
        category: GlossaryCategory::Removal,
        visual_cue: "MONSTER ZONE → SPELL/TRAP ZONE",
        summary: "Place a monster face-up in a Spell & Trap Zone as a Continuous Spell (or Pendulum Monster in a Pendulum Zone as a Spell Card), clearing Monster Zones.",
        app_where: "Rulings · Removal Ladder",
        example_card_id: Some(48452496),
        related_lesson: Some((BootcampChapterKey::Rulings, "removal-hierarchy")),
    },
    // --- Advantage & Resources (12 terms) ---
    GlossaryTerm {
        id: "search",
        term: "Search",
        aliases: &["Tutor", "Add from Deck", "ROTA"],
        category: GlossaryCategory::Advantage,
        visual_cue: "DECK → HAND",
        summary: "Pick a specific matching card directly from your Main Deck and add it to your hand, boosting combo consistency.",
        app_where: "Tactical Roles · Effect Recipes",
        example_card_id: Some(32807846),
        related_lesson: Some((BootcampChapterKey::Chains, "chains-lifo")),
    },
    GlossaryTerm {
        id: "draw",
        term: "Draw",
        aliases: &["Draw Power", "Upstart", "Pot"],
        category: GlossaryCategory::Advantage,
        visual_cue: "TOP DECK → HAND",
        summary: "Add top Deck cards to your hand; counts as adding from Deck, so Ash Blossom negates draw effects and Droll & Lock Bird stops effect draws.",
        app_where: "Tactical Roles · Effect Recipes",
        example_card_id: Some(25311006),
        related_lesson: Some((BootcampChapterKey::Rulings, "hand-traps-counterplay")),
    },
    GlossaryTerm {
        id: "mill",
        term: "Mill",
        aliases: &["Top-Deck Send", "Mill 3"],
        category: GlossaryCategory::Advantage,
        visual_cue: "TOP DECK → GY",
        summary: "Send random cards from the top of the Deck directly to the Graveyard to fuel Graveyard-focused decks and triggers.",
        app_where: "Card Anatomy · Cost vs. Effect",
        example_card_id: Some(572850),
        related_lesson: Some((BootcampChapterKey::Anatomy, "cost-vs-effect")),
    },
    GlossaryTerm {
        id: "dump",
        term: "Dump",
        aliases: &["Deck Dump", "Foolish", "Send from Deck"],
        category: GlossaryCategory::Advantage,
        visual_cue: "CHOSEN DECK → GY",
        summary: "Send a specific chosen card from your Main Deck to the Graveyard—essentially searching directly into your second hand.",
        app_where: "Board & Phases · Live Board Lab",
        example_card_id: Some(81439173),
        related_lesson: Some((BootcampChapterKey::Board, "live-board-lab")),
    },
    GlossaryTerm {
        id: "ed-dump",
        term: "ED Dump",
        aliases: &["Dump ED", "Extra Deck Dump", "Send from Extra Deck"],
        category: GlossaryCategory::Advantage,
        visual_cue: "EXTRA DECK → GY",
        summary: "Send a monster straight from your Extra Deck to the Graveyard to fire 'if sent to the GY' effects without summoning it.",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(80532587),
        related_lesson: Some((BootcampChapterKey::Summoning, "extra-deck-rules")),
    },
    GlossaryTerm {
        id: "direct-st-set",
        term: "Direct S/T Set",
        aliases: &["Set from Deck", "Place from Deck"],
        category: GlossaryCategory::Advantage,
        visual_cue: "DECK → S/T [SET]",
        summary: "Set a Spell or Trap straight from the Deck onto the field, bypassing anti-search hand traps like Ash Blossom or Droll & Lock Bird.",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Anatomy, "spells-traps-icons")),
    },
    GlossaryTerm {
        id: "recover",
        term: "Recover",
        aliases: &["GY/Banish Recovery", "Recycle", "Add back", "Recursion"],
        category: GlossaryCategory::Advantage,
        visual_cue: "GY / BANISH → HAND",
        summary: "Add a previously spent card back from the Graveyard or Banishment into your hand to sustain grind games.",
        app_where: "Tactical Roles · Effect Recipes",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Board, "playmat-zones-columns")),
    },
    GlossaryTerm {
        id: "excavate",
        term: "Excavate",
        aliases: &["Reveal top cards", "Dig"],
        category: GlossaryCategory::Advantage,
        visual_cue: "TOP DECK 👁 → PICK",
        summary: "Reveal top Deck cards while they remain in the Deck (not drawing), though adding an excavated card to hand still meets Ash Blossom and Droll.",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(98645731),
        related_lesson: Some((BootcampChapterKey::Chains, "conjunctions-causation")),
    },
    GlossaryTerm {
        id: "stack-top",
        term: "Stack Top",
        aliases: &["Place on Top of Deck", "Keep Deck Order"],
        category: GlossaryCategory::Advantage,
        visual_cue: "CARD → TOP DECK",
        summary: "Place a card specifically on top of a Deck in a chosen order instead of shuffling, guaranteeing the next draw or excavation.",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(47222536),
        related_lesson: None,
    },
    GlossaryTerm {
        id: "counter-engine",
        term: "Counter Engine",
        aliases: &["Spell Counter", "Place Counter", "Remove Counter"],
        category: GlossaryCategory::Advantage,
        visual_cue: "+◆ / -◆ COUNTERS",
        summary: "Accumulate named counters (such as Spell Counters) on face-up cards as fuel to spend for negates, summons, or board wipes.",
        app_where: "Tactical Roles · Duel Board",
        example_card_id: Some(3611830),
        related_lesson: Some((BootcampChapterKey::Rulings, "leaves-field-trigger-location")),
    },
    GlossaryTerm {
        id: "card-advantage",
        term: "Card Advantage",
        aliases: &["+1", "-1", "Go Plus", "Trade"],
        category: GlossaryCategory::Advantage,
        visual_cue: "HAND + FIELD NET (+1 / 0 / -1)",
        summary: "Net count of playable cards gained or lost after an exchange; drawing 2 off 1 Spell is a '+1' in card advantage.",
        app_where: "Deckbuilding · Card Tips",
        example_card_id: Some(25311006),
        related_lesson: Some((BootcampChapterKey::Board, "duel-setup-win-conditions")),
    },
    GlossaryTerm {
        id: "floater",
        term: "Floater",
        aliases: &["Floating", "Float Effect", "Replaces Itself"],
        category: GlossaryCategory::Advantage,
        visual_cue: "LEAVES FIELD → TRIGGER",
        summary: "A card that searches, summons, or generates value when destroyed or sent to the GY, replacing itself unless bounced, spun, or banished face-down.",
        app_where: "Effect Breakdown · Removal Counterplay",
        example_card_id: Some(26202165),
        related_lesson: Some((BootcampChapterKey::Rulings, "removal-hierarchy")),
    },
    // --- Disruption & Negation (12 terms) ---
    GlossaryTerm {
        id: "omni-negate",
        term: "Omni-Negate",
        aliases: &["Omni", "Negate Anything", "Universal Negate"],
        category: GlossaryCategory::Disruption,
        visual_cue: "MON / SPELL / TRAP → ✕",
        summary: "A negation effect that can stop Monster effects, Spells, and Traps alike—covering all three major card types with one disruption.",
        app_where: "Rulings · Activation vs. Effect",
        example_card_id: Some(84815190),
        related_lesson: Some((BootcampChapterKey::Rulings, "activation-vs-effect")),
    },
    GlossaryTerm {
        id: "monster-negate",
        term: "Monster Negate",
        aliases: &["Veiler", "Imperm", "Negate Monster", "Column"],
        category: GlossaryCategory::Disruption,
        visual_cue: "MONSTER EFFECT → ✕",
        summary: "Disable a monster's effects (on field or on Chain), often doubling as column disruption when Set like Infinite Impermanence.",
        app_where: "Tactical Roles · Duel Board",
        example_card_id: Some(10045474),
        related_lesson: Some((BootcampChapterKey::Board, "live-board-lab")),
    },
    GlossaryTerm {
        id: "st-negate",
        term: "S/T Negate",
        aliases: &["Spell/Trap Negate", "Backrow Negate"],
        category: GlossaryCategory::Disruption,
        visual_cue: "SPELL / TRAP → ✕",
        summary: "Specifically negates Spell or Trap cards and effects, protecting your board from mass removal like Raigeki or Evenly Matched.",
        app_where: "Rulings · Activation vs. Effect",
        example_card_id: Some(3611830),
        related_lesson: Some((BootcampChapterKey::Rulings, "activation-vs-effect")),
    },
    GlossaryTerm {
        id: "negate-activation-vs-effect",
        term: "Card vs. Effect Activation & Negation",
        aliases: &[
            "Card Activation vs. Effect Activation",
            "Spell/Trap Card Activation",
            "Spell/Trap Effect Activation",
            "Negate Activation vs. Negate Effect",
            "Activation Negate",
            "Effect Negate",
        ],
        category: GlossaryCategory::Disruption,
        visual_cue: "CHAIN LINK ACTIVATION vs RESOLVE",
        summary: "Placing a Spell/Trap is Card Activation; GY/face-up effects are Effect Activation. Negating activation works in Damage Step & lets 'only activate' retry; negating effect locks both.",
        app_where: "Ruling Callouts · Effect Breakdown",
        example_card_id: Some(41420027),
        related_lesson: Some((BootcampChapterKey::Rulings, "activation-vs-effect")),
    },
    GlossaryTerm {
        id: "chain-block",
        term: "Chain Block",
        aliases: &["Chain Blocking", "Hide CL1", "Protect Trigger"],
        category: GlossaryCategory::Disruption,
        visual_cue: "LINK 1 CORE · LINK 2 SHIELD",
        summary: "Order simultaneous Trigger Effects so your key search is Chain Link 1 and a decoy is Chain Link 2, blocking 'when' responses like Ash Blossom.",
        app_where: "Chains & Timing · Trigger Ordering",
        example_card_id: Some(69248256),
        related_lesson: Some((BootcampChapterKey::Chains, "chain-blocking-segoc")),
    },
    GlossaryTerm {
        id: "segoc",
        term: "SEGOC",
        aliases: &[
            "Simultaneous Effects",
            "Simultaneous Effects Go On Chain",
            "Trigger Ordering",
        ],
        category: GlossaryCategory::Disruption,
        visual_cue: "REQUIRED → OPTIONAL · TURN PLAYER → OPPONENT",
        summary: "Official priority order when multiple Trigger Effects meet their condition at once: Turn Player Mandatory, Opponent Mandatory, Turn Player Optional, Opponent Optional.",
        app_where: "Chains & Timing · Trigger Ordering",
        example_card_id: Some(20001443),
        related_lesson: Some((BootcampChapterKey::Chains, "chain-blocking-segoc")),
    },
    GlossaryTerm {
        id: "hand-trap",
        term: "Hand Trap",
        aliases: &["HT", "Activate from Hand", "Quick Disruption"],
        category: GlossaryCategory::Disruption,
        visual_cue: "HAND → LINK 2 DISRUPT",
        summary: "A monster or Trap (Quick Effect, Trigger Effect, or Counter Trap) played straight from your hand to interrupt the opponent's combo on Turn 1.",
        app_where: "Tactical Roles · Card Breakdown",
        example_card_id: Some(14558127),
        related_lesson: Some((BootcampChapterKey::Rulings, "hand-traps-counterplay")),
    },
    GlossaryTerm {
        id: "fizzle",
        term: "Fizzle (Resolve Without Effect)",
        aliases: &[
            "Resolve Without Effect",
            "MST Negates",
            "Lost Target",
            "Whiff",
        ],
        category: GlossaryCategory::Disruption,
        visual_cue: "CHAIN LINK RESOLVES → NO EFFECT",
        summary: "Player slang for an effect that legally resolves without applying anything—such as a popped Continuous Spell or missing target—not negation.",
        app_where: "Chains & Timing · Ruling Callouts",
        example_card_id: Some(57103969),
        related_lesson: Some((
            BootcampChapterKey::Chains,
            "fizzling-resolving-without-effect",
        )),
    },
    GlossaryTerm {
        id: "hand-rip",
        term: "Hand Rip",
        aliases: &["Hand Loop", "Opp. Discards", "Snipe Hand"],
        category: GlossaryCategory::Disruption,
        visual_cue: "OPPONENT HAND → GY / DECK",
        summary: "Force your opponent to discard or shuffle a card from their hand before they ever get a chance to play it.",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(25311006),
        related_lesson: Some((BootcampChapterKey::Rulings, "hand-traps-counterplay")),
    },
    GlossaryTerm {
        id: "book-of-moon",
        term: "Book of Moon",
        aliases: &["Flip Face-Down", "Flip FD", "Book"],
        category: GlossaryCategory::Disruption,
        visual_cue: "FACE-UP → FACE-DOWN DEF",
        summary: "Flip a face-up monster face-down, shutting off continuous effects, clearing applied effect negations (Veiler/Impermanence/Droplet) and temporary stat changes, and blocking Synchro, Xyz, and Link plays.",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(14087893),
        related_lesson: Some((BootcampChapterKey::Rulings, "leaves-field-trigger-location")),
    },
    GlossaryTerm {
        id: "burn",
        term: "Burn",
        aliases: &["Effect Damage", "LP Burn", "Halve LP"],
        category: GlossaryCategory::Disruption,
        visual_cue: "EFFECT → -LP",
        summary: "Inflict direct Life Point damage via a card effect outside of battle, closing out low-LP games or time rounds.",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(37818794),
        related_lesson: Some((BootcampChapterKey::Board, "battle-phase-combat-replay")),
    },
    GlossaryTerm {
        id: "otk",
        term: "OTK",
        aliases: &["One-Turn Kill", "ATK Boost / OTK", "Lethal"],
        category: GlossaryCategory::Disruption,
        visual_cue: "8000 → 0 LP IN 1 TURN",
        summary: "Deal 8,000+ damage in a single Battle Phase (often via ATK boosts, multi-attacks, or board clears) to win immediately.",
        app_where: "Tactical Roles · Card Breakdown",
        example_card_id: Some(86066372),
        related_lesson: Some((BootcampChapterKey::Board, "battle-phase-combat-replay")),
    },
    GlossaryTerm {
        id: "piercing",
        term: "Piercing",
        aliases: &["Piercing Battle Damage", "Trample"],
        category: GlossaryCategory::Disruption,
        visual_cue: "ATK > DEF → DAMAGE",
        summary: "Inflict battle damage equal to the difference when your attacking monster's ATK exceeds a Defense Position monster's DEF.",
        app_where: "Effect Recipes · Card Breakdown",
        example_card_id: Some(55410871),
        related_lesson: Some((BootcampChapterKey::Board, "battle-phase-combat-replay")),
    },
    GlossaryTerm {
        id: "trigger-effect",
        term: "Trigger Effect",
        aliases: &["When / If Trigger", "On-Summon Effect", "GY Trigger"],
        category: GlossaryCategory::Disruption,
        visual_cue: "EVENT MET → SPELL SPEED 1",
        summary: "A Spell Speed 1 event-based effect (like on summon or hitting GY); mandatory triggers must activate, while optional 'You can' triggers let you choose.",
        app_where: "Chains & Timing · Simultaneous Triggers",
        example_card_id: Some(69248256),
        related_lesson: Some((BootcampChapterKey::Anatomy, "monster-effect-types")),
    },
    GlossaryTerm {
        id: "quick-effect",
        term: "Quick Effect",
        aliases: &["QE", "(Quick Effect)", "Fast Monster Effect"],
        category: GlossaryCategory::Disruption,
        visual_cue: "SPELL SPEED 2 · EITHER TURN",
        summary: "A fast Spell Speed 2 monster effect labeled '(Quick Effect)' that can chain to other effects during either player's turn.",
        app_where: "Effect Breakdown · Spell Speeds",
        example_card_id: Some(97268402),
        related_lesson: Some((BootcampChapterKey::Chains, "spell-speeds-damage-step")),
    },
    GlossaryTerm {
        id: "board-breaker",
        term: "Board Breaker",
        aliases: &["Going 2nd Card", "Board Wipe", "Dark Ruler"],
        category: GlossaryCategory::Disruption,
        visual_cue: "DISMANTLE OPP. BOARD",
        summary: "A high-impact Going 2nd card (such as Dark Ruler No More or Evenly Matched) built to dismantle an established opponent board.",
        app_where: "Rulings · Hand Traps & Breakers",
        example_card_id: Some(54693926),
        related_lesson: Some((BootcampChapterKey::Rulings, "hand-traps-counterplay")),
    },
    // --- Summoning & Board Roles (15 terms) ---
    GlossaryTerm {
        id: "ss-self",
        term: "SS / SS Self",
        aliases: &["Special Summon", "Extender"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "ANY → MONSTER / EXTRA ZONE",
        summary: "Special Summon a monster (or summon itself from hand/GY) without using your single Normal Summon for the turn.",
        app_where: "Tactical Roles · Effect Recipes",
        example_card_id: Some(32909498),
        related_lesson: Some((BootcampChapterKey::Board, "main-deck-summoning")),
    },
    GlossaryTerm {
        id: "inherent-summon",
        term: "Inherent Summon",
        aliases: &["No-Chain Summon", "Built-In Summon"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "NO : OR ; → NO CHAIN",
        summary: "A Special Summon condition written without ':' or ';' that hits the board immediately without starting a Chain.",
        app_where: "Effect Breakdown · Ruling Callouts",
        example_card_id: Some(32909498),
        related_lesson: Some((BootcampChapterKey::Anatomy, "chain-litmus-test")),
    },
    GlossaryTerm {
        id: "overlay",
        term: "Overlay",
        aliases: &["Xyz Material", "Detach", "Overlay Unit"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "STACK UNDER XYZ",
        summary: "Stack equal-Level monsters beneath an Xyz Monster as fuel; attached materials are not treated as on the field and do not trigger 'leaves the field'.",
        app_where: "Extra Deck · Xyz Rules",
        example_card_id: Some(93854893),
        related_lesson: Some((BootcampChapterKey::Summoning, "xyz-overlay-materials")),
    },
    GlossaryTerm {
        id: "link-climb",
        term: "Link Climb",
        aliases: &["Link Climbing", "Link Rating Math", "Ladder"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "LINK-2 + 1 → LINK-3",
        summary: "Use a lower-Rating Link Monster as either 1 material or materials equal to its own Link Rating to step up into higher-Rating Link bosses.",
        app_where: "Extra Deck · Link Summoning",
        example_card_id: Some(86066372),
        related_lesson: Some((BootcampChapterKey::Summoning, "link-emz-colinking")),
    },
    GlossaryTerm {
        id: "co-link",
        term: "Co-Link",
        aliases: &["Co-Linked", "Mutual Link Arrows", "Extra Link", "U-Link"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "ARROW ↔ ARROW",
        summary: "Two adjacent Link Monsters pointing arrows directly at each other (Knightmare Unicorn); a continuous Co-Linked chain connecting both Extra Monster Zones creates an Extra Link (U-Link).",
        app_where: "Extra Deck · Link Zones",
        example_card_id: Some(38342335),
        related_lesson: Some((BootcampChapterKey::Summoning, "link-emz-colinking")),
    },
    GlossaryTerm {
        id: "proper-summon",
        term: "Proper Summon / Nomi",
        aliases: &["Nomi", "Semi-Nomi", "Must First Be Summoned"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "PROPER SUMMON → CAN REVIVE",
        summary: "Extra Deck, Ritual, and Main Deck 'Must first be...' (Semi-Nomi) monsters need a proper summon before GY/Banishment revival; 'Must be...' (Nomi) cannot be revived normally.",
        app_where: "Extra Deck · Revival Rulings",
        example_card_id: Some(80532587),
        related_lesson: Some((BootcampChapterKey::Summoning, "extra-deck-rules")),
    },
    GlossaryTerm {
        id: "cheated-summon",
        term: "Cheated Summon",
        aliases: &["Improper Summon", "Cheated Out", "Not Properly Summoned"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "EXTRA DECK → FIELD (UNREVIVABLE)",
        summary: "Special Summoning an Extra Deck monster by a card effect that does not treat it as a proper summon—once it leaves, it cannot be revived.",
        app_where: "Extra Deck · Proper Summon Rule",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Summoning, "extra-deck-rules")),
    },
    GlossaryTerm {
        id: "recruit",
        term: "Recruit",
        aliases: &["Special Summon from Deck", "E-Tele", "Tutor to Field"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "DECK → FIELD (SPECIAL SUMMON)",
        summary: "Special Summon a monster straight out of the Main Deck onto the field—always vulnerable to Ash Blossom & Joyous Spring (which negates Special Summoning from the Deck).",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(10802915),
        related_lesson: Some((BootcampChapterKey::Board, "main-deck-summoning")),
    },
    GlossaryTerm {
        id: "reborn",
        term: "Reborn",
        aliases: &["GY/Banish Reborn", "Revive", "Monster Reborn"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "GY / BANISH → FIELD",
        summary: "Special Summon a monster back onto the field from the Graveyard or Banishment (Extra Deck bosses must be properly summoned first).",
        app_where: "Effect Recipes · Duel Board",
        example_card_id: Some(84815190),
        related_lesson: Some((BootcampChapterKey::Summoning, "extra-deck-rules")),
    },
    GlossaryTerm {
        id: "quick-ed-summon",
        term: "Quick Extra Deck Summon",
        aliases: &["Quick ED Summon", "Opp. Turn Synchro/Link", "Accel Synchro"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "OPPONENT TURN → EXTRA DECK SUMMON",
        summary: "Perform a Synchro, Link, or Fusion Summon during the opponent's turn to fire disruptive on-summon Trigger Effects.",
        app_where: "Tactical Roles · Effect Recipes",
        example_card_id: Some(50091196),
        related_lesson: Some((BootcampChapterKey::Summoning, "synchro-summoning")),
    },
    GlossaryTerm {
        id: "floodgate",
        term: "Floodgate",
        aliases: &["Continuous Lock", "Stun", "GY → Banish"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "ONGOING RESTRICTION",
        summary: "A continuous or lingering restriction (like Skill Drain or Dimension Shifter) that shuts down entire mechanics for both players.",
        app_where: "Tactical Roles · Duel Board Aura",
        example_card_id: Some(82732705),
        related_lesson: Some((BootcampChapterKey::Rulings, "floodgates-disruption")),
    },
    GlossaryTerm {
        id: "self-lock",
        term: "Self-Lock",
        aliases: &["Archetype Lock", "ED Summon Lock", "Drawback"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "YOU: RESTRICTED REST OF TURN",
        summary: "A balancing restriction limiting what you can summon or activate, such as Nadir Servant locking Extra Deck summons for the rest of the turn.",
        app_where: "Ruling Callouts · Card Breakdown",
        example_card_id: Some(1984618),
        related_lesson: Some((BootcampChapterKey::Rulings, "floodgates-disruption")),
    },
    GlossaryTerm {
        id: "unrespondable",
        term: "Unrespondable",
        aliases: &["Spell Speed 4", "Super Poly", "No Response"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "CHAIN LOCKED ✕",
        summary: "Text preventing your opponent from chaining cards or specific card types in response—popularly nicknamed 'Spell Speed 4'.",
        app_where: "Ruling Callouts · Effect Breakdown",
        example_card_id: Some(24299458),
        related_lesson: Some((BootcampChapterKey::Chains, "spell-speeds-damage-step")),
    },
    GlossaryTerm {
        id: "unaffected",
        term: "Unaffected",
        aliases: &["Towers", "Immune to Card Effects"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "EFFECTS BOUNCE OFF 🛡",
        summary: "A boss monster immune to opponent's card effects ('Towers'); still removable via inherent Kaiju tributes or high-ATK battle.",
        app_where: "Ruling Callouts · Duel Board Aura",
        example_card_id: Some(83827392),
        related_lesson: Some((BootcampChapterKey::Rulings, "boss-protections")),
    },
    GlossaryTerm {
        id: "destruction-replacement",
        term: "Destruction Replacement",
        aliases: &["Protect by Detach", "Instead of Destruction"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "DESTROY ✕ → ALT COST",
        summary: "A continuous effect that substitutes another action (like detaching an Xyz Material) instead of destruction without starting a Chain.",
        app_where: "Ruling Callouts · Effect Breakdown",
        example_card_id: Some(93854893),
        related_lesson: Some((BootcampChapterKey::Rulings, "boss-protections")),
    },
    GlossaryTerm {
        id: "staple",
        term: "Staple",
        aliases: &["Generic Tech", "Format Staple", "★ Staple"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "PLAYABLE IN MOST DECKS",
        summary: "A high-impact generic card (like Ash Blossom & Joyous Spring or Infinite Impermanence) that fits into almost any deck regardless of theme.",
        app_where: "Card Breakdown · Browse Filter",
        example_card_id: Some(14558127),
        related_lesson: Some((BootcampChapterKey::Anatomy, "reading-lab")),
    },
    GlossaryTerm {
        id: "ignition-effect",
        term: "Ignition Effect",
        aliases: &["Main Phase Effect", "Manual SS1 Monster Effect"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "YOUR MAIN PHASE · SPELL SPEED 1",
        summary: "An optional Spell Speed 1 monster effect you manually activate during your own open Main Phase to start a play.",
        app_where: "Chains & Timing · Spell Speeds",
        example_card_id: Some(32909498),
        related_lesson: Some((BootcampChapterKey::Anatomy, "monster-effect-types")),
    },
    GlossaryTerm {
        id: "starter",
        term: "Starter",
        aliases: &["1-Card Combo", "Opener", "Combo Starter"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "1 CARD → FULL COMBO",
        summary: "A key opening card that launches your deck's main combo by itself (often by searching or summoning an extra material).",
        app_where: "Deckbuilding · Tactical Roles",
        example_card_id: Some(20001443),
        related_lesson: Some((BootcampChapterKey::Rulings, "hand-traps-counterplay")),
    },
    GlossaryTerm {
        id: "extender",
        term: "Extender",
        aliases: &["Free Body", "Push Through Negate", "Combo Extender"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "EXTRA SUMMON → KEEP GOING",
        summary: "An in-turn combo piece that Special Summons itself or another monster to push past disruption and keep your current turn moving.",
        app_where: "Deckbuilding · Tactical Roles",
        example_card_id: Some(71278040),
        related_lesson: Some((BootcampChapterKey::Board, "turn-phases")),
    },
    GlossaryTerm {
        id: "archetype",
        term: "Archetype",
        aliases: &["Card Theme", "Quoted Name Family", "Archetype Name"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "\"SHARED NAME\" FAMILY",
        summary: "A family of cards sharing a quoted name theme (like \"Swordsoul\" or \"Sky Striker\") that search, summon, and support one another.",
        app_where: "Card Anatomy · Quoted Names & Bullets",
        example_card_id: Some(63166095),
        related_lesson: Some((BootcampChapterKey::Anatomy, "quoted-names-archetypes-bullets")),
    },
    GlossaryTerm {
        id: "tribute",
        term: "Tribute",
        aliases: &["Tribute Summon", "Tribute Cost", "Send Monster to GY"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "FIELD MONSTER → GY",
        summary: "Send a monster you control (or from your hand when a Ritual Spell or card effect specifies) to the Graveyard to Tribute Summon or pay a cost.",
        app_where: "Card Anatomy · Main Deck Summons",
        example_card_id: Some(9748752),
        related_lesson: Some((BootcampChapterKey::Anatomy, "reading-a-monster")),
    },
    // --- Zones, Abbreviations & Timers (9 terms) ---
    GlossaryTerm {
        id: "mmz-emz",
        term: "MMZ / EMZ",
        aliases: &["Main Monster Zone", "Extra Monster Zone", "Linked Zone"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "5 MMZ + 2 SHARED EMZ",
        summary: "Your 5 Main Monster Zones plus the 2 center Extra Monster Zones where Link Monsters and Face-Up Extra Deck Pendulums enter.",
        app_where: "Duel Board · Zone Map",
        example_card_id: Some(38342335),
        related_lesson: Some((BootcampChapterKey::Summoning, "link-emz-colinking")),
    },
    GlossaryTerm {
        id: "st-pendulum-zones",
        term: "S/T & Pendulum Zones",
        aliases: &["Backrow", "Spell/Trap Zone", "Pend. Zone", "Scales"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "5 SPELL/TRAP (LEFT/RIGHT = PENDULUM)",
        summary: "Your 5 backrow slots for Spells and Traps; the leftmost and rightmost slots double as Left and Right Pendulum Scale Zones.",
        app_where: "Duel Board · Zone Map",
        example_card_id: Some(3611830),
        related_lesson: Some((BootcampChapterKey::Board, "playmat-zones-columns")),
    },
    GlossaryTerm {
        id: "pendulum-scale",
        term: "Pendulum Scale",
        aliases: &["Scales", "Left/Right Scale", "Pendulum Box", "P①"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "L-SCALE < LV < R-SCALE",
        summary: "The numbered diamonds on a Pendulum Monster; setting two Scales lets you Pendulum Summon monsters whose Levels fall strictly between them.",
        app_where: "Extra Deck · Pendulum Zone",
        example_card_id: Some(3611830),
        related_lesson: Some((BootcampChapterKey::Summoning, "pendulum-scales-extra-deck")),
    },
    GlossaryTerm {
        id: "extra-deck",
        term: "ED",
        aliases: &["Extra Deck", "Face-Up ED", "Fus/Syn/Xyz/Lnk"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "MAX 15 · EXTRA DECK",
        summary: "Separate 0–15 card deck holding Fusion, Synchro, Xyz, and Link monsters—plus face-up Pendulum Monsters sent from the field instead of the GY.",
        app_where: "Duel Board · Card Breakdown",
        example_card_id: Some(84815190),
        related_lesson: Some((BootcampChapterKey::Summoning, "extra-deck-rules")),
    },
    GlossaryTerm {
        id: "gy-opponent-tags",
        term: "GY / OPP GY / OPP EXTRA",
        aliases: &["Graveyard", "Opponent Zones", "OPP BANISH", "OPP DECK", "OPP FIELD"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "GRAVEYARD & OPP. RIM",
        summary: "GY is your Graveyard; 'OPP ...' rim labels on the Duel Board mark opponent zones (OPP GY, OPP EXTRA, OPP BANISH, OPP DECK, OPP FIELD, OPP MONSTER ZONES).",
        app_where: "Duel Board Rim · Step Panel",
        example_card_id: Some(91800273),
        related_lesson: Some((BootcampChapterKey::Board, "live-board-lab")),
    },
    GlossaryTerm {
        id: "hopt-soft-opt",
        term: "HOPT / Soft OPT",
        aliases: &[
            "Hard Once Per Turn",
            "Soft Once Per Turn",
            "SOPT",
            "HOPT (Use)",
            "HOPT (Activate)",
            "Once While Face-Up",
            "Once Per Chain",
            "Once Per Duel",
            "1/Chain",
            "1/Duel",
        ],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "ALL COPIES vs PER COPY",
        summary: "Soft OPT resets per copy/flip; Hard OPT names the card across all copies—watch 'each effect' (both usable) vs. '1 effect, once that turn' (pick one).",
        app_where: "Effect Breakdown · Ruling Callouts",
        example_card_id: Some(25311006),
        related_lesson: Some((BootcampChapterKey::Rulings, "opt-rules")),
    },
    GlossaryTerm {
        id: "turn-phases-shorthand",
        term: "DP / SP / MP1 / BP / DS / MP2 / EP",
        aliases: &[
            "Turn Phases",
            "Damage Step",
            "Battle Phase",
            "Standby Phase",
        ],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "DP→SP→MP1→BP(DS)→MP2→EP",
        summary: "Shorthands for the 6 turn phases plus Damage Step (DS), where activations are restricted to Counter Traps, activation negates, ATK/DEF modifiers, and mandatory or Damage Step triggers.",
        app_where: "Duel Board · Effect Recipes",
        example_card_id: Some(41420027),
        related_lesson: Some((BootcampChapterKey::Board, "turn-phases")),
    },
    GlossaryTerm {
        id: "eot-expiry",
        term: "EOT / NEXT EOT",
        aliases: &["End of Turn", "End of Next Turn", "Duration Timer", "⌛"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "TURN-END TIMER TAG",
        summary: "Turn-end timer shorthands showing how long a buff, lock, or floodgate lasts—until End of Turn (EOT) or End of Next Turn (NEXT EOT).",
        app_where: "Duel Board · Duration Badges",
        example_card_id: Some(91800273),
        related_lesson: Some((BootcampChapterKey::Board, "turn-phases")),
    },
    GlossaryTerm {
        id: "face-down-fd",
        term: "FD",
        aliases: &["Face-Down", "Set", "Hidden Information"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "HIDDEN · NO EFFECTS",
        summary: "Face-Down status for Set monsters, backrow, or banished cards; face-down monsters have no active continuous effects and hidden stats.",
        app_where: "Duel Board · Effect Recipes",
        example_card_id: Some(14087893),
        related_lesson: Some((BootcampChapterKey::Rulings, "leaves-field-trigger-location")),
    },
    // --- Foundational Rules & Mechanics Terms (19 terms) ---
    GlossaryTerm {
        id: "priority",
        term: "Priority (Turn Player Priority)",
        aliases: &["Turn Player Priority", "Pass Priority", "First Action"],
        category: GlossaryCategory::Disruption,
        visual_cue: "TURN PLAYER ACTS FIRST",
        summary: "The Turn Player's right to act first in an Open Game State or respond first after non-Chain actions before the opponent may fire Fast Effects.",
        app_where: "Chains & Timing · Fast Effects",
        example_card_id: Some(27204311),
        related_lesson: Some((BootcampChapterKey::Chains, "priority-fast-effect-timing")),
    },
    GlossaryTerm {
        id: "open-closed-game-state",
        term: "Open / Closed Game State",
        aliases: &["Open Game State", "Closed Game State", "Response Window"],
        category: GlossaryCategory::Disruption,
        visual_cue: "OPEN (SPEED 1) vs. CLOSED (SPEED 2+)",
        summary: "Open Game State lets the Turn Player act with Spell Speed 1; Closed Game State checks Triggers and Fast Effects after any action or Chain.",
        app_where: "Chains & Timing · Priority Loop",
        example_card_id: Some(14087893),
        related_lesson: Some((BootcampChapterKey::Chains, "priority-fast-effect-timing")),
    },
    GlossaryTerm {
        id: "chain-link",
        term: "Chain / Chain Link (CL)",
        aliases: &["CL1", "CL2", "CL3", "LIFO", "Chain Stack"],
        category: GlossaryCategory::Disruption,
        visual_cue: "BUILD UP ↑ · RESOLVE DOWN ↓",
        summary: "Stack of activated cards (CL1, CL2, CL3...) that builds upward and resolves backward (Last-In, First-Out) with no new cards added mid-resolution.",
        app_where: "Chains & Timing · Chain Simulator",
        example_card_id: Some(5318639),
        related_lesson: Some((BootcampChapterKey::Chains, "chains-lifo")),
    },
    GlossaryTerm {
        id: "spell-speed",
        term: "Spell Speed (SS1 / SS2 / SS3)",
        aliases: &["SS1", "SS2", "SS3", "Fast Effect", "Counter Trap Speed"],
        category: GlossaryCategory::Disruption,
        visual_cue: "SS1 < SS2 < SS3",
        summary: "Response speed: SS1 (Spells, Spell GY/face-up effects, Ignition, Trigger) starts Chains; SS2 (Quick-Play/Trap Cards, Trap GY/face-up effects, Quick Effects) chains; SS3 Counter Trap Cards beat all.",
        app_where: "Chains & Timing · Speed Ladder",
        example_card_id: Some(41420027),
        related_lesson: Some((BootcampChapterKey::Chains, "spell-speeds-damage-step")),
    },
    GlossaryTerm {
        id: "activation-cost",
        term: "Cost (Activation Cost)",
        aliases: &["Cost Before Semicolon", "Pay Cost", "Cost Send"],
        category: GlossaryCategory::Advantage,
        visual_cue: "BEFORE ; · PAID UPFRONT",
        summary: "Actions printed before the semicolon (;) paid immediately on activation; costs stay paid if negated and do not count as 'by a card effect'.",
        app_where: "Card Anatomy · Effect Breakdown",
        example_card_id: Some(35261759),
        related_lesson: Some((BootcampChapterKey::Anatomy, "cost-target-semicolon")),
    },
    GlossaryTerm {
        id: "continuous-effect",
        term: "Continuous Effect",
        aliases: &["Passive Effect", "No Chain Monster Effect"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "NO : OR ; · ALWAYS ON",
        summary: "A monster, Spell, or Trap effect with no colon or semicolon that starts no Chain and applies immediately while face-up on the field.",
        app_where: "Card Anatomy · Monster Effect Types",
        example_card_id: Some(77585513),
        related_lesson: Some((BootcampChapterKey::Anatomy, "monster-effect-types")),
    },
    GlossaryTerm {
        id: "lingering-effect",
        term: "Lingering Effect",
        aliases: &["Lingering Lock", "Post-Resolution Lock"],
        category: GlossaryCategory::Disruption,
        visual_cue: "RESOLVES → PERSISTS",
        summary: "An effect applied at resolution that persists for its stated duration even if the source card leaves the field or is later negated.",
        app_where: "Rulings · Floodgates & Conditions",
        example_card_id: Some(91800273),
        related_lesson: Some((BootcampChapterKey::Rulings, "floodgates-disruption")),
    },
    GlossaryTerm {
        id: "condition-rule",
        term: "Condition",
        aliases: &["Summoning Condition", "Activation Restriction", "Not an Effect"],
        category: GlossaryCategory::Disruption,
        visual_cue: "RULE · CANNOT BE NEGATED",
        summary: "A built-in rule or activation restriction—not an effect—so effect negation cannot turn it off (distinct from Activation Condition ':').",
        app_where: "Rulings · Floodgates & Conditions",
        example_card_id: Some(98645731),
        related_lesson: Some((BootcampChapterKey::Rulings, "floodgates-disruption")),
    },
    GlossaryTerm {
        id: "token",
        term: "Token",
        aliases: &["Monster Token", "Primal Being Token"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "NORMAL MONSTER · VANISHES",
        summary: "A Normal Monster created by a card effect; usable for Tribute, Fusion, Synchro, and matching Link summons, but vanishes off-field and cannot overlay.",
        app_where: "Board & Phases · Main Deck Summons",
        example_card_id: Some(27204311),
        related_lesson: Some((BootcampChapterKey::Board, "main-deck-summoning")),
    },
    GlossaryTerm {
        id: "missing-the-timing",
        term: "Missing the Timing",
        aliases: &["Miss Timing", "Optional When", "Last Event Rule"],
        category: GlossaryCategory::Disruption,
        visual_cue: "OPTIONAL 'WHEN' BLOCKED",
        summary: "When an optional 'When... : You can' Trigger Effect cannot activate because another event happened after its trigger (via 'then' or Chain Link 2+ resolution).",
        app_where: "Chains & Timing · Conjunctions",
        example_card_id: Some(73580471),
        related_lesson: Some((BootcampChapterKey::Chains, "conjunctions-missing-timing")),
    },
    GlossaryTerm {
        id: "mandatory-vs-optional",
        term: "Mandatory vs. Optional",
        aliases: &["Mandatory Effect", "Optional Effect", "You Can"],
        category: GlossaryCategory::Disruption,
        visual_cue: "NO 'YOU CAN' = MANDATORY",
        summary: "Effects printing 'You can' are optional; omitting 'You can' makes them mandatory—stacking first in simultaneous triggers, working in Damage Step, and never missing timing.",
        app_where: "Card Anatomy · Simultaneous Triggers",
        example_card_id: Some(26202165),
        related_lesson: Some((BootcampChapterKey::Anatomy, "monster-effect-types")),
    },
    GlossaryTerm {
        id: "battle-replay",
        term: "Battle Replay",
        aliases: &["Replay", "Re-select Attack Target"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "BATTLE STEP → RE-PICK",
        summary: "Occurs when the opponent's available attack targets change during the Battle Step (monster enters/leaves/replaces or target rules shift), letting you re-pick or stop (spending that attack).",
        app_where: "Board & Phases · Battle Phase",
        example_card_id: Some(94192409),
        related_lesson: Some((BootcampChapterKey::Board, "battle-phase-combat-replay")),
    },
    GlossaryTerm {
        id: "direct-attack",
        term: "Direct Attack",
        aliases: &["Attack Directly", "Open Board Attack"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "0 OPP. MONSTERS → FULL ATK",
        summary: "Attacking your opponent's Life Points directly for full ATK when they control no monsters (or when a monster's effect explicitly allows direct attacks).",
        app_where: "Board & Phases · Battle Phase",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Board, "battle-phase-combat-replay")),
    },
    GlossaryTerm {
        id: "flip-summon-effect",
        term: "Flip Summon / Flip Effect",
        aliases: &["FLIP:", "Manual Flip", "Flip Monster"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "FACE-DOWN DEF → FACE-UP ATK",
        summary: "Manually flipping a previously Set monster to face-up Attack Position in Main Phase; 'FLIP:' effects trigger both on Flip Summon and when attacked face-down.",
        app_where: "Board & Phases · Battle & Summons",
        example_card_id: Some(3717252),
        related_lesson: Some((BootcampChapterKey::Board, "main-deck-summoning")),
    },
    GlossaryTerm {
        id: "public-private-knowledge",
        term: "Public / Private Knowledge",
        aliases: &["Public Knowledge", "Private Knowledge", "FD Banish Inspection"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "OPEN ZONES vs. HIDDEN",
        summary: "Public zones (GY, face-up Banish/field, card counts, LP) can be checked anytime; Hand, Deck order, Set cards, and face-down banished cards stay hidden.",
        app_where: "Board & Phases · Playmat Zones",
        example_card_id: Some(35261759),
        related_lesson: Some((BootcampChapterKey::Board, "playmat-zones-columns")),
    },
    GlossaryTerm {
        id: "tuner",
        term: "Tuner",
        aliases: &["Tuner Monster", "Synchro Tuner"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "TUNER + NON-TUNER = SYNCHRO",
        summary: "A Monster sub-type whose Level combines with face-up Non-Tuner monster(s) on the field to exactly match and Synchro Summon a Synchro Monster.",
        app_where: "Extra Deck · Synchro Levels",
        example_card_id: Some(50091196),
        related_lesson: Some((BootcampChapterKey::Summoning, "synchro-summoning")),
    },
    GlossaryTerm {
        id: "side-deck",
        term: "Side Deck",
        aliases: &["Siding", "Best-of-3 Swaps", "Sideboard"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "0–15 · 1-FOR-1 SWAPS",
        summary: "Up to 15 extra cards used for exact 1-for-1 swaps between Games 1–3 of a Best-of-3 Match to adapt to your opponent's strategy.",
        app_where: "Board & Phases · Duel Setup",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Board, "duel-setup-win-conditions")),
    },
    GlossaryTerm {
        id: "deck-out",
        term: "Deck Out",
        aliases: &["Mill Out", "0 Cards in Deck"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "NOT ENOUGH CARDS TO DRAW = LOSS",
        summary: "A win condition triggered when a player is required to draw (for turn or by effect) without enough cards left in their Main Deck to complete the draw.",
        app_where: "Board & Phases · Win Conditions",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Board, "duel-setup-win-conditions")),
    },
    GlossaryTerm {
        id: "equip-card",
        term: "Equip Card",
        aliases: &["Equip Spell", "Equipped Monster", "Game Mechanic Destroy"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "ATTACHED IN SPELL/TRAP ZONE",
        summary: "An Equip Spell (or monster equipped to the Spell/Trap Zone) attached to 1 monster; automatically destroyed by game mechanic if that monster leaves or flips face-down.",
        app_where: "Rulings · Zone & Flip Rules",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Rulings, "leaves-field-trigger-location")),
    },
    // --- Competitive & Player-Community Terms (10 terms) ---
    GlossaryTerm {
        id: "brick",
        term: "Brick",
        aliases: &["Dead Hand", "Bricked", "Unplayable Opener"],
        category: GlossaryCategory::Advantage,
        visual_cue: "NO PLAYABLE STARTER IN HAND",
        summary: "An unplayable opening hand or card stuck in hand with no playable starters, leaving you unable to start your deck's main combo.",
        app_where: "Board & Phases · Duel Setup",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Board, "duel-setup-win-conditions")),
    },
    GlossaryTerm {
        id: "garnet",
        term: "Garnet",
        aliases: &["Soft Garnet", "Hard Garnet", "Keep in Deck"],
        category: GlossaryCategory::Advantage,
        visual_cue: "MUST STAY IN DECK",
        summary: "A combo piece your deck needs to stay inside the Main Deck so an engine card can summon or send it—drawing it hurts the line.",
        app_where: "Deckbuilding · Combo Pieces",
        example_card_id: Some(91731841),
        related_lesson: None,
    },
    GlossaryTerm {
        id: "engine-non-engine",
        term: "Engine / Non-Engine",
        aliases: &["Engine", "Non-Engine", "Tech Slots", "Flex Spots"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "CORE COMBO vs. STAPLES",
        summary: "Engine cards run your deck's core archetype combo; Non-Engine slots hold generic Hand Traps, Board Breakers, and utility staples.",
        app_where: "Rulings · Hand Traps",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Rulings, "hand-traps-counterplay")),
    },
    GlossaryTerm {
        id: "endboard",
        term: "Endboard",
        aliases: &["End-Board", "Turn 1 Board", "Final Board"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "TURN 1 FINISH STATE",
        summary: "The final arrangement of monsters, negates, floodgates, and Set backrow your deck aims to finish on at the end of Turn 1.",
        app_where: "Rulings · Hand Traps",
        example_card_id: Some(84815190),
        related_lesson: Some((BootcampChapterKey::Rulings, "hand-traps-counterplay")),
    },
    GlossaryTerm {
        id: "follow-up-crackback",
        term: "Follow-Up / Crackback",
        aliases: &["Follow-Up", "Crackback", "Turn 3 Recovery"],
        category: GlossaryCategory::Advantage,
        visual_cue: "NEXT-TURN REBUILD",
        summary: "Cards saved in hand, GY, or Banishment to rebuild and counter-attack on your next turn after surviving your opponent's push.",
        app_where: "Deckbuilding · Grind Game",
        example_card_id: None,
        related_lesson: None,
    },
    GlossaryTerm {
        id: "going-first-second",
        term: "Going First / Going Second",
        aliases: &["Blind Second", "Go 1st", "Go 2nd", "Turn Order"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "5 CARDS (1ST) vs. 6 + BATTLE PHASE (2ND)",
        summary: "Going 1st builds a board with 5 cards (skipping Draw and Battle); Going 2nd draws a 6th card and gets the first Battle Phase.",
        app_where: "Board & Phases · Duel Setup",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Board, "duel-setup-win-conditions")),
    },
    GlossaryTerm {
        id: "choke-point",
        term: "Choke Point",
        aliases: &["Bottleneck", "Key Negate Target"],
        category: GlossaryCategory::Disruption,
        visual_cue: "BEST HAND TRAP TARGET",
        summary: "The single highest-impact effect in an opponent's combo where one well-timed Hand Trap or negate stops their entire turn.",
        app_where: "Rulings · Hand Traps",
        example_card_id: Some(14558127),
        related_lesson: Some((BootcampChapterKey::Rulings, "hand-traps-counterplay")),
    },
    GlossaryTerm {
        id: "bait",
        term: "Bait",
        aliases: &["Bait Negate", "Force Interaction"],
        category: GlossaryCategory::Disruption,
        visual_cue: "DRAW OUT NEGATE FIRST",
        summary: "A threatening starter or secondary play activated first to draw out an opponent's negate before committing your true win condition.",
        app_where: "Rulings · Hand Traps",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Rulings, "hand-traps-counterplay")),
    },
    GlossaryTerm {
        id: "ftk",
        term: "FTK (First-Turn Kill)",
        aliases: &["First-Turn Kill", "Turn 1 Win"],
        category: GlossaryCategory::Disruption,
        visual_cue: "WIN ON TURN 1",
        summary: "Winning the Duel on Turn 1 before your opponent ever takes a turn—typically through effect burn damage, Deck Out, or an alternate win card.",
        app_where: "Board & Phases · Win Conditions",
        example_card_id: Some(33396948),
        related_lesson: Some((BootcampChapterKey::Board, "duel-setup-win-conditions")),
    },
    GlossaryTerm {
        id: "life-points",
        term: "LP (Life Points)",
        aliases: &["Life Points", "8000 LP", "LP Cost"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "8,000 START · 0 = LOSS",
        summary: "Each duelist's 8,000-point life total—both a win condition (hit 0 LP to lose) and a resource spent to pay activation costs.",
        app_where: "Board & Phases · Duel Setup",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Board, "duel-setup-win-conditions")),
    },
    GlossaryTerm {
        id: "banlist",
        term: "Banlist (Forbidden & Limited)",
        aliases: &[
            "Forbidden & Limited List",
            "F&L List",
            "Limited",
            "Semi-Limited",
            "Forbidden",
        ],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "0 / 1 / 2 / 3 COPIES",
        summary: "Official format list capping specific cards at 0 (Forbidden), 1 (Limited), or 2 (Semi-Limited) copies across Main, Extra, and Side Decks.",
        app_where: "Board & Phases · Duel Setup",
        example_card_id: Some(32807846),
        related_lesson: Some((BootcampChapterKey::Board, "duel-setup-win-conditions")),
    },
    GlossaryTerm {
        id: "owner-vs-controller",
        term: "Owner vs. Controller",
        aliases: &["Owner", "Controller", "Control Change"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "DECK OWNER vs. FIELD SIDE",
        summary: "Owner started the Duel with the card; Controller currently holds it on field. Cards leaving the field always go to their Owner's zones and triggers.",
        app_where: "Rulings · Zone & Flip Rules",
        example_card_id: Some(55063751),
        related_lesson: Some((BootcampChapterKey::Rulings, "leaves-field-trigger-location")),
    },
    GlossaryTerm {
        id: "discard-vs-send",
        term: "Discard vs. Send",
        aliases: &["Send from Hand", "Discard Cost", "Shifter Cost"],
        category: GlossaryCategory::Advantage,
        visual_cue: "SEND FROM HAND IS NOT A DISCARD",
        summary: "Discarding counts as sending from hand to GY, but 'send from hand to GY' is not a discard—and cannot pay costs under Dimension Shifter.",
        app_where: "Card Text · Cost vs. Effect",
        example_card_id: Some(97268402),
        related_lesson: Some((BootcampChapterKey::Anatomy, "cost-vs-effect")),
    },
    GlossaryTerm {
        id: "summon-negation-window",
        term: "Summon Negation Window",
        aliases: &["Negate Summon", "Would Be Summoned", "Solemn Window"],
        category: GlossaryCategory::Disruption,
        visual_cue: "PRE-FIELD PAUSE · SOLEMN",
        summary: "Brief window before a non-Chain summon reaches the field where cards like Solemn Strike can negate it; summons resolving inside a Chain have none.",
        app_where: "Rulings · Summon Negation",
        example_card_id: Some(40605147),
        related_lesson: Some((BootcampChapterKey::Rulings, "summon-negation-windows")),
    },
    GlossaryTerm {
        id: "trigger-location",
        term: "Trigger Location / Leaves the Field",
        aliases: &["Leaves the Field", "April 2020 Rule", "Crow Rule"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "MUST STAY IN TRIGGER ZONE",
        summary: "Cards must stay in their trigger zone until the next Chain starts; returning face-down to Deck/Extra Deck or banishing face-down stops 'leaves the field' triggers.",
        app_where: "Rulings · Zone & Flip Rules",
        example_card_id: Some(44146295),
        related_lesson: Some((BootcampChapterKey::Rulings, "leaves-field-trigger-location")),
    },
    GlossaryTerm {
        id: "synchro-climb",
        term: "Synchro Climb",
        aliases: &["Synchro Climbing", "Synchro Tuner", "Level Ladder"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "SYNCHRO + TUNER → HIGHER LV",
        summary: "Tune a face-up Synchro Monster (or Synchro Tuner like Formula Synchron) with another monster to step up into a higher-Level Synchro boss.",
        app_where: "Extra Deck · Synchro Summoning",
        example_card_id: Some(50091196),
        related_lesson: Some((BootcampChapterKey::Summoning, "synchro-summoning")),
    },
    GlossaryTerm {
        id: "contact-fusion",
        term: "Contact Fusion",
        aliases: &["Spell-less Fusion", "Inherent Fusion"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "MATERIALS → GY/DECK (NO SPELL)",
        summary: "Special Summoning a Fusion Monster directly from the Extra Deck by sending or shuffling its materials without using a Fusion Spell.",
        app_where: "Extra Deck · Fusion Summoning",
        example_card_id: Some(87116928),
        related_lesson: Some((BootcampChapterKey::Summoning, "fusion-summoning")),
    },
    GlossaryTerm {
        id: "rank",
        term: "Rank (Xyz Rank)",
        aliases: &["Rank ≠ Level", "Xyz Rank"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "BLACK STARS · LEFT-ALIGNED",
        summary: "An Xyz Monster's left-aligned black stars—Ranks are never Levels, so Level-based effects, Synchro Levels, and Ritual Tributes cannot use them.",
        app_where: "Extra Deck · Xyz Summoning",
        example_card_id: Some(93854893),
        related_lesson: Some((BootcampChapterKey::Summoning, "xyz-overlay-materials")),
    },
    GlossaryTerm {
        id: "vanilla",
        term: "Vanilla (Normal Monster)",
        aliases: &["Normal Monster", "No Effect", "Non-Effect"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "YELLOW FRAME · FLAVOR TEXT",
        summary: "Player slang for a yellow-framed Normal Monster with italic flavor text and no effects—immune to monster-effect negation and eligible for non-Effect recipes.",
        app_where: "Card Anatomy · Reading a Monster",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Anatomy, "reading-a-monster")),
    },
    GlossaryTerm {
        id: "effect-monster",
        term: "Effect Monster",
        aliases: &["Orange Frame", "Monster Effect"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "ORANGE FRAME · EFFECT BOX",
        summary: "An orange-framed Main Deck (or Extra Deck) monster with game effects—eligible for Effect Monster recipes and vulnerable to effect negation.",
        app_where: "Card Anatomy · Reading a Monster",
        example_card_id: Some(28985331),
        related_lesson: Some((BootcampChapterKey::Anatomy, "reading-a-monster")),
    },
    GlossaryTerm {
        id: "property-icon",
        term: "Property Icon",
        aliases: &["Spell Icon", "Trap Icon", "Subtype Icon"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "⚡ / ∞ / ✚ / ✦ / ↩ / 🔥",
        summary: "The small symbol beside [SPELL CARD] or [TRAP CARD] identifying Quick-Play, Continuous, Equip, Field, Ritual, or Counter subtypes (no icon means Normal).",
        app_where: "Card Anatomy · Spell & Trap Subtypes",
        example_card_id: Some(5318639),
        related_lesson: Some((BootcampChapterKey::Anatomy, "spells-traps-icons")),
    },
    GlossaryTerm {
        id: "maintenance-cost",
        term: "Maintenance Cost",
        aliases: &["Upkeep Cost", "Standby Phase Cost"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "STANDBY PHASE PAY OR DESTROY",
        summary: "A recurring payment (typically during the Standby Phase) required to keep a card face-up; it is not an effect and does not start a Chain.",
        app_where: "Turn Phases · Standby Phase",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Board, "turn-phases")),
    },
    GlossaryTerm {
        id: "activation-legality",
        term: "Activation Legality",
        aliases: &["Legal Activation", "Illegal Activation"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "LEGAL UPFRONT BEFORE COST",
        summary: "You cannot activate a card or effect unless you can pay its full cost and legally perform all mandatory resolution actions upfront.",
        app_where: "Chains · Resolving Without Effect",
        example_card_id: Some(32807846),
        related_lesson: Some((
            BootcampChapterKey::Chains,
            "fizzling-resolving-without-effect",
        )),
    },
    GlossaryTerm {
        id: "master-rule-5",
        term: "Master Rule 5 (MR5)",
        aliases: &["MR5", "Master Rule", "April 2020 Revision"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "FUSION/SYNCHRO/XYZ → ANY ZONE · LINK/PENDULUM → EXTRA ZONE",
        summary: "Current ruleset: Fusion, Synchro, and Xyz Monsters enter any Main or Extra Monster Zone; Links and face-up Extra Deck Pendulums need an Extra or Linked Zone.",
        app_where: "Extra Deck · Zone Rules",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Summoning, "extra-deck-rules")),
    },
    GlossaryTerm {
        id: "tcg-ocg-md",
        term: "TCG / OCG / Master Duel",
        aliases: &["TCG", "OCG", "MD", "Formats"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "3 OFFICIAL FORMATS & BANLISTS",
        summary: "The three official Yu-Gi-Oh! play formats—Western TCG, Asian OCG, and digital Master Duel—each maintaining separate Forbidden & Limited banlists and card release schedules.",
        app_where: "Board & Phases · Duel Setup",
        example_card_id: None,
        related_lesson: Some((BootcampChapterKey::Board, "duel-setup-win-conditions")),
    },
    GlossaryTerm {
        id: "conjunctions",
        term: "Conjunctions (Timing Connectors)",
        aliases: &[
            "and if you do",
            "then",
            "also",
            "also, after that",
            "and",
            "Causation",
            "Simultaneous",
            "Sequential",
            "Timing Conjunctions",
        ],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "DOES B NEED A? · SAME TIME / AFTER",
        summary: "Official connectors ('and if you do', 'then', 'also', 'also, after that', 'and') governing whether Action B requires Action A and simultaneous vs. sequential timing.",
        app_where: "Chains & Timing · Connecting Phrases",
        example_card_id: Some(84815190),
        related_lesson: Some((BootcampChapterKey::Chains, "conjunctions-causation")),
    },
    GlossaryTerm {
        id: "quick-play-spell",
        term: "Quick-Play Spell",
        aliases: &["Lightning Icon", "SS2 Spell", "Quick-Play"],
        category: GlossaryCategory::Disruption,
        visual_cue: "⚡ SPEED 2 · HAND / SET NEXT TURN",
        summary: "A Spell Speed 2 Spell Card marked with a lightning bolt (⚡); playable from hand on your turn, or Set to chain on your opponent's next turn.",
        app_where: "Card Anatomy · Spells & Traps",
        example_card_id: Some(5318639),
        related_lesson: Some((BootcampChapterKey::Anatomy, "spells-traps-icons")),
    },
    GlossaryTerm {
        id: "field-spell",
        term: "Field Spell",
        aliases: &["Compass Icon", "Field Zone", "Field Card"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "✦ FIELD ZONE · 1 PER PLAYER",
        summary: "A Spell Card marked with a compass-star (✦) placed in its dedicated Field Zone; activating a new one sends your previous Field Spell to the GY.",
        app_where: "Card Anatomy · Spells & Traps",
        example_card_id: Some(62265044),
        related_lesson: Some((BootcampChapterKey::Anatomy, "spells-traps-icons")),
    },
    GlossaryTerm {
        id: "meta-metagame",
        term: "Meta / Metagame",
        aliases: &["Meta", "Metagame", "Meta Call", "Format"],
        category: GlossaryCategory::Advantage,
        visual_cue: "TOP DECKS IN CURRENT FORMAT",
        summary: "The top strategies most played in the current tournament format—guiding which Main Deck staples and Side Deck silver-bullet Hand Traps you pack.",
        app_where: "Rulings · Hand Traps",
        example_card_id: Some(94145021),
        related_lesson: Some((BootcampChapterKey::Rulings, "hand-traps-counterplay")),
    },
    GlossaryTerm {
        id: "mentions",
        term: "Mentions",
        aliases: &["Mentions Card Name", "Exact Name Reference", "Text-Box Name"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "TEXT PRINTS \"EXACT NAME\"",
        summary: "A card-text condition matching cards that explicitly print a specific exact card name (like \"Fallen of Albaz\") inside their text box—distinct from quoted archetype names.",
        app_where: "Card Anatomy · Quoted Names & Bullets",
        example_card_id: Some(44362883),
        related_lesson: Some((BootcampChapterKey::Anatomy, "quoted-names-archetypes-bullets")),
    },
    GlossaryTerm {
        id: "normal-summon",
        term: "Normal Summon / Normal Set",
        aliases: &["Normal Summon", "Normal Set", "NS", "Tribute Summon"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "1 PER TURN · FACE-UP ATK / FACE-DOWN DEF",
        summary: "Your once-per-turn manual monster play in Main Phase: face-up Attack (Normal Summon) or face-down Defense (Set); Level 5–6 need 1 Tribute, Level 7+ need 2.",
        app_where: "Board & Phases · Main Deck Summons",
        example_card_id: Some(28985331),
        related_lesson: Some((BootcampChapterKey::Board, "main-deck-summoning")),
    },
    GlossaryTerm {
        id: "counter-trap",
        term: "Counter Trap",
        aliases: &["Counter Trap Card", "Spell Speed 3", "SS3 Trap"],
        category: GlossaryCategory::Disruption,
        visual_cue: "↩ ICON · SPELL SPEED 3",
        summary: "The fastest Trap subtype (↩ icon) at Spell Speed 3; negates activations or summons, works in Damage Step, and only another Counter Trap can respond.",
        app_where: "Card Anatomy · Spells & Traps",
        example_card_id: Some(41420027),
        related_lesson: Some((BootcampChapterKey::Anatomy, "spells-traps-icons")),
    },
    GlossaryTerm {
        id: "continuous-st",
        term: "Continuous Spell / Trap",
        aliases: &["Continuous Spell", "Continuous Trap", "Infinity Icon"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "∞ ICON · STAYS FACE-UP",
        summary: "Spells and Traps with the ∞ icon that stay face-up on the field after activation and must remain face-up on the field to resolve.",
        app_where: "Card Anatomy · Spells & Traps",
        example_card_id: Some(57103969),
        related_lesson: Some((BootcampChapterKey::Anatomy, "spells-traps-icons")),
    },
    GlossaryTerm {
        id: "ritual-summon",
        term: "Ritual Summon",
        aliases: &["Ritual Monster", "Ritual Spell", "Blue Monster"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "RITUAL SPELL + TRIBUTE → BLUE",
        summary: "Special Summoning a blue Main Deck Ritual Monster from your hand using a Ritual Spell that Tributes monsters from hand/field matching its Level requirement.",
        app_where: "Board & Phases · Ritual Monsters",
        example_card_id: Some(4810828),
        related_lesson: Some((BootcampChapterKey::Board, "ritual-monsters")),
    },
    GlossaryTerm {
        id: "battle-position",
        term: "Battle Position",
        aliases: &["Attack Position", "Defense Position", "ATK / DEF Position"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "VERTICAL ATK vs. HORIZONTAL DEF",
        summary: "Vertical Attack Position (uses ATK, can attack) or horizontal Defense Position (uses DEF, shields LP); manually changeable once per turn in Main Phase unless summoned/Set or attacked.",
        app_where: "Board & Phases · Battle Phase",
        example_card_id: Some(14087893),
        related_lesson: Some((BootcampChapterKey::Board, "battle-phase-combat-replay")),
    },
    GlossaryTerm {
        id: "fusion-summon",
        term: "Fusion Summon",
        aliases: &["Purple Monster", "Polymerization Summon", "Fuse"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "MATERIALS + EFFECT → PURPLE",
        summary: "Special Summoning a purple Extra Deck Fusion Monster during a card effect's resolution by sending its listed materials from hand, field, GY, or Deck.",
        app_where: "Extra Deck · Fusion Summoning",
        example_card_id: Some(24094653),
        related_lesson: Some((BootcampChapterKey::Summoning, "fusion-summoning")),
    },
    GlossaryTerm {
        id: "synchro-summon",
        term: "Synchro Summon",
        aliases: &["White Monster", "Tuner + Non-Tuner"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "TUNER + NON-TUNER = EXACT LV",
        summary: "Special Summoning a white Extra Deck Synchro Monster during your open Main Phase by sending a face-up Tuner plus non-Tuner(s) whose Levels sum exactly to its Level.",
        app_where: "Extra Deck · Synchro Summoning",
        example_card_id: Some(84815190),
        related_lesson: Some((BootcampChapterKey::Summoning, "synchro-summoning")),
    },
    GlossaryTerm {
        id: "xyz-summon",
        term: "Xyz Summon",
        aliases: &["Black Monster", "Overlay Summon", "Rank Summon"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "MATCHING LEVELS → STACKED BLACK",
        summary: "Special Summoning a black Extra Deck Xyz Monster by stacking two or more face-up monsters of the exact same Level underneath it as detachable Xyz Materials.",
        app_where: "Extra Deck · Xyz & Materials",
        example_card_id: Some(55285840),
        related_lesson: Some((BootcampChapterKey::Summoning, "xyz-overlay-materials")),
    },
    GlossaryTerm {
        id: "link-summon",
        term: "Link Summon",
        aliases: &["Dark Blue Monster", "Link Material", "Link Arrows"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "SEND MATERIALS = LINK RATING",
        summary: "Special Summoning a dark-blue Extra Deck Link Monster into an Extra Monster Zone or linked zone by sending face-up monsters matching its recipe and Link Rating.",
        app_where: "Extra Deck · Link Summoning",
        example_card_id: Some(29301450),
        related_lesson: Some((BootcampChapterKey::Summoning, "link-emz-colinking")),
    },
    GlossaryTerm {
        id: "pendulum-summon",
        term: "Pendulum Summon",
        aliases: &["Scale Summon", "Once-Per-Turn Batch Summon"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "SCALES A & B → SUMMON BETWEEN",
        summary: "Once per turn, simultaneously Special Summoning monsters from your hand and face-up Extra Deck whose Levels fall strictly between your two active Pendulum Scale numbers.",
        app_where: "Extra Deck · Pendulum Scales",
        example_card_id: Some(16178681),
        related_lesson: Some((BootcampChapterKey::Summoning, "pendulum-scales-extra-deck")),
    },
    GlossaryTerm {
        id: "level",
        term: "Level",
        aliases: &["Level Stars", "Monster Level", "Lv"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "ORANGE STARS (1–12) · RIGHT",
        summary: "Orange stars printed on the right of a monster card (1–12); determines Tribute requirements (5–6 = 1, 7+ = 2) plus Synchro, Xyz, Ritual, and Pendulum Levels.",
        app_where: "Card Anatomy · Reading a Monster",
        example_card_id: Some(28985331),
        related_lesson: Some((BootcampChapterKey::Anatomy, "reading-a-monster")),
    },
    GlossaryTerm {
        id: "attribute",
        term: "Attribute",
        aliases: &["Element", "DARK / LIGHT / FIRE / WATER / EARTH / WIND"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "TOP-RIGHT ELEMENT ORB",
        summary: "The elemental orb in a monster's top-right corner (DARK, LIGHT, EARTH, WATER, FIRE, WIND, or DIVINE) checked by searchers, Fusion/Link recipes, and floodgates.",
        app_where: "Card Anatomy · Reading a Monster",
        example_card_id: Some(28985331),
        related_lesson: Some((BootcampChapterKey::Anatomy, "reading-a-monster")),
    },
    GlossaryTerm {
        id: "monster-type",
        term: "Monster Type",
        aliases: &["Type Line", "Warrior / Dragon / Spellcaster", "Monster Species"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "[WARRIOR / EFFECT] LINE",
        summary: "The species printed first inside a monster's bracket line (such as Dragon, Warrior, Spellcaster, or Cyberse), referenced by searchers, Extra Deck recipes, and Type locks.",
        app_where: "Card Anatomy · Reading a Monster",
        example_card_id: Some(28985331),
        related_lesson: Some((BootcampChapterKey::Anatomy, "reading-a-monster")),
    },
    GlossaryTerm {
        id: "tribute-summon",
        term: "Tribute Summon",
        aliases: &["Advance Summon", "Tribute Set", "Level 5+ Normal Summon"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "TRIBUTE 1 (LV 5–6) / 2 (LV 7+)",
        summary: "A Normal Summon of a Level 5–6 monster (Tributing 1 monster you control) or Level 7+ monster (Tributing 2); uses your 1 Normal Summon for the turn.",
        app_where: "Board & Phases · Main Deck Summons",
        example_card_id: Some(89631139),
        related_lesson: Some((BootcampChapterKey::Board, "main-deck-summoning")),
    },
    GlossaryTerm {
        id: "modal-effect",
        term: "Choose-One Effect",
        aliases: &["Modal Effect", "Bullet Effect", "Activate 1 of these effects;", "Choice Effect"],
        category: GlossaryCategory::Disruption,
        visual_cue: "ACTIVATE 1 OF THESE; ● ●",
        summary: "An effect listing ● choices; a semicolon after 'Activate 1 of these effects;' means you declare your chosen bullet upfront on activation before your opponent responds.",
        app_where: "Card Anatomy · Quoted Names & Bullets",
        example_card_id: Some(25311006),
        related_lesson: Some((BootcampChapterKey::Anatomy, "quoted-names-archetypes-bullets")),
    },
    GlossaryTerm {
        id: "activation-condition",
        term: "Activation Condition (:)",
        aliases: &["Before Colon", "When / If Trigger Condition", "Timing Clause"],
        category: GlossaryCategory::Disruption,
        visual_cue: "BEFORE ':' · WHEN / IF",
        summary: "The timing or game-state requirement before a colon (:) telling you when an effect can activate—distinct from built-in non-negatable Condition rules.",
        app_where: "Card Anatomy · Condition (:)",
        example_card_id: Some(10802915),
        related_lesson: Some((BootcampChapterKey::Anatomy, "condition-colon")),
    },
    GlossaryTerm {
        id: "spell-counter",
        term: "Spell Counter",
        aliases: &["Magic Counter", "Place Spell Counter", "Counter Placement"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "SPELL CARD RESOLVES → +1",
        summary: "A named counter placed on face-up cards when Spell Cards resolve; negating a Spell's activation—or activating a face-up/GY Spell effect—places no Spell Counter.",
        app_where: "Rulings · Activation vs. Effect",
        example_card_id: Some(3611830),
        related_lesson: Some((BootcampChapterKey::Rulings, "activation-vs-effect")),
    },
    GlossaryTerm {
        id: "damage-calculation",
        term: "Damage Calculation",
        aliases: &["Dam Calc", "ATK vs. ATK/DEF", "Damage Step Sub-Step"],
        category: GlossaryCategory::ZonesTimers,
        visual_cue: "DAMAGE STEP · ATK / DEF COMPARE",
        summary: "The peak sub-step of the Damage Step where battling monsters compare ATK/DEF, deal battle damage, and determine battle destruction (0 vs. 0 destroys neither).",
        app_where: "Board & Phases · Battle Phase",
        example_card_id: Some(55410871),
        related_lesson: Some((BootcampChapterKey::Board, "battle-phase-combat-replay")),
    },
    GlossaryTerm {
        id: "target-immunity",
        term: "Target Immunity",
        aliases: &["Cannot Be Targeted", "Untargetable", "Hexproof"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "BLOCKS 'TARGET ;' · PIERCE WITH 'CHOOSE'",
        summary: "Protection blocking any card or effect that writes 'target' before a semicolon (;)—plus Equip Spell activations; beaten by non-targeting effects that 'choose' at resolution.",
        app_where: "Rulings · Boss Protections",
        example_card_id: Some(55410871),
        related_lesson: Some((BootcampChapterKey::Rulings, "boss-protections")),
    },
    GlossaryTerm {
        id: "destruction-immunity",
        term: "Destruction Immunity",
        aliases: &["Cannot Be Destroyed", "Indestructible", "Effect Destruction Shield"],
        category: GlossaryCategory::SummoningRoles,
        visual_cue: "BLOCKS RUNG 1 · SEND / BANISH PIERCES",
        summary: "Protection stopping battle or card-effect destruction (Rung 1); beaten by non-destruction Send, Bounce, Spin, Banish, or Kaiju Tribute removal.",
        app_where: "Rulings · Boss Protections",
        example_card_id: Some(55410871),
        related_lesson: Some((BootcampChapterKey::Rulings, "boss-protections")),
    },
];

/// Zero-allocation ASCII case-insensitive substring matcher for interactive
/// glossary user-search filtering (NOT used for card-effect parsing).
fn matches_ascii_ci(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    h.windows(n.len()).any(|win| win.eq_ignore_ascii_case(n))
}

fn glossary_term_matches_token(entry: &GlossaryTerm, token: &str) -> bool {
    matches_ascii_ci(entry.term, token)
        || entry
            .aliases
            .iter()
            .any(|alias| matches_ascii_ci(alias, token))
        || matches_ascii_ci(entry.summary, token)
        || matches_ascii_ci(entry.visual_cue, token)
        || matches_ascii_ci(entry.app_where, token)
}

/// Filter the static glossary by category and whitespace-separated search tokens.
pub fn filter_glossary_terms(
    query: &str,
    category: GlossaryCategory,
) -> Vec<&'static GlossaryTerm> {
    let trimmed = query.trim();
    GLOSSARY_TERMS
        .iter()
        .filter(|entry| category == GlossaryCategory::All || entry.category == category)
        .filter(|entry| {
            if trimmed.is_empty() {
                return true;
            }
            // Match either the full trimmed phrase or every whitespace-delimited token
            // so multi-word queries like "hand trap", "damage step", or "banish fd" work intuitively.
            trimmed
                .split_whitespace()
                .all(|tok| glossary_term_matches_token(entry, tok))
        })
        .collect()
}

pub fn count_glossary_terms_in_category(category: GlossaryCategory) -> usize {
    if category == GlossaryCategory::All {
        return GLOSSARY_TERMS.len();
    }
    GLOSSARY_TERMS
        .iter()
        .filter(|entry| entry.category == category)
        .count()
}

// ============================================================================
// Pure-Rust Local Progress State & Hub Search
// ============================================================================

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BootcampProgress {
    pub last_visited: Option<(BootcampChapterKey, &'static str)>,
    pub visited: Vec<(BootcampChapterKey, &'static str)>,
}

impl BootcampProgress {
    pub fn record_visit(&mut self, chapter: BootcampChapterKey, slug: &'static str) {
        let Some(canonical) = resolve_canonical_lesson_slug(chapter, slug) else {
            return;
        };
        let entry = (chapter, canonical);
        self.last_visited = Some(entry);
        if !self.visited.contains(&entry) {
            self.visited.push(entry);
        }
    }

    pub fn is_visited(&self, chapter: BootcampChapterKey, slug: &str) -> bool {
        self.visited
            .iter()
            .any(|&(ch, s)| ch == chapter && s == slug)
    }

    pub fn visited_count_for_chapter(&self, chapter: BootcampChapterKey) -> usize {
        self.visited
            .iter()
            .filter(|&&(ch, _)| ch == chapter)
            .count()
    }

    pub fn total_visited(&self) -> usize {
        self.visited.len()
    }

    pub fn total_trackable_lessons() -> usize {
        BootcampChapterKey::ALL
            .iter()
            .map(|&ch| lessons_for_chapter(ch).len())
            .sum()
    }

    /// Encode into compact localStorage format: `v1;last=chapter/slug;visited=c1/s1,c2/s2`
    pub fn encode(&self) -> String {
        let mut out = String::from("v1;last=");
        if let Some((ch, slug)) = self.last_visited {
            out.push_str(ch.slug());
            out.push('/');
            out.push_str(slug);
        }
        out.push_str(";visited=");
        for (idx, &(ch, slug)) in self.visited.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            out.push_str(ch.slug());
            out.push('/');
            out.push_str(slug);
        }
        out
    }

    /// Decode compact localStorage string, validating every `(chapter, slug)` pair against
    /// `lessons_for_chapter` and silently ignoring stale/invalid entries.
    pub fn decode(raw: &str) -> Self {
        let trimmed = raw.trim();
        let Some(rest) = trimmed.strip_prefix("v1;") else {
            return Self::default();
        };
        let mut progress = Self::default();
        for part in rest.split(';') {
            if let Some(last_raw) = part.strip_prefix("last=") {
                if let Some((ch_str, slug_str)) = last_raw.split_once('/') {
                    if let Ok(ch) = BootcampChapterKey::from_str(ch_str) {
                        if let Some(canonical) = resolve_canonical_lesson_slug(ch, slug_str) {
                            progress.last_visited = Some((ch, canonical));
                        }
                    }
                }
            } else if let Some(visited_raw) = part.strip_prefix("visited=") {
                for item in visited_raw.split(',') {
                    if item.is_empty() {
                        continue;
                    }
                    if let Some((ch_str, slug_str)) = item.split_once('/') {
                        if let Ok(ch) = BootcampChapterKey::from_str(ch_str) {
                            if let Some(canonical) = resolve_canonical_lesson_slug(ch, slug_str) {
                                let pair = (ch, canonical);
                                if !progress.visited.contains(&pair) {
                                    progress.visited.push(pair);
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(last) = progress.last_visited {
            if !progress.visited.contains(&last) {
                progress.visited.push(last);
            }
        }
        progress
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BootcampHubSearchResults {
    pub lessons: Vec<(BootcampChapterKey, &'static BootcampLessonMeta)>,
    pub glossary: Vec<&'static GlossaryTerm>,
}

fn rich_spans_match_ascii_ci(spans: &[RichSpan], token: &str) -> bool {
    let mut matched = false;
    visit_rich_spans_text(spans, &mut |text| {
        if !matched && matches_ascii_ci(text, token) {
            matched = true;
        }
    });
    matched
}

fn walkthrough_match_ascii_ci(blocks: &[WalkthroughBlock], token: &str) -> bool {
    let mut matched = false;
    visit_walkthrough_text(blocks, &mut |text| {
        if !matched && matches_ascii_ci(text, token) {
            matched = true;
        }
    });
    matched
}

fn lesson_matches_token(
    chapter: BootcampChapterKey,
    lesson: &BootcampLessonMeta,
    token: &str,
) -> bool {
    let ch_meta = chapter.meta();
    matches_ascii_ci(ch_meta.title, token)
        || matches_ascii_ci(ch_meta.short_title, token)
        || matches_ascii_ci(lesson.code, token)
        || matches_ascii_ci(lesson.slug, token)
        || matches_ascii_ci(lesson.title, token)
        || matches_ascii_ci(lesson.short_title, token)
        || rich_spans_match_ascii_ci(lesson.why_it_matters, token)
        || walkthrough_match_ascii_ci(lesson.walkthrough, token)
        || rich_spans_match_ascii_ci(lesson.common_mistake, token)
        || rich_spans_match_ascii_ci(lesson.golden_takeaway, token)
}

fn lesson_matches_heading(lesson: &BootcampLessonMeta, token: &str) -> bool {
    matches_ascii_ci(lesson.code, token)
        || matches_ascii_ci(lesson.slug, token)
        || matches_ascii_ci(lesson.title, token)
        || matches_ascii_ci(lesson.short_title, token)
}

/// Zero-allocation ASCII case-insensitive search across all Bootcamp lessons and glossary terms.
pub fn search_bootcamp_hub(query: &str) -> BootcampHubSearchResults {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return BootcampHubSearchResults::default();
    }

    let mut heading_hits = Vec::new();
    let mut body_hits = Vec::new();
    for chapter in BootcampChapterKey::ALL {
        for lesson in lessons_for_chapter(chapter) {
            if trimmed
                .split_whitespace()
                .all(|tok| lesson_matches_token(chapter, lesson, tok))
            {
                let all_in_heading = trimmed
                    .split_whitespace()
                    .all(|tok| lesson_matches_heading(lesson, tok));
                if all_in_heading {
                    heading_hits.push((chapter, lesson));
                } else {
                    body_hits.push((chapter, lesson));
                }
            }
        }
    }
    heading_hits.extend(body_hits);

    let glossary = filter_glossary_terms(trimmed, GlossaryCategory::All);
    BootcampHubSearchResults {
        lessons: heading_hits,
        glossary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ygo_psct_core::db::CardIndex;

    #[test]
    fn chapter_key_display_and_from_str_roundtrip_and_reject_invalid() {
        assert_eq!(BootcampChapterKey::ALL.len(), 6);
        assert_eq!(BOOTCAMP_CHAPTERS.len(), 6);
        assert_eq!(BootcampChapterKey::default(), BootcampChapterKey::Anatomy);
        for (expected_idx, key) in BootcampChapterKey::ALL.iter().copied().enumerate() {
            assert_eq!(key.index(), expected_idx);
            let slug = key.to_string();
            assert_eq!(slug, key.slug());
            assert_eq!(BootcampChapterKey::from_str(&slug), Ok(key));
            assert_eq!(key.meta().key, key);
        }

        for invalid in [
            "",
            "ANATOMY",
            "Anatomy",
            "nonexistent",
            "chains/extra",
            "01",
        ] {
            assert!(
                BootcampChapterKey::from_str(invalid).is_err(),
                "slug `{invalid}` should be rejected"
            );
        }
    }

    #[test]
    fn chapter_key_prev_next_boundaries_form_contiguous_chain() {
        assert_eq!(BootcampChapterKey::Anatomy.prev(), None);
        assert_eq!(BootcampChapterKey::Glossary.next(), None);

        let mut forward = vec![BootcampChapterKey::Anatomy];
        while let Some(next) = forward.last().copied().and_then(BootcampChapterKey::next) {
            forward.push(next);
        }
        assert_eq!(forward.as_slice(), &BootcampChapterKey::ALL);

        let mut backward = vec![BootcampChapterKey::Glossary];
        while let Some(prev) = backward.last().copied().and_then(BootcampChapterKey::prev) {
            backward.push(prev);
        }
        backward.reverse();
        assert_eq!(backward.as_slice(), &BootcampChapterKey::ALL);
    }

    #[test]
    fn modules_01_and_02_lessons_and_cards_invariants() {
        use ygo_psct_core::types::CardType;

        assert_eq!(MODULE1_LESSONS.len(), 10);
        assert_eq!(MODULE2_LESSONS.len(), 7);
        assert_eq!(lessons_for_chapter(BootcampChapterKey::Anatomy).len(), 10);
        assert_eq!(lessons_for_chapter(BootcampChapterKey::Chains).len(), 7);
        assert_eq!(CORE_MAIN_DECK_FRAMES.len(), 4);
        assert_eq!(PSCT_DISSECTOR_CARDS.len(), 5);
        assert_eq!(CHAIN_LIFO_STEPS.len(), 6);
        assert_eq!(PSCT_CONJUNCTIONS.len(), 5);

        for lesson in MODULE1_LESSONS.iter().chain(MODULE2_LESSONS.iter()) {
            assert!(!lesson.slug.is_empty());
            assert!(!lesson.code.is_empty());
            assert!(!lesson.title.is_empty());
            assert!(!lesson.short_title.is_empty());
            assert!(
                rich_spans_has_non_empty_text(lesson.why_it_matters),
                "Lesson {} missing why_it_matters",
                lesson.code
            );
            assert!(
                !lesson.walkthrough.is_empty(),
                "Lesson {} must have >= 1 walkthrough block",
                lesson.code
            );
            assert!(
                rich_spans_has_non_empty_text(lesson.common_mistake),
                "Lesson {} missing common_mistake",
                lesson.code
            );
            assert!(
                rich_spans_has_non_empty_text(lesson.golden_takeaway),
                "Lesson {} missing golden_takeaway",
                lesson.code
            );
        }

        let index = CardIndex::cached_corpus_index();

        // STRICT BEGINNER RULE: ZERO Pendulum or Link cards anywhere in Module 01!
        let mut module1_card_ids: Vec<u32> = Vec::new();
        module1_card_ids.extend(PSCT_DISSECTOR_CARDS.iter().map(|c| c.card_id));
        module1_card_ids.extend(MODULE1_COND_PROOFS.iter().map(|c| c.card_id));
        module1_card_ids.extend(MODULE1_COST_PROOFS.iter().map(|c| c.card_id));
        module1_card_ids.extend(MODULE1_PROOF_CARDS.iter().map(|c| c.card_id));
        module1_card_ids.extend(MODULE1_TARGETING_PROOFS.iter().map(|c| c.card_id));
        module1_card_ids.extend(MODULE1_LITMUS_PROOFS.iter().map(|c| c.card_id));
        module1_card_ids.extend(MODULE1_EFFECT_TYPES_PROOFS.iter().map(|c| c.card_id));
        module1_card_ids.extend(MODULE1_SYNTAX_PROOFS.iter().map(|c| c.card_id));

        for cid in module1_card_ids {
            let card = index
                .get_card(cid)
                .unwrap_or_else(|| panic!("Module 01 card ID {cid} missing from cards-index.bin"));
            assert!(
                !card.card_type.contains(CardType::PENDULUM),
                "Module 01 must NOT contain Pendulum card `{}` ({cid})",
                card.name
            );
            assert!(
                !card.card_type.contains(CardType::LINK),
                "Module 01 must NOT contain Link card `{}` ({cid})",
                card.name
            );
            let doc = ygo_psct_core::compile_card(card, Some(index));
            assert!(
                !doc.monster_blocks.is_empty(),
                "Module 01 card `{}` ({cid}) must compile into non-empty AST blocks",
                card.name
            );
        }

        let mut module2_card_ids: Vec<u32> = Vec::new();
        module2_card_ids.extend(CHAIN_LIFO_CARDS.iter().map(|c| c.card_id));
        module2_card_ids.extend(PSCT_CONJUNCTIONS.iter().map(|c| c.example_card_id));
        module2_card_ids.extend(MODULE2_CHAIN_BLOCK_PROOFS.iter().map(|c| c.card_id));
        module2_card_ids.extend(MODULE2_PRIORITY_PROOFS.iter().map(|c| c.card_id));
        module2_card_ids.extend(MODULE2_FIZZLE_PROOFS.iter().map(|c| c.card_id));
        module2_card_ids.extend(MODULE2_TIMING_PROOFS.iter().map(|c| c.card_id));

        for cid in module2_card_ids {
            let card = index
                .get_card(cid)
                .unwrap_or_else(|| panic!("Module 02 card ID {cid} missing from cards-index.bin"));
            let doc = ygo_psct_core::compile_card(card, Some(index));
            assert!(
                !doc.monster_blocks.is_empty() || !doc.pendulum_blocks.is_empty(),
                "Module 02 card `{}` ({cid}) must compile into non-empty AST blocks",
                card.name
            );
        }
    }

    #[test]
    fn modules_03_and_04_referenced_cards_and_spotlight_visual_steps() {
        use std::cell::RefCell;
        use std::rc::Rc;
        use ygo_psct_core::board_route::{
            is_column_negate_step, resolve_step_zone_route_with_full_context,
        };
        use ygo_psct_core::gist::extract_card_gist;
        use ygo_psct_core::types::{CardType, LinkMarkers};
        use ygo_psct_core::visualizer::{ActionKind, MoveReason, SubActionDetail, VisualStep};

        assert_eq!(MODULE3_LESSONS.len(), 7);
        assert_eq!(MODULE4_LESSONS.len(), 6);
        assert_eq!(MODULE5_LESSONS.len(), 8);
        assert_eq!(lessons_for_chapter(BootcampChapterKey::Board).len(), 7);
        assert_eq!(lessons_for_chapter(BootcampChapterKey::Summoning).len(), 6);
        assert_eq!(lessons_for_chapter(BootcampChapterKey::Rulings).len(), 8);
        assert_eq!(BootcampProgress::total_trackable_lessons(), 38);
        assert_eq!(TEMPORAL_BADGE_LEGEND.len(), 13);
        assert_eq!(SUMMONING_MECHANICS.len(), 4);
        assert_eq!(BOARD_SPOTLIGHT_SCENARIOS.len(), 6);
        assert_eq!(REMOVAL_PROOF_CARDS.len(), 8);
        assert_eq!(PROTECTION_FLOODGATE_CARDS.len(), 6);

        // Reconciled 1-to-1 rung badges with removal-hierarchy.svg (RUNG 1..RUNG 6)
        let expected_rungs = [
            "RUNG 1", "RUNG 1", "RUNG 2", "RUNG 3", "RUNG 3", "RUNG 4", "RUNG 5", "RUNG 6",
        ];
        let actual_rungs: Vec<&str> = REMOVAL_PROOF_CARDS.iter().map(|r| r.rung).collect();
        assert_eq!(
            actual_rungs.as_slice(),
            &expected_rungs,
            "REMOVAL_PROOF_CARDS rung badges must match removal-hierarchy.svg 1-to-1"
        );

        for lesson in MODULE3_LESSONS
            .iter()
            .chain(MODULE4_LESSONS.iter())
            .chain(MODULE5_LESSONS.iter())
        {
            assert!(!lesson.slug.is_empty());
            assert!(!lesson.code.is_empty());
            assert!(!lesson.title.is_empty());
            assert!(!lesson.short_title.is_empty());
            assert!(
                rich_spans_has_non_empty_text(lesson.why_it_matters),
                "Lesson {} missing why_it_matters",
                lesson.code
            );
            assert!(
                !lesson.walkthrough.is_empty(),
                "Lesson {} must have >= 1 walkthrough block",
                lesson.code
            );
            assert!(
                rich_spans_has_non_empty_text(lesson.common_mistake),
                "Lesson {} missing common_mistake",
                lesson.code
            );
            assert!(
                rich_spans_has_non_empty_text(lesson.golden_takeaway),
                "Lesson {} missing golden_takeaway",
                lesson.code
            );
        }

        let index = CardIndex::cached_corpus_index();

        // 1. All 6 Live Duel Board Spotlight scenarios MUST compile cleanly, resolve to a concrete
        //    opening stop via `resolve_effect_entry_selection_at_stop`, and lock in the exact
        //    opening mechanics for Tab 5 (Temp. Banish) and Tab 6 (Column S/T Negate)!
        for scenario in BOARD_SPOTLIGHT_SCENARIOS.iter() {
            let card = index.get_card(scenario.card_id).unwrap_or_else(|| {
                panic!(
                    "Spotlight scenario `{}` card ID {} missing from cards-index.bin",
                    scenario.id, scenario.card_id
                )
            });
            let doc = Rc::new(ygo_psct_core::compile_card(card, Some(index)));
            let visual_steps_vec: Vec<VisualStep> =
                doc.all_visual_steps().into_iter().cloned().collect();
            assert!(
                !visual_steps_vec.is_empty(),
                "Spotlight scenario `{}` (`{}` #{}) must emit non-empty visual_steps",
                scenario.id,
                card.name,
                scenario.card_id
            );
            let visual_steps: Rc<[VisualStep]> = Rc::from(visual_steps_vec);

            let gist = Rc::new(extract_card_gist(card, &doc, &visual_steps));
            let link_markers = card
                .card_type
                .contains(CardType::LINK)
                .then(|| LinkMarkers::from_bits_truncate(card.def as u32));
            let cache = RefCell::new(None);
            let meta = crate::components::duel_board::resolve_or_compute_board_meta_cached(
                &cache,
                Some(&doc),
                Some(&gist),
                &visual_steps,
                Some(card.card_type),
                link_markers,
            );
            let tab = meta
                .actionable_tabs
                .get(scenario.initial_effect_index)
                .unwrap_or_else(|| {
                    panic!(
                        "Spotlight scenario `{}` initial_effect_index {} out of bounds (tabs={})",
                        scenario.id,
                        scenario.initial_effect_index,
                        meta.actionable_tabs.len()
                    )
                });
            let entry = crate::components::duel_board::resolve_effect_entry_selection_at_stop(
                &visual_steps,
                &meta.modal_groups,
                Some(tab.block_span),
                tab.step_start,
                tab.step_count,
                scenario.initial_stop_offset,
            );
            let (step_idx, step_len) = entry.entry_frame().unwrap_or_else(|| {
                panic!(
                    "Spotlight scenario `{}` failed to resolve an opening Frame stop",
                    scenario.id
                )
            });
            let frame_slice = &visual_steps[step_idx..step_idx + step_len];

            if scenario.id == "boomerang" {
                assert!(
                    frame_slice.iter().any(|s| {
                        s.action == ActionKind::Move
                            && s.move_reason == Some(MoveReason::Banish)
                            && s.sub_detail == SubActionDetail::TemporaryBanishUntilEndPhase
                    }),
                    "Tab 5 (S:P Little Knight) must open directly on TemporaryBanishUntilEndPhase (got: {frame_slice:?})"
                );
            }
            if scenario.id == "column" {
                let prior = &visual_steps[tab.step_start..step_idx];
                let has_col_negate = frame_slice.iter().enumerate().any(|(i, s)| {
                    let route = resolve_step_zone_route_with_full_context(
                        s,
                        false,
                        Some(card.card_type),
                        prior,
                        &frame_slice[..i],
                    );
                    is_column_negate_step(s, &route, prior, &frame_slice[..i])
                });
                assert!(
                    has_col_negate,
                    "Tab 6 (Infinite Impermanence) must open directly on Column S/T Negate step (got: {frame_slice:?})"
                );
            }
            let _ = Rc::clone(&meta);
        }

        // 2. Every Module 03, 04, and 05 proof/reference card MUST exist and compile cleanly.
        let mut card_ids: Vec<u32> = Vec::new();
        card_ids.extend(SUMMONING_MECHANICS.iter().map(|m| m.card_id));
        card_ids.extend(MODULE3_SETUP_PROOFS.iter().map(|p| p.card_id));
        card_ids.extend(MODULE3_BATTLE_PROOFS.iter().map(|p| p.card_id));
        card_ids.extend(MODULE3_RITUAL_PROOFS.iter().map(|p| p.card_id));
        card_ids.extend(MODULE4_ED_PROOFS.iter().map(|p| p.card_id));
        card_ids.extend(MODULE4_FUSION_PROOFS.iter().map(|p| p.card_id));
        card_ids.extend(MODULE4_SYNCHRO_PROOFS.iter().map(|p| p.card_id));
        card_ids.extend(MODULE4_XYZ_PROOFS.iter().map(|p| p.card_id));
        card_ids.extend(MODULE4_LINK_PROOFS.iter().map(|p| p.card_id));
        card_ids.extend(MODULE4_PENDULUM_PROOFS.iter().map(|p| p.card_id));
        card_ids.extend(REMOVAL_PROOF_CARDS.iter().map(|r| r.card_id));
        card_ids.extend(PROTECTION_FLOODGATE_CARDS.iter().map(|p| p.card_id));
        card_ids.extend(
            HANDTRAP_ROLE_CARDS
                .iter()
                .flat_map(|r| r.examples.iter().map(|&(_, id)| id)),
        );
        card_ids.extend(MODULE5_HANDTRAP_COUNTER_PROOFS.iter().map(|p| p.card_id));
        card_ids.extend(MODULE5_OPT_PROOFS.iter().map(|p| p.card_id));
        card_ids.extend(MODULE5_ACTIVATION_EFFECT_PROOFS.iter().map(|p| p.card_id));
        card_ids.extend(MODULE5_SUMMON_NEGATE_PROOFS.iter().map(|p| p.card_id));
        card_ids.extend(MODULE5_STATE_RESET_PROOFS.iter().map(|p| p.card_id));
        card_ids.push(RITUAL_EXAMPLE_CARD_ID);

        for cid in card_ids {
            let card = index.get_card(cid).unwrap_or_else(|| {
                panic!("Module 03/04/05 card ID {cid} missing from cards-index.bin")
            });
            let doc = ygo_psct_core::compile_card(card, Some(index));
            assert!(
                !doc.monster_blocks.is_empty() || !doc.pendulum_blocks.is_empty(),
                "Module 03/04/05 card `{}` ({cid}) must compile into non-empty AST blocks",
                card.name
            );
        }
    }

    #[test]
    fn glossary_dataset_integrity_uniqueness_and_corpus_cards() {
        assert_eq!(GLOSSARY_TERMS.len(), 140);
        assert_eq!(
            item_count_label_for_chapter(BootcampChapterKey::Glossary),
            format!("{} Terms", GLOSSARY_TERMS.len())
        );

        let mut seen_ids = std::collections::HashSet::new();
        let index = CardIndex::cached_corpus_index();
        for term in GLOSSARY_TERMS {
            assert!(
                seen_ids.insert(term.id),
                "Duplicate glossary term id `{}`",
                term.id
            );
            assert!(
                term.category != GlossaryCategory::All,
                "Glossary term `{}` must belong to a concrete category, not All",
                term.id
            );
            let word_count = term.summary.split_whitespace().count();
            assert!(
                word_count <= 28,
                "Glossary term `{}` summary exceeds 28 words ({word_count} words): {}",
                term.id,
                term.summary
            );
            if let Some((rel_chapter, rel_slug)) = term.related_lesson {
                assert!(
                    lesson_meta_by_slug(rel_chapter, rel_slug).is_some(),
                    "Glossary term `{}` related_lesson `{}/{}` does not resolve to a valid lesson",
                    term.id,
                    rel_chapter.slug(),
                    rel_slug
                );
            }
            if let Some(cid) = term.example_card_id {
                let card = index.get_card(cid).unwrap_or_else(|| {
                    panic!(
                        "Glossary term `{}` example_card_id {cid} missing from cards-index.bin",
                        term.id
                    )
                });
                let doc = ygo_psct_core::compile_card(card, Some(index));
                assert!(
                    !doc.monster_blocks.is_empty() || !doc.pendulum_blocks.is_empty(),
                    "Glossary term `{}` example card `{}` ({cid}) must compile cleanly",
                    term.id,
                    card.name
                );
            }
        }

        // Category counts must sum cleanly to total.
        let sum_concrete: usize = GlossaryCategory::ALL
            .iter()
            .copied()
            .filter(|&c| c != GlossaryCategory::All)
            .map(count_glossary_terms_in_category)
            .sum();
        assert_eq!(
            sum_concrete,
            count_glossary_terms_in_category(GlossaryCategory::All)
        );

        let control_take = GLOSSARY_TERMS
            .iter()
            .find(|t| t.id == "control-take")
            .expect("control-take glossary entry must exist");
        assert_eq!(
            control_take.related_lesson,
            Some((BootcampChapterKey::Rulings, "leaves-field-trigger-location"))
        );
        assert!(
            GLOSSARY_TERMS.iter().any(|t| {
                t.related_lesson == Some((BootcampChapterKey::Rulings, "summon-negation-windows"))
            }),
            "Lesson 5.7 (summon-negation-windows) must have at least one linked glossary term"
        );
    }

    #[test]
    fn glossary_search_and_category_filtering_invariants() {
        let required_queries: &[(&str, &str)] = &[
            ("dump", "dump"),
            ("foolish", "dump"),
            ("spin", "spin"),
            ("return to deck", "spin"),
            ("deck spin", "spin"),
            ("bounce", "bounce"),
            ("pop", "pop"),
            ("mill", "mill"),
            ("omni-negate", "omni-negate"),
            ("hand trap", "hand-trap"),
            ("fizzle", "fizzle"),
            ("mst negates", "fizzle"),
            ("floodgate", "floodgate"),
            ("hopt", "hopt-soft-opt"),
            ("ss", "ss-self"),
            ("ed", "extra-deck"),
            ("emz", "mmz-emz"),
            ("towers", "unaffected"),
            ("kaiju", "tribute-removal"),
            ("boomerang", "temp-banish"),
            ("eot", "eot-expiry"),
            ("unrespondable", "unrespondable"),
            ("book", "book-of-moon"),
            ("column", "monster-negate"),
            ("damage step", "turn-phases-shorthand"),
            ("chain block", "chain-block"),
            ("segoc", "segoc"),
            ("overlay", "overlay"),
            ("link climb", "link-climb"),
            ("co-link", "co-link"),
            ("pendulum scale", "pendulum-scale"),
            ("nomi", "proper-summon"),
            ("floater", "floater"),
            ("banlist", "banlist"),
            ("owner", "owner-vs-controller"),
            ("discard vs", "discard-vs-send"),
            ("summon negation", "summon-negation-window"),
            ("trigger location", "trigger-location"),
            ("synchro climb", "synchro-climb"),
            ("u-link", "co-link"),
            ("extra link", "co-link"),
        ];

        for &(query, expected_id) in required_queries {
            let results = filter_glossary_terms(query, GlossaryCategory::All);
            assert!(
                results.iter().any(|t| t.id == expected_id),
                "Query `{query}` must match glossary term `{expected_id}` (got {:?})",
                results.iter().map(|t| t.id).collect::<Vec<_>>()
            );
        }

        // Category + search narrowing works cleanly.
        let dump_in_adv = filter_glossary_terms("dump", GlossaryCategory::Advantage);
        assert!(dump_in_adv.iter().any(|t| t.id == "dump"));
        let dump_in_removal = filter_glossary_terms("dump", GlossaryCategory::Removal);
        assert!(dump_in_removal.is_empty());

        // Nonsense query returns empty slice cleanly.
        assert!(filter_glossary_terms("zzz_no_such_ygo_term", GlossaryCategory::All).is_empty());
    }

    #[test]
    fn plain_english_copy_defines_psct_only_in_lesson_1_3() {
        let has_psct = |s: &str| s.to_ascii_lowercase().contains("psct");

        for ch in BOOTCAMP_CHAPTERS.iter() {
            assert!(
                !has_psct(ch.title) && !has_psct(ch.short_title) && !has_psct(ch.subtitle),
                "Chapter {} should use plain English without PSCT jargon",
                ch.number
            );
            assert!(!item_count_label_for_chapter(ch.key).is_empty());
        }

        let all_lessons = MODULE1_LESSONS
            .iter()
            .chain(MODULE2_LESSONS.iter())
            .chain(MODULE3_LESSONS.iter())
            .chain(MODULE4_LESSONS.iter())
            .chain(MODULE5_LESSONS.iter());

        let mut found_definition_in_1_3 = false;
        for lesson in all_lessons {
            let mut appears = has_psct(lesson.title) || has_psct(lesson.short_title);
            let mut why_text = String::new();
            visit_rich_spans_text(lesson.why_it_matters, &mut |s| {
                if has_psct(s) {
                    appears = true;
                }
                why_text.push_str(s);
            });
            visit_walkthrough_text(lesson.walkthrough, &mut |s| {
                if has_psct(s) {
                    appears = true;
                }
            });
            visit_rich_spans_text(lesson.common_mistake, &mut |s| {
                if has_psct(s) {
                    appears = true;
                }
            });
            visit_rich_spans_text(lesson.golden_takeaway, &mut |s| {
                if has_psct(s) {
                    appears = true;
                }
            });

            if lesson.code == "1.3" {
                assert!(
                    appears && why_text.contains("Problem-Solving Card Text (PSCT)"),
                    "Lesson 1.3 must define Problem-Solving Card Text (PSCT)"
                );
                found_definition_in_1_3 = true;
            } else {
                assert!(
                    !appears,
                    "Lesson {} ({}) should use plain English instead of PSCT jargon",
                    lesson.code, lesson.title
                );
            }
        }
        assert!(found_definition_in_1_3);

        for preset in PSCT_DISSECTOR_CARDS.iter() {
            let mut prompt_text = String::new();
            visit_rich_spans_text(preset.prompt, &mut |s| prompt_text.push_str(s));
            assert!(
                !has_psct(preset.tab_label)
                    && !has_psct(preset.concept_badge)
                    && !has_psct(&prompt_text),
                "Dissector preset `{}` should use plain English without PSCT jargon",
                preset.tab_label
            );
        }

        for term in GLOSSARY_TERMS.iter() {
            assert!(
                !has_psct(term.term)
                    && !has_psct(term.visual_cue)
                    && !has_psct(term.summary)
                    && !has_psct(term.app_where)
                    && !term.aliases.iter().any(|a| has_psct(a)),
                "Glossary term `{}` should use plain English without PSCT jargon",
                term.id
            );
        }

        for lm in ANATOMY_LANDMARKS
            .iter()
            .chain(SPELL_ANATOMY_LANDMARKS.iter())
            .chain(RITUAL_MONSTER_ANATOMY_LANDMARKS.iter())
        {
            assert!(
                !has_psct(lm.label) && !has_psct(lm.description),
                "Anatomy landmark `{}` should use plain English without PSCT jargon",
                lm.label
            );
        }
    }

    #[test]
    fn anatomy_showcase_cards_and_series10_landmark_bounds_invariants() {
        use ygo_psct_core::types::CardType;

        let index = CardIndex::cached_corpus_index();

        let mon = index
            .get_card(ANATOMY_MONSTER_CARD_ID)
            .expect("Armageddon Knight (28985331) must exist in cards-index.bin");
        assert!(mon.card_type.contains(CardType::MONSTER));
        assert!(mon.card_type.contains(CardType::EFFECT));
        assert!(!mon.card_type.contains(CardType::PENDULUM));
        assert!(!mon.card_type.contains(CardType::LINK));
        assert_eq!(mon.level & 0xff, 4);
        let mon_doc = ygo_psct_core::compile_card(mon, Some(index));
        assert!(!mon_doc.monster_blocks.is_empty());

        let spell = index
            .get_card(ANATOMY_SPELL_CARD_ID)
            .expect("Mystical Space Typhoon (5318639) must exist in cards-index.bin");
        assert!(spell.card_type.contains(CardType::SPELL));
        assert!(spell.card_type.contains(CardType::QUICKPLAY));
        let spell_doc = ygo_psct_core::compile_card(spell, Some(index));
        assert!(!spell_doc.monster_blocks.is_empty());

        let check_landmarks = |suite_name: &str, landmarks: &[AnatomyLandmark]| {
            for (idx, lm) in landmarks.iter().enumerate() {
                assert_eq!(
                    lm.number as usize,
                    idx + 1,
                    "{suite_name} landmark {} numbering mismatch",
                    lm.label
                );
                assert!(lm.w > 0 && lm.h > 0, "{suite_name} zero-size box");
                assert!(
                    lm.x + lm.w <= 813,
                    "{suite_name} landmark {} exceeds width 813",
                    lm.label
                );
                assert!(
                    lm.y + lm.h <= 1185,
                    "{suite_name} landmark {} exceeds height 1185",
                    lm.label
                );
                assert!(
                    lm.pin_x <= 813 && lm.pin_y <= 1185,
                    "{suite_name} landmark {} pin out of bounds",
                    lm.label
                );
                if let Some((sx, sy, sw, sh)) = lm.secondary_rect {
                    assert!(sw > 0 && sh > 0, "{suite_name} secondary_rect zero-size");
                    assert!(
                        sx + sw <= 813 && sy + sh <= 1185,
                        "{suite_name} landmark {} secondary_rect out of 813x1185 bounds",
                        lm.label
                    );
                }
            }
        };

        assert_eq!(ANATOMY_LANDMARKS.len(), 7);
        check_landmarks("ANATOMY_LANDMARKS", &ANATOMY_LANDMARKS);
        assert_eq!(SPELL_ANATOMY_LANDMARKS.len(), 5);
        check_landmarks("SPELL_ANATOMY_LANDMARKS", &SPELL_ANATOMY_LANDMARKS);

        let fusion = index
            .get_card(ANATOMY_FUSION_CARD_ID)
            .expect("Mirrorjade (44146295) must exist in cards-index.bin");
        assert!(fusion.card_type.contains(CardType::FUSION));
        assert!(!ygo_psct_core::compile_card(fusion, Some(index))
            .monster_blocks
            .is_empty());
        assert_eq!(FUSION_ANATOMY_LANDMARKS.len(), 7);
        check_landmarks("FUSION_ANATOMY_LANDMARKS", &FUSION_ANATOMY_LANDMARKS);
        assert!(
            FUSION_ANATOMY_LANDMARKS[2].x > 250,
            "Fusion Level stars must be right-aligned"
        );

        let ritual = index
            .get_card(ANATOMY_RITUAL_MONSTER_CARD_ID)
            .expect("Sauravis (4810828) must exist in cards-index.bin");
        assert!(ritual.card_type.contains(CardType::MONSTER));
        assert!(ritual.card_type.contains(CardType::RITUAL));
        assert_eq!(ritual.level & 0xff, 7);
        assert!(!ygo_psct_core::compile_card(ritual, Some(index))
            .monster_blocks
            .is_empty());
        assert_eq!(RITUAL_MONSTER_ANATOMY_LANDMARKS.len(), 7);
        check_landmarks(
            "RITUAL_MONSTER_ANATOMY_LANDMARKS",
            &RITUAL_MONSTER_ANATOMY_LANDMARKS,
        );
        assert!(
            RITUAL_MONSTER_ANATOMY_LANDMARKS[2].x > 250,
            "Ritual Level stars must be right-aligned"
        );

        let synchro = index
            .get_card(ANATOMY_SYNCHRO_CARD_ID)
            .expect("Chixiao (69248256) must exist in cards-index.bin");
        assert!(synchro.card_type.contains(CardType::SYNCHRO));
        assert!(!ygo_psct_core::compile_card(synchro, Some(index))
            .monster_blocks
            .is_empty());
        assert_eq!(SYNCHRO_ANATOMY_LANDMARKS.len(), 6);
        check_landmarks("SYNCHRO_ANATOMY_LANDMARKS", &SYNCHRO_ANATOMY_LANDMARKS);
        assert!(
            SYNCHRO_ANATOMY_LANDMARKS[1].x > 250,
            "Synchro Level stars must be right-aligned"
        );

        let xyz = index
            .get_card(ANATOMY_XYZ_CARD_ID)
            .expect("Dingirsu (93854893) must exist in cards-index.bin");
        assert!(xyz.card_type.contains(CardType::XYZ));
        assert!(!ygo_psct_core::compile_card(xyz, Some(index))
            .monster_blocks
            .is_empty());
        assert_eq!(XYZ_ANATOMY_LANDMARKS.len(), 6);
        check_landmarks("XYZ_ANATOMY_LANDMARKS", &XYZ_ANATOMY_LANDMARKS);
        assert!(
            XYZ_ANATOMY_LANDMARKS[1].x < 120,
            "Xyz Rank stars must be strictly left-aligned (x < 120)"
        );

        let link = index
            .get_card(ANATOMY_LINK_CARD_ID)
            .expect("Knightmare Unicorn (38342335) must exist in cards-index.bin");
        assert!(link.card_type.contains(CardType::LINK));
        assert!(!ygo_psct_core::compile_card(link, Some(index))
            .monster_blocks
            .is_empty());
        assert_eq!(LINK_ANATOMY_LANDMARKS.len(), 6);
        check_landmarks("LINK_ANATOMY_LANDMARKS", &LINK_ANATOMY_LANDMARKS);

        let check_extra_deck_text_box_seam =
            |suite_name: &str, landmarks: &[AnatomyLandmark], line1_idx: usize, expected_h: u32| {
                let line1 = landmarks[line1_idx];
                let effect_box = landmarks[line1_idx + 1];
                let stats_box = landmarks[line1_idx + 2];
                assert_eq!(
                    (line1.y, line1.h, line1.pin_x, line1.pin_y),
                    (916, expected_h, 776, 927),
                    "{suite_name} Line 1 Material Recipe must tightly frame 916..{} with right-edge pin (776, 927) clearing x=62..751 lore box",
                    916 + expected_h
                );
                assert_eq!(
                    effect_box.y,
                    line1.y + line1.h,
                    "{suite_name} Effect Box must start flush at Line 1 bottom with zero gap/overlap"
                );
                assert_eq!(
                    effect_box.y + effect_box.h,
                    stats_box.y,
                    "{suite_name} Effect Box must end flush at ATK/DEF/LINK top (1074)"
                );
            };
        check_extra_deck_text_box_seam(
            "FUSION_ANATOMY_LANDMARKS",
            &FUSION_ANATOMY_LANDMARKS,
            4,
            22,
        );
        check_extra_deck_text_box_seam(
            "SYNCHRO_ANATOMY_LANDMARKS",
            &SYNCHRO_ANATOMY_LANDMARKS,
            3,
            22,
        );
        check_extra_deck_text_box_seam("XYZ_ANATOMY_LANDMARKS", &XYZ_ANATOMY_LANDMARKS, 3, 20);
        check_extra_deck_text_box_seam("LINK_ANATOMY_LANDMARKS", &LINK_ANATOMY_LANDMARKS, 3, 20);

        let pendulum = index
            .get_card(ANATOMY_PENDULUM_CARD_ID)
            .expect("Odd-Eyes Pendulum Dragon (16178681) must exist in cards-index.bin");
        assert!(pendulum.card_type.contains(CardType::PENDULUM));
        let pend_doc = ygo_psct_core::compile_card(pendulum, Some(index));
        assert!(!pend_doc.monster_blocks.is_empty() && !pend_doc.pendulum_blocks.is_empty());
        assert_eq!(PENDULUM_ANATOMY_LANDMARKS.len(), 7);
        check_landmarks("PENDULUM_ANATOMY_LANDMARKS", &PENDULUM_ANATOMY_LANDMARKS);
        assert!(
            PENDULUM_ANATOMY_LANDMARKS[1].x > 250,
            "Pendulum Level stars must be right-aligned"
        );
        assert_eq!(
            (
                XYZ_ANATOMY_LANDMARKS[1].pin_x,
                XYZ_ANATOMY_LANDMARKS[1].pin_y
            ),
            (536, 166),
            "Xyz Rank 8 Pin 2 must sit right of all 8 left-aligned Rank stars"
        );
        assert_eq!(
            (
                LINK_ANATOMY_LANDMARKS[5].x,
                LINK_ANATOMY_LANDMARKS[5].w,
                LINK_ANATOMY_LANDMARKS[5].pin_x,
                LINK_ANATOMY_LANDMARKS[5].pin_y
            ),
            (642, 116, 776, 1095),
            "Link Landmark 6 must tightly frame LINK-3 without covering ATK/2200"
        );
        for (suite, lm) in [
            ("ANATOMY_LANDMARKS", ANATOMY_LANDMARKS[2]),
            ("FUSION_ANATOMY_LANDMARKS", FUSION_ANATOMY_LANDMARKS[2]),
            ("SYNCHRO_ANATOMY_LANDMARKS", SYNCHRO_ANATOMY_LANDMARKS[1]),
            ("PENDULUM_ANATOMY_LANDMARKS", PENDULUM_ANATOMY_LANDMARKS[1]),
        ] {
            assert_eq!(
                (lm.pin_x, lm.pin_y),
                (766, 166),
                "{suite} Level Star pin must clear rightmost star at (766, 166)"
            );
        }
        assert!(
            PENDULUM_ANATOMY_LANDMARKS[2].secondary_rect.is_some(),
            "Pendulum Scale Diamonds landmark must declare secondary_rect for Right Scale"
        );
    }

    #[test]
    fn resolve_lesson_index_matches_slugs_and_falls_back_safely() {
        for chapter in BootcampChapterKey::ALL {
            assert_eq!(resolve_lesson_index(chapter, None), 0);
            assert_eq!(resolve_lesson_index(chapter, Some("nonexistent-slug")), 0);
            for (expected_idx, lesson) in lessons_for_chapter(chapter).iter().enumerate() {
                assert_eq!(
                    resolve_lesson_index(chapter, Some(lesson.slug)),
                    expected_idx,
                    "Slug `{}` in `{}` should resolve to index {expected_idx}",
                    lesson.slug,
                    chapter.slug()
                );
            }
        }
    }

    #[test]
    fn rich_span_cards_and_lesson_links_are_valid() {
        use ygo_psct_core::types::CardType;

        let index = CardIndex::cached_corpus_index();
        let mut card_count = 0usize;
        let mut link_count = 0usize;

        for chapter in BootcampChapterKey::ALL {
            for lesson in lessons_for_chapter(chapter) {
                let mut check_span = |span: &RichSpan| match span {
                    RichSpan::Card { name, card_id } => {
                        card_count += 1;
                        assert!(!name.trim().is_empty(), "Empty RichSpan::Card name");
                        let card = index.get_card(*card_id).unwrap_or_else(|| {
                            panic!(
                                "Lesson {} RichSpan::Card `{name}` ({card_id}) missing from cards-index.bin",
                                lesson.code
                            )
                        });
                        if chapter == BootcampChapterKey::Anatomy {
                            assert!(
                                !card.card_type.contains(CardType::PENDULUM)
                                    && !card.card_type.contains(CardType::LINK),
                                "Module 01 lesson {} must not mention Pendulum/Link card `{name}` ({card_id})",
                                lesson.code
                            );
                        }
                    }
                    RichSpan::LessonLink {
                        label,
                        chapter: target_ch,
                        lesson: target_slug,
                    } => {
                        link_count += 1;
                        assert!(!label.trim().is_empty(), "Empty RichSpan::LessonLink label");
                        assert!(
                            resolve_canonical_lesson_slug(*target_ch, target_slug).is_some(),
                            "Lesson {} RichSpan::LessonLink target `{}/{}` does not resolve",
                            lesson.code,
                            target_ch.slug(),
                            target_slug
                        );
                    }
                    RichSpan::Quote(tokens) => {
                        assert!(
                            !tokens.is_empty(),
                            "Lesson {} contains empty RichSpan::Quote",
                            lesson.code
                        );
                    }
                    _ => {}
                };

                visit_rich_spans(lesson.why_it_matters, &mut check_span);
                visit_walkthrough_spans(lesson.walkthrough, &mut check_span);
                visit_rich_spans(lesson.common_mistake, &mut check_span);
                visit_rich_spans(lesson.golden_takeaway, &mut check_span);
            }
        }

        assert!(card_count > 0, "Expected at least one RichSpan::Card");
        assert!(link_count > 0, "Expected at least one RichSpan::LessonLink");
    }

    #[test]
    fn cross_module_lesson_links_coverage_and_code_parity() {
        use std::collections::HashSet;

        let index = CardIndex::cached_corpus_index();
        for cid in [
            59438930u32,
            94145021,
            24508238,
            33854624,
            65681983,
            24224830,
        ] {
            let card = index
                .get_card(cid)
                .unwrap_or_else(|| panic!("Expected card ID {cid} in cards-index.bin"));
            let doc = ygo_psct_core::compile_card(card, Some(index));
            assert!(
                !doc.monster_blocks.is_empty() || !doc.pendulum_blocks.is_empty(),
                "Card `{}` ({cid}) must compile cleanly",
                card.name
            );
        }

        let teaching_chapters = [
            BootcampChapterKey::Anatomy,
            BootcampChapterKey::Chains,
            BootcampChapterKey::Board,
            BootcampChapterKey::Summoning,
            BootcampChapterKey::Rulings,
        ];
        let mut total_lessons = 0usize;
        let mut cross_module_links = 0usize;
        let mut chapters_with_outgoing = HashSet::new();
        let mut chapters_with_incoming = HashSet::new();

        for ch in teaching_chapters {
            for lesson in lessons_for_chapter(ch) {
                total_lessons += 1;
                let mut lesson_link_count = 0usize;
                let mut inspect_span = |span: &RichSpan| {
                    if let RichSpan::LessonLink {
                        label,
                        chapter: target_ch,
                        lesson: target_slug,
                    } = span
                    {
                        lesson_link_count += 1;
                        assert!(
                            !(*target_ch == ch && *target_slug == lesson.slug),
                            "Lesson {} (`{}`) must not link to itself",
                            lesson.code,
                            lesson.slug
                        );
                        let target_meta = lesson_meta_by_slug(*target_ch, target_slug)
                            .unwrap_or_else(|| {
                                panic!(
                                    "Lesson {} link target `{}/{}` did not resolve",
                                    lesson.code,
                                    target_ch.slug(),
                                    target_slug
                                )
                            });

                        // If label contains `(X.Y)`, X.Y must match target_meta.code exactly
                        let mut rest = *label;
                        while let Some(open) = rest.find('(') {
                            let after_open = &rest[open + 1..];
                            if let Some(close) = after_open.find(')') {
                                let inner = &after_open[..close];
                                if let Some((maj, min)) = inner.split_once('.') {
                                    if !maj.is_empty()
                                        && !min.is_empty()
                                        && maj.chars().all(|c| c.is_ascii_digit())
                                        && min.chars().all(|c| c.is_ascii_digit())
                                    {
                                        assert_eq!(
                                            inner, target_meta.code,
                                            "Lesson {} link label `{label}` cites ({inner}) but target `{}/{}` has code {}",
                                            lesson.code,
                                            target_ch.slug(),
                                            target_slug,
                                            target_meta.code
                                        );
                                    }
                                }
                                rest = &after_open[close + 1..];
                            } else {
                                break;
                            }
                        }

                        if *target_ch != ch {
                            cross_module_links += 1;
                            chapters_with_outgoing.insert(ch);
                            chapters_with_incoming.insert(*target_ch);
                        }
                    }
                };

                visit_rich_spans(lesson.why_it_matters, &mut inspect_span);
                visit_walkthrough_spans(lesson.walkthrough, &mut inspect_span);
                visit_rich_spans(lesson.common_mistake, &mut inspect_span);
                visit_rich_spans(lesson.golden_takeaway, &mut inspect_span);

                assert!(
                    lesson_link_count >= 1,
                    "Lesson {} (`{}`) must have >= 1 RichSpan::LessonLink",
                    lesson.code,
                    lesson.slug
                );
            }
        }

        assert_eq!(
            total_lessons, 38,
            "Expected 38 total lessons across Modules 01–05"
        );
        assert!(
            cross_module_links >= 25,
            "Expected >= 25 cross-module links total (got {cross_module_links})"
        );
        for ch in teaching_chapters {
            assert!(
                chapters_with_outgoing.contains(&ch),
                "Module {} must have outgoing cross-module links",
                ch.slug()
            );
            assert!(
                chapters_with_incoming.contains(&ch),
                "Module {} must have incoming cross-module links",
                ch.slug()
            );
        }
    }

    #[test]
    fn bootcamp_progress_encode_decode_roundtrip_and_invalid_tolerance() {
        let mut progress = BootcampProgress::default();
        assert_eq!(progress.total_visited(), 0);
        assert_eq!(progress.last_visited, None);

        progress.record_visit(BootcampChapterKey::Anatomy, "reading-a-monster");
        progress.record_visit(BootcampChapterKey::Chains, "chains-lifo");
        // Duplicate visit should not inflate count
        progress.record_visit(BootcampChapterKey::Anatomy, "reading-a-monster");
        // Invalid slug should be ignored safely
        progress.record_visit(BootcampChapterKey::Anatomy, "does-not-exist");

        assert_eq!(progress.total_visited(), 2);
        assert_eq!(
            progress.last_visited,
            Some((BootcampChapterKey::Anatomy, "reading-a-monster"))
        );
        assert!(progress.is_visited(BootcampChapterKey::Anatomy, "reading-a-monster"));
        assert!(progress.is_visited(BootcampChapterKey::Chains, "chains-lifo"));
        assert!(!progress.is_visited(BootcampChapterKey::Chains, "missing"));
        assert_eq!(
            progress.visited_count_for_chapter(BootcampChapterKey::Anatomy),
            1
        );
        assert_eq!(
            progress.visited_count_for_chapter(BootcampChapterKey::Chains),
            1
        );

        let encoded = progress.encode();
        let decoded = BootcampProgress::decode(&encoded);
        assert_eq!(decoded, progress);

        // Stale/corrupted entries are skipped without panicking
        let dirty = BootcampProgress::decode(
            "v1;last=anatomy/deleted-old-slug;visited=bogus/x,anatomy/reading-a-monster,chains/stale,chains/chains-lifo,anatomy/reading-a-monster",
        );
        assert_eq!(dirty.last_visited, None);
        assert_eq!(dirty.total_visited(), 2);
        assert!(dirty.is_visited(BootcampChapterKey::Anatomy, "reading-a-monster"));
        assert!(dirty.is_visited(BootcampChapterKey::Chains, "chains-lifo"));

        // Completely invalid format yields empty default
        assert_eq!(
            BootcampProgress::decode("corrupted"),
            BootcampProgress::default()
        );
        assert_eq!(BootcampProgress::decode(""), BootcampProgress::default());
    }

    #[test]
    fn search_bootcamp_hub_matches_lessons_and_glossary() {
        assert!(search_bootcamp_hub("").lessons.is_empty());
        assert!(search_bootcamp_hub("   ").glossary.is_empty());

        let chain_hits = search_bootcamp_hub("LIFO");
        assert!(chain_hits
            .lessons
            .iter()
            .any(|&(ch, l)| ch == BootcampChapterKey::Chains && l.slug == "chains-lifo"));

        let cb_hits = search_bootcamp_hub("chain block");
        assert_eq!(
            cb_hits.lessons.first().map(|&(ch, l)| (ch, l.slug)),
            Some((BootcampChapterKey::Chains, "chain-blocking-segoc"))
        );
        assert!(cb_hits.glossary.iter().any(|g| g.id == "chain-block"));

        let tgt_hits = search_bootcamp_hub("targeting");
        assert_eq!(
            tgt_hits.lessons.first().map(|&(ch, l)| (ch, l.slug)),
            Some((BootcampChapterKey::Anatomy, "targeting-vs-nontargeting"))
        );

        let xyz_hits = search_bootcamp_hub("xyz");
        assert_eq!(
            xyz_hits.lessons.first().map(|&(ch, l)| (ch, l.slug)),
            Some((BootcampChapterKey::Summoning, "xyz-overlay-materials"))
        );

        let spin_hits = search_bootcamp_hub("spin");
        assert!(spin_hits.glossary.iter().any(|g| g.id == "spin"));

        let omni_hits = search_bootcamp_hub("omni-negate");
        assert!(omni_hits.glossary.iter().any(|g| g.id == "omni-negate"));

        let none_hits = search_bootcamp_hub("zzz_no_such_bootcamp_query");
        assert!(none_hits.lessons.is_empty());
        assert!(none_hits.glossary.is_empty());
    }

    #[test]
    fn inline_board_demo_scenarios_compile_and_respect_module01_rules() {
        use std::cell::RefCell;
        use std::rc::Rc;
        use ygo_psct_core::gist::extract_card_gist;
        use ygo_psct_core::types::{CardType, LinkMarkers};
        use ygo_psct_core::visualizer::VisualStep;

        let index = CardIndex::cached_corpus_index();
        let all_suites: &[(&str, bool, &[BoardSpotlightScenario])] = &[
            (
                "INLINE_BOARD_COST_VS_EFFECT",
                true,
                &INLINE_BOARD_COST_VS_EFFECT,
            ),
            ("INLINE_BOARD_TARGETING", true, &INLINE_BOARD_TARGETING),
            ("INLINE_BOARD_XYZ_OVERLAY", false, &INLINE_BOARD_XYZ_OVERLAY),
            ("INLINE_BOARD_FLOODGATES", false, &INLINE_BOARD_FLOODGATES),
            ("INLINE_BOARD_HAND_TRAPS", false, &INLINE_BOARD_HAND_TRAPS),
        ];

        for &(suite_name, is_module_1, scenarios) in all_suites {
            assert!(!scenarios.is_empty(), "{suite_name} must not be empty");
            for scenario in scenarios {
                let card = index.get_card(scenario.card_id).unwrap_or_else(|| {
                    panic!(
                        "{suite_name} scenario `{}` card ID {} missing from cards-index.bin",
                        scenario.id, scenario.card_id
                    )
                });
                if is_module_1 {
                    assert!(
                        !card.card_type.contains(CardType::PENDULUM)
                            && !card.card_type.contains(CardType::LINK),
                        "{suite_name} (Module 01) must NOT contain Pendulum/Link card `{}` ({})",
                        card.name,
                        scenario.card_id
                    );
                }
                let doc = Rc::new(ygo_psct_core::compile_card(card, Some(index)));
                let steps_vec: Vec<VisualStep> =
                    doc.all_visual_steps().into_iter().cloned().collect();
                assert!(
                    !steps_vec.is_empty(),
                    "{suite_name} scenario `{}` (`{}`) must emit non-empty visual_steps",
                    scenario.id,
                    card.name
                );
                let visual_steps: Rc<[VisualStep]> = Rc::from(steps_vec);
                let gist = Rc::new(extract_card_gist(card, &doc, &visual_steps));
                let link_markers = card
                    .card_type
                    .contains(CardType::LINK)
                    .then(|| LinkMarkers::from_bits_truncate(card.def as u32));
                let cache = RefCell::new(None);
                let meta = crate::components::duel_board::resolve_or_compute_board_meta_cached(
                    &cache,
                    Some(&doc),
                    Some(&gist),
                    &visual_steps,
                    Some(card.card_type),
                    link_markers,
                );
                let tab = meta
                    .actionable_tabs
                    .get(scenario.initial_effect_index)
                    .unwrap_or_else(|| {
                        panic!(
                            "{suite_name} scenario `{}` initial_effect_index {} out of bounds (tabs={})",
                            scenario.id,
                            scenario.initial_effect_index,
                            meta.actionable_tabs.len()
                        )
                    });
                let entry = crate::components::duel_board::resolve_effect_entry_selection_at_stop(
                    &visual_steps,
                    &meta.modal_groups,
                    Some(tab.block_span),
                    tab.step_start,
                    tab.step_count,
                    scenario.initial_stop_offset,
                );
                assert!(
                    entry.entry_frame().is_some(),
                    "{suite_name} scenario `{}` failed to resolve an opening Frame stop",
                    scenario.id
                );
            }
        }
    }

    #[test]
    fn audit_tickets_29_30_31_invariants() {
        // 1. Chain Simulator uses Solemn Strike (40605147) with 1500 LP cost (8000 -> 6500).
        assert_eq!(CHAIN_LIFO_CARDS[2].card_id, 40605147);
        assert_eq!(CHAIN_LIFO_CARDS[2].short_name, "Solemn Strike");
        for step in &CHAIN_LIFO_STEPS[2..] {
            assert_eq!(step.lp_state, "6500 (−1500 cost)");
        }

        // 2. All 8 new standalone Glossary entries exist and resolve cleanly.
        let required_new_glossary_ids = [
            "ignition-effect",
            "trigger-effect",
            "quick-effect",
            "starter",
            "extender",
            "board-breaker",
            "archetype",
            "tribute",
        ];
        for id in required_new_glossary_ids {
            assert!(
                GLOSSARY_TERMS.iter().any(|t| t.id == id),
                "Missing required new glossary entry `{id}`"
            );
        }

        // 3. Glossary example card fixes verified.
        let find_term = |id: &str| {
            GLOSSARY_TERMS
                .iter()
                .find(|t| t.id == id)
                .unwrap_or_else(|| panic!("Missing glossary term `{id}`"))
        };
        assert_eq!(find_term("place-in-st").example_card_id, Some(48452496));
        assert_eq!(find_term("stack-top").example_card_id, Some(47222536));
        assert_eq!(find_term("recruit").example_card_id, Some(10802915));
        assert_eq!(find_term("self-lock").example_card_id, Some(1984618));

        // 4. Zero literal punctuation errors (`in MP1Enter`, `!:`) across all lessons.
        let all_lessons = MODULE1_LESSONS
            .iter()
            .chain(MODULE2_LESSONS.iter())
            .chain(MODULE3_LESSONS.iter())
            .chain(MODULE4_LESSONS.iter())
            .chain(MODULE5_LESSONS.iter());
        for lesson in all_lessons {
            let mut full_text = String::new();
            visit_rich_spans_text(lesson.why_it_matters, &mut |s| full_text.push_str(s));
            visit_walkthrough_text(lesson.walkthrough, &mut |s| full_text.push_str(s));
            visit_rich_spans_text(lesson.common_mistake, &mut |s| full_text.push_str(s));
            visit_rich_spans_text(lesson.golden_takeaway, &mut |s| full_text.push_str(s));
            assert!(
                !full_text.contains("in MP1Enter"),
                "Lesson {} still has concatenated 'in MP1Enter'",
                lesson.code
            );
            assert!(
                !full_text.contains("!:"),
                "Lesson {} still has awkward '!:' punctuation",
                lesson.code
            );
        }

        // 5. Bootcamp UI uses 'Common Pitfall' (never 'Common Beginner Mistake') and wires all 30 SVGs.
        let bootcamp_ui_src = include_str!("components/bootcamp.rs");
        assert!(
            !bootcamp_ui_src.contains("Common Beginner Mistake"),
            "bootcamp.rs must use 'Common Pitfall' instead of 'Common Beginner Mistake'"
        );
        // 4. All 2 spatial geometric SVGs and all 30 native responsive HTML/CSS diagram components are wired in bootcamp.rs (Ticket .65), with zero "PSCT" leakage in native diagrams.
        let bootcamp_ui_src = include_str!("components/bootcamp.rs");
        let bootcamp_diag_src = include_str!("components/bootcamp_diagrams.rs");
        assert!(
            !bootcamp_diag_src.to_ascii_lowercase().contains("psct"),
            "bootcamp_diagrams.rs must remain 100% plain English with zero 'PSCT' strings"
        );
        for svg_path in [
            "/bootcamp/playmat-basics.svg",
            "/bootcamp/link-emz-colinking.svg",
        ] {
            assert!(
                bootcamp_ui_src.contains(svg_path),
                "Expected spatial SVG path `{svg_path}` to be referenced in components/bootcamp.rs"
            );
        }
        for native_comp in [
            "SpellTrapTimingDiagram",
            "EffectFormulaDiagram",
            "SemicolonTimelineDiagram",
            "CostSendVsEffectSendDiagram",
            "TargetingCompareDiagram",
            "ChainLitmusDiagram",
            "MonsterEffectTypesDiagram",
            "QuotedNamesBulletsDiagram",
            "SpellSpeedLegalityDiagram",
            "FastEffectTimingDiagram",
            "ChainBlockingDiagram",
            "ResolvingWithoutEffectDiagram",
            "MissingTheTimingDiagram",
            "DuelSetupDiagram",
            "TurnPhasesDiagram",
            "BattleCombatReplayDiagram",
            "MainDeckSummoningDiagram",
            "ExtraDeckRulesDiagram",
            "FusionFlowDiagram",
            "SynchroMathDiagram",
            "XyzOverlayRulesDiagram",
            "PendulumScalesDiagram",
            "RemovalHierarchyDiagram",
            "BossProtectionsDiagram",
            "FloodgatesConditionsDiagram",
            "HandTrapChokepointsDiagram",
            "OptTaxonomyDiagram",
            "ActivationVsEffectDiagram",
            "SummonNegationWindowsDiagram",
            "TriggerStateResetsDiagram",
        ] {
            assert!(
                bootcamp_ui_src.contains(native_comp),
                "Expected native diagram `{native_comp}` to be wired in components/bootcamp.rs"
            );
        }
    }

    #[test]
    fn audit_ticket_33_rules_accuracy_invariants() {
        let find_term = |id: &str| {
            GLOSSARY_TERMS
                .iter()
                .find(|t| t.id == id)
                .unwrap_or_else(|| panic!("Missing glossary term `{id}`"))
        };

        // 1. st-negate (paired with Endymion, 3611830) must cite legal S/T mass removal, not Dark Ruler No More.
        let st_negate = find_term("st-negate");
        assert_eq!(st_negate.example_card_id, Some(3611830));
        assert_eq!(
            st_negate.summary,
            "Specifically negates Spell or Trap cards and effects, protecting your board from mass removal like Raigeki or Evenly Matched."
        );

        // 2. AA-ZEUS proof takeaway must specify "Xyz Monster you control".
        let zeus = MODULE4_XYZ_PROOFS
            .iter()
            .find(|p| p.card_id == 90448279)
            .expect("AA-ZEUS must exist in MODULE4_XYZ_PROOFS");
        assert_eq!(
            zeus.takeaway,
            "Divine Arsenal AA-ZEUS stacks onto any Xyz Monster you control after an Xyz Monster battled this turn, then can detach 2 materials (Quick Effect) to send all other cards on the field to the GY."
        );

        // 3. proper-summon glossary entry must explain both Semi-Nomi and Nomi without overstating revival rules.
        let proper_summon = find_term("proper-summon");
        assert_eq!(
            proper_summon.summary,
            "Extra Deck, Ritual, and Main Deck 'Must first be...' (Semi-Nomi) monsters need a proper summon before GY/Banishment revival; 'Must be...' (Nomi) cannot be revived normally."
        );
    }

    #[test]
    fn audit_ticket_35_scope_emz_and_tone_invariants() {
        let bootcamp_ui_src = include_str!("components/bootcamp.rs");

        // 1. Out-of-scope Formats & Copy Limits and Mentions "Card Name" vs Archetype blocks must be removed from Lesson 1.1.
        for forbidden in [
            "COPY LIMITS",
            "TCG · OCG · MD",
            "Archetype Name Aliases",
            "bootcamp-deepdive",
        ] {
            assert!(
                !bootcamp_ui_src.contains(forbidden),
                "Out-of-scope Lesson 1.1 snippet `{forbidden}` must not appear in components/bootcamp.rs"
            );
        }

        // 2. Playmat Zones lesson must introduce Extra Monster Zones inline.
        let playmat_lesson = MODULE3_LESSONS
            .iter()
            .find(|l| l.slug == "playmat-zones-columns")
            .expect("Playmat Zones lesson must exist");
        let mut playmat_text = String::new();
        visit_walkthrough_text(playmat_lesson.walkthrough, &mut |s| {
            playmat_text.push_str(s)
        });
        assert!(
            playmat_text.contains("Extra Monster Zones"),
            "Playmat Zones lesson must introduce Extra Monster Zones inline"
        );

        // 3. Calm sentence-case tone across Lesson 5.6 comparison prose and secondary cards/landmarks.
        for forbidden_shout in [
            "you CAN activate",
            "the card WAS successfully",
            "locks out BOTH",
            "Ash Blossom CANNOT",
            "Activation cards CAN!",
        ] {
            assert!(
                !bootcamp_ui_src.contains(forbidden_shout),
                "Lesson 5.6 comparison cards must avoid ALL-CAPS shouting `{forbidden_shout}`"
            );
        }

        let check_no_shouting = |label: &str, text: &str| {
            for word in text.split(|c: char| !c.is_ascii_alphabetic()) {
                assert!(
                    !matches!(word, "ZERO" | "NEVER" | "ONLY" | "BOTH" | "CANNOT"),
                    "{label} contains ALL-CAPS shouting word `{word}`: {text}"
                );
            }
        };
        for lm in LINK_ANATOMY_LANDMARKS
            .iter()
            .chain(PENDULUM_ANATOMY_LANDMARKS.iter())
            .chain(XYZ_ANATOMY_LANDMARKS.iter())
        {
            check_no_shouting(lm.label, lm.description);
        }
        for preset in PSCT_DISSECTOR_CARDS.iter() {
            let mut prompt_text = String::new();
            visit_rich_spans_text(preset.prompt, &mut |s| prompt_text.push_str(s));
            check_no_shouting(preset.tab_label, &prompt_text);
        }
        for proof in MODULE1_COND_PROOFS
            .iter()
            .chain(MODULE1_COST_PROOFS.iter())
            .chain(MODULE1_PROOF_CARDS.iter())
            .chain(MODULE4_ED_PROOFS.iter())
            .chain(MODULE4_FUSION_PROOFS.iter())
            .chain(MODULE4_XYZ_PROOFS.iter())
            .chain(MODULE5_ACTIVATION_EFFECT_PROOFS.iter())
        {
            check_no_shouting(proof.label, proof.takeaway);
        }
        for tier in SPELL_SPEED_TIERS.iter() {
            check_no_shouting(tier.title, tier.members);
            check_no_shouting(tier.title, tier.rule);
        }
        for mech in SUMMONING_MECHANICS.iter() {
            check_no_shouting(mech.name, mech.ruling_tip);
        }
        for rem in REMOVAL_PROOF_CARDS.iter() {
            check_no_shouting(rem.label, rem.note);
        }
    }

    #[test]
    fn audit_ticket_39_missing_concepts_and_glossary_invariants() {
        // 1. All 6 new lessons exist in their canonical modules and codes.
        let expected_new_lessons = [
            (BootcampChapterKey::Anatomy, "1.8", "monster-effect-types"),
            (
                BootcampChapterKey::Chains,
                "2.3",
                "priority-fast-effect-timing",
            ),
            (
                BootcampChapterKey::Board,
                "3.1",
                "duel-setup-win-conditions",
            ),
            (
                BootcampChapterKey::Board,
                "3.4",
                "battle-phase-combat-replay",
            ),
            (
                BootcampChapterKey::Rulings,
                "5.7",
                "summon-negation-windows",
            ),
            (
                BootcampChapterKey::Rulings,
                "5.8",
                "leaves-field-trigger-location",
            ),
        ];
        for (ch, expected_code, slug) in expected_new_lessons {
            let meta = lesson_meta_by_slug(ch, slug)
                .unwrap_or_else(|| panic!("Missing new lesson `{}/{slug}`", ch.slug()));
            assert_eq!(meta.code, expected_code);
        }

        // 2. Quick-Play Set restriction owned by Lesson 1.2 PROPERTY_ICONS (not duplicated in Lesson 2.2 SPELL_SPEED_TIERS — Ticket .67).
        assert_eq!(PROPERTY_ICONS[0].name, "Quick-Play");
        assert!(
            PROPERTY_ICONS[0].note.contains("same turn"),
            "PROPERTY_ICONS Quick-Play note must mention same-turn Set lock"
        );
        assert!(
            !SPELL_SPEED_TIERS[1].rule.contains("once Set"),
            "SPELL_SPEED_TIERS SS2 rule must not re-teach Lesson 1.2's Quick-Play Set lock"
        );

        // 3. Token Normal Monster identity taught in SUMMONING_MECHANICS (Module 03 scope — no premature Link Spider deep-dive).
        let token_mech = SUMMONING_MECHANICS
            .iter()
            .find(|m| m.id == "tokens")
            .expect("tokens mechanic must exist");
        assert!(token_mech.formula.contains("Normal Monsters"));
        assert!(!token_mech.ruling_tip.contains("Link Spider"));

        // Ticket .45 scope & glossary invariants:
        assert_eq!(MODULE2_CHAIN_BLOCK_PROOFS[1].card_id, 93490856);
        assert_eq!(MODULE2_FIZZLE_PROOFS[3].card_id, 32807846);
        assert_eq!(MODULE3_SETUP_PROOFS[1].card_id, 12580477);
        assert_eq!(MODULE3_BATTLE_PROOFS[3].card_id, 94192409);
        assert_eq!(PROTECTION_FLOODGATE_CARDS[5].id, "condition-lock");
        assert_eq!(PROTECTION_FLOODGATE_CARDS[5].card_id, 44362883);
        assert!(!INLINE_BOARD_FLOODGATES
            .iter()
            .any(|s| s.card_id == 14087893));
        assert_eq!(
            GLOSSARY_TERMS
                .iter()
                .find(|t| t.id == "piercing")
                .unwrap()
                .related_lesson,
            Some((BootcampChapterKey::Board, "battle-phase-combat-replay"))
        );
        assert_eq!(
            GLOSSARY_TERMS
                .iter()
                .find(|t| t.id == "piercing")
                .unwrap()
                .example_card_id,
            Some(55410871)
        );
        assert_eq!(
            GLOSSARY_TERMS
                .iter()
                .find(|t| t.id == "counter-engine")
                .unwrap()
                .related_lesson,
            Some((BootcampChapterKey::Rulings, "leaves-field-trigger-location"))
        );
        assert_eq!(
            GLOSSARY_TERMS
                .iter()
                .find(|t| t.id == "search")
                .unwrap()
                .related_lesson,
            Some((BootcampChapterKey::Chains, "chains-lifo"))
        );
        assert_eq!(
            GLOSSARY_TERMS
                .iter()
                .find(|t| t.id == "ignition-effect")
                .unwrap()
                .related_lesson,
            Some((BootcampChapterKey::Anatomy, "monster-effect-types"))
        );
        assert_eq!(
            GLOSSARY_TERMS
                .iter()
                .find(|t| t.id == "trigger-effect")
                .unwrap()
                .related_lesson,
            Some((BootcampChapterKey::Anatomy, "monster-effect-types"))
        );
        assert_eq!(
            GLOSSARY_TERMS
                .iter()
                .find(|t| t.id == "otk")
                .unwrap()
                .related_lesson,
            Some((BootcampChapterKey::Board, "battle-phase-combat-replay"))
        );

        // 4. All 29 new GlossaryTerm entries exist and extender no longer mis-aliases Follow-Up.
        let extender = GLOSSARY_TERMS
            .iter()
            .find(|t| t.id == "extender")
            .expect("extender must exist");
        assert!(
            !extender.aliases.contains(&"Follow-Up"),
            "extender must not alias Follow-Up now that follow-up-crackback is standalone"
        );
        let new_glossary_ids = [
            "priority",
            "open-closed-game-state",
            "chain-link",
            "spell-speed",
            "activation-cost",
            "continuous-effect",
            "lingering-effect",
            "condition-rule",
            "token",
            "missing-the-timing",
            "mandatory-vs-optional",
            "battle-replay",
            "direct-attack",
            "flip-summon-effect",
            "public-private-knowledge",
            "tuner",
            "side-deck",
            "deck-out",
            "equip-card",
            "brick",
            "garnet",
            "engine-non-engine",
            "endboard",
            "follow-up-crackback",
            "going-first-second",
            "choke-point",
            "bait",
            "ftk",
            "life-points",
        ];
        assert_eq!(new_glossary_ids.len(), 29);
        for id in new_glossary_ids {
            assert!(
                GLOSSARY_TERMS.iter().any(|t| t.id == id),
                "Missing new Ticket .39 glossary entry `{id}`"
            );
        }
        assert!(GLOSSARY_TERMS.len() >= 98);
    }

    #[test]
    fn audit_ticket_37_official_rules_accuracy_invariants() {
        // Defect 1: Ritual Summoning accurately explains Sprite's Blessing exact-Level requirement.
        let main_deck = lesson_meta_by_slug(BootcampChapterKey::Board, "main-deck-summoning")
            .expect("main-deck-summoning must exist");
        let mut md_text = String::new();
        visit_walkthrough_text(main_deck.walkthrough, &mut |s| md_text.push_str(s));
        assert!(md_text.contains("Sprite's Blessing"));
        assert!(md_text.contains("exactly equal"));

        // Defect 2: Lesson 1.7 uses an already-face-up S/T effect (Dragon Ravine 62265044), not Monster Reborn.
        assert!(MODULE1_LITMUS_PROOFS.iter().any(|p| p.card_id == 62265044));
        assert!(!MODULE1_LITMUS_PROOFS.iter().any(|p| p.card_id == 83764718));

        // Defect 3 (updated in Ticket .42): Wind-Up Kitten (25716180) cleanly teaches Once While Face-Up without Hard OPT contradiction.
        let kitten_opt = MODULE5_OPT_PROOFS
            .iter()
            .find(|p| p.card_id == 25716180)
            .expect("Wind-Up Kitten (25716180) OPT proof must exist");
        assert_eq!(kitten_opt.label, "Once While Face-Up");
        assert!(!MODULE5_OPT_PROOFS.iter().any(|p| p.card_id == 84815190));

        // Defect 4: Nibiru Duel Board captions specify face-up monsters, never 'tributes the entire board'.
        for sc in BOARD_SPOTLIGHT_SCENARIOS
            .iter()
            .chain(INLINE_BOARD_HAND_TRAPS.iter())
            .filter(|s| s.card_id == 27204311)
        {
            assert!(!sc.what_to_watch.contains("tributes the entire board"));
            assert!(sc.what_to_watch.contains("face-up monsters"));
        }

        // Defect 5: SS1 includes Continuous Spells and distinguishes either-turn Trigger Effects.
        let ss1 = SPELL_SPEED_TIERS
            .iter()
            .find(|t| t.slug == "ss1")
            .expect("SS1 tier must exist");
        assert!(ss1.members.contains("Continuous"));
        assert!(ss1.rule.contains("either turn"));

        // Defect 6: turn-phases-shorthand accurately restricts activations (not Continuous effects) and includes mandatory/DS triggers.
        let ds_term = GLOSSARY_TERMS
            .iter()
            .find(|t| t.id == "turn-phases-shorthand")
            .expect("turn-phases-shorthand must exist");
        assert!(ds_term.summary.contains("activations are restricted"));
        assert!(ds_term.summary.contains("mandatory"));

        // Defect 7: Kaiju removal uses 'Inherent summoning procedure' (not 'Inherent summon cost').
        let kaiju = REMOVAL_PROOF_CARDS
            .iter()
            .find(|r| r.slug == "kaiju")
            .expect("kaiju rung must exist");
        assert!(kaiju.note.contains("Inherent summoning procedure"));

        // Defect 8: Lesson 4.6 distinguishes Activating from hand vs. card effects that 'place'.
        let pend = lesson_meta_by_slug(BootcampChapterKey::Summoning, "pendulum-scales-extra-deck")
            .expect("pendulum-scales-extra-deck must exist");
        let mut pend_text = String::new();
        visit_walkthrough_text(pend.walkthrough, &mut |s| pend_text.push_str(s));
        assert!(pend_text.contains("Activating a Pendulum Card"));
        assert!(pend_text.contains("from your hand"));
        assert!(pend_text.contains("do not count as Spell activations"));
    }

    #[test]
    fn audit_ticket_38_scope_pedagogy_tone_invariants() {
        let bootcamp_ui_src = include_str!("components/bootcamp.rs");

        // Defect 1: Lesson 1.7 stays focused on the : / ; test without EFFECT NUMBERING app leak.
        assert!(!bootcamp_ui_src.contains("EFFECT NUMBERING"));
        let litmus = lesson_meta_by_slug(BootcampChapterKey::Anatomy, "chain-litmus-test")
            .expect("Lesson 1.7 must exist");
        let mut litmus_text = String::new();
        visit_walkthrough_text(litmus.walkthrough, &mut |s| litmus_text.push_str(s));
        assert!(!litmus_text.contains("① ② ③"));

        // Defect 4: Lesson 1.2 PROPERTY_ICONS uses plain-English speed labels (no premature SS1/SS2/SS3).
        for icon in PROPERTY_ICONS.iter() {
            assert!(!icon.speed.contains("SS1"));
            assert!(!icon.speed.contains("SS2"));
            assert!(!icon.speed.contains("SS3"));
        }

        // Defect 5 & 16 (upgraded in Ticket .65): Dedicated Lesson 1.5 and Lesson 3.5 native diagrams are wired.
        assert!(bootcamp_ui_src.contains("CostSendVsEffectSendDiagram"));
        assert!(bootcamp_ui_src.contains("MainDeckSummoningDiagram"));

        // Defect 7: Lesson 1.9 Forbidden Droplet badge stays strictly within Module 01 concepts.
        let droplet = PSCT_DISSECTOR_CARDS
            .iter()
            .find(|c| c.card_id == 24299458)
            .expect("Forbidden Droplet dissector preset must exist");
        assert!(!droplet.concept_badge.contains("Unrespondable"));
        assert!(!droplet.concept_badge.contains("also"));

        // Defect 8: Chain Simulator Step 1 state does not contradict OPP. GY.
        assert!(!CHAIN_LIFO_STEPS[0].opp_gy_state.contains("Ash Blossom"));

        // Defect 9: Lesson 2.2 removes duplicate DS callout card.
        assert!(!bootcamp_ui_src.contains("bootcamp-ds-callout"));

        // Defect 12: Missing the Timing removes redundant timing timeline widget and uses Stratos (40044918).
        assert!(!bootcamp_ui_src.contains("bootcamp-timing-timeline"));
        assert_eq!(MODULE2_TIMING_PROOFS[0].card_id, 40044918);
        assert!(!MODULE2_TIMING_PROOFS[2].takeaway.contains("THEN"));

        // Defect 13: Conjunction Matrix keeps 2x2 grid + separate full-width 'and' footer strip, no shouting.
        assert!(bootcamp_ui_src.contains("bootcamp-conj-and-strip"));
        for conj in PSCT_CONJUNCTIONS.iter() {
            assert!(!conj.if_a_fails.contains("NOT"));
            assert!(!conj.explanation.contains("AFTER"));
            assert!(!conj.timing_verdict.contains("MISSES TIMING"));
        }

        // Defect 15 & 28: No inaccurate O.MMZ / O.S/T rim prefixes remain in Playmat lesson or Glossary.
        assert!(!bootcamp_ui_src.contains("O.MMZ"));
        let gy_term = GLOSSARY_TERMS
            .iter()
            .find(|t| t.id == "gy-opponent-tags")
            .expect("gy-opponent-tags must exist");
        assert!(!gy_term.summary.contains("O.MMZ"));
        assert!(gy_term.summary.contains("OPP GY"));

        // Defect 21: Dingirsu InlineBoardDemo opens directly on its ON SUMMON Send/Attach effect (index 2).
        assert_eq!(INLINE_BOARD_XYZ_OVERLAY[0].card_id, 93854893);
        assert_eq!(INLINE_BOARD_XYZ_OVERLAY[0].initial_effect_index, 2);

        // Defect 25: Lesson 5.2 focuses strictly on Monster Protection Shields (Blue-Eyes Chaos MAX Dragon 55410871, no Unrespondable Droplet).
        assert!(PROTECTION_FLOODGATE_CARDS[..3]
            .iter()
            .any(|c| c.card_id == 55410871));
        assert!(!PROTECTION_FLOODGATE_CARDS[..3]
            .iter()
            .any(|c| c.id == "unrespondable"));

        // Defect 27: Lesson 5.5 MODULE5_OPT_PROOFS includes a Soft OPT proof card (Lonefire Blossom 48686504).
        assert!(MODULE5_OPT_PROOFS.iter().any(|p| p.card_id == 48686504));

        // Defect 28: Lesson 5.6 renders MODULE5_ACTIVATION_EFFECT_PROOFS and Glossary fixes related_lesson links.
        assert!(bootcamp_ui_src.contains("MODULE5_ACTIVATION_EFFECT_PROOFS"));
        let find_term = |id: &str| {
            GLOSSARY_TERMS
                .iter()
                .find(|t| t.id == id)
                .unwrap_or_else(|| panic!("Missing glossary term `{id}`"))
        };
        // Updated in Ticket .117: excavate links to consolidated Lesson 2.6 (Connecting Phrases & Interactive Lab) where Pot of Duality defines excavate.
        assert_eq!(
            find_term("excavate").related_lesson,
            Some((BootcampChapterKey::Chains, "conjunctions-causation"))
        );
        assert_eq!(
            find_term("hand-rip").related_lesson,
            Some((BootcampChapterKey::Rulings, "hand-traps-counterplay"))
        );
        assert_eq!(
            find_term("burn").related_lesson,
            Some((BootcampChapterKey::Board, "battle-phase-combat-replay"))
        );
        assert!(!find_term("draw").summary.contains("follow-up summoners"));
    }

    #[test]
    fn audit_ticket_41_technical_pins_perf_and_hover_invariants() {
        // Defect 4: Link Anatomy Pin #2 moved off active bottom arrow (not x=408,y=854).
        assert_ne!(
            (
                LINK_ANATOMY_LANDMARKS[1].pin_x,
                LINK_ANATOMY_LANDMARKS[1].pin_y
            ),
            (408, 854)
        );

        // Defect 5: Pendulum Anatomy Pins #3 and #4 moved off diamond graphic and Line 1 text.
        assert_eq!(
            (
                PENDULUM_ANATOMY_LANDMARKS[2].pin_x,
                PENDULUM_ANATOMY_LANDMARKS[2].pin_y
            ),
            (52, 728)
        );
        assert_eq!(
            (
                PENDULUM_ANATOMY_LANDMARKS[3].pin_x,
                PENDULUM_ANATOMY_LANDMARKS[3].pin_y
            ),
            (406, 724)
        );

        // Defect 6 (updated in Ticket .46): Extra Deck Line 1 Material Recipe pins sit at right border (776, 927) clearing x=62..751 lore box.
        assert_eq!(
            (
                FUSION_ANATOMY_LANDMARKS[4].h,
                FUSION_ANATOMY_LANDMARKS[4].pin_x,
                FUSION_ANATOMY_LANDMARKS[4].pin_y
            ),
            (22, 776, 927)
        );
        assert_eq!(
            (
                SYNCHRO_ANATOMY_LANDMARKS[3].h,
                SYNCHRO_ANATOMY_LANDMARKS[3].pin_x,
                SYNCHRO_ANATOMY_LANDMARKS[3].pin_y
            ),
            (22, 776, 927)
        );
        assert_eq!(
            (
                XYZ_ANATOMY_LANDMARKS[3].h,
                XYZ_ANATOMY_LANDMARKS[3].pin_x,
                XYZ_ANATOMY_LANDMARKS[3].pin_y
            ),
            (20, 776, 927)
        );
        assert_eq!(
            (
                LINK_ANATOMY_LANDMARKS[3].h,
                LINK_ANATOMY_LANDMARKS[3].pin_x,
                LINK_ANATOMY_LANDMARKS[3].pin_y
            ),
            (20, 776, 927)
        );

        // Defect 7, 8, 10 + Ticket .46 Defect 5: zero-clone memo reads & O(1) PartialEq on CompiledAnatomyCard & CompiledDissectorCard.
        let bootcamp_ui_src = include_str!("components/bootcamp.rs");
        assert!(!bootcamp_ui_src.contains("compiled.peek().clone()"));
        assert!(!bootcamp_ui_src.contains("let results = search_hits();"));
        assert!(!bootcamp_ui_src.contains("let visible_terms = filtered();"));
        assert!(bootcamp_ui_src.contains("struct CompiledAnatomyCard"));
        assert!(bootcamp_ui_src.contains("impl PartialEq for CompiledAnatomyCard"));
        assert!(bootcamp_ui_src.contains("impl PartialEq for CompiledDissectorCard"));
        assert!(bootcamp_ui_src.contains("\"data-hover-card-id\": \"{cid}\""));

        let storage_cache_src = include_str!("../../../web/src/storage-cache.ts");
        assert!(storage_cache_src.contains(".bootcamp-chain-art-link[data-card-id]"));

        // Defect 9: SUMMONING_MECHANICS ships only the 4 rendered Main Deck entries (no dead Extra Deck entries).
        assert_eq!(SUMMONING_MECHANICS.len(), 4);
    }

    #[test]
    fn audit_ticket_44_turn_phase_reference_invariants() {
        let codes: Vec<&str> = TURN_PHASE_REFERENCE.iter().map(|p| p.code).collect();
        assert_eq!(codes, vec!["DP", "SP", "MP1", "BP", "MP2", "EP"]);
        for phase in TURN_PHASE_REFERENCE.iter() {
            assert!(!phase.name.trim().is_empty());
            assert!(!phase.timing_note.trim().is_empty());
            assert!(!phase.summary.trim().is_empty());
            assert!(!phase.summary.to_ascii_uppercase().contains("PSCT"));
        }
    }

    #[test]
    fn audit_ticket_47_foundational_concepts_and_108_glossary_invariants() {
        // Defect 1: Lesson 3.5 states legal battle positions for Normal, Set, Flip, and Special Summons.
        let mds = lesson_meta_by_slug(BootcampChapterKey::Board, "main-deck-summoning")
            .expect("Lesson 3.5 must exist");
        let mut mds_text = String::new();
        visit_walkthrough_text(mds.walkthrough, &mut |s| mds_text.push_str(s));
        assert!(mds_text.contains("face-up Attack Position"));
        assert!(mds_text.contains("face-down Defense Position"));
        assert!(mds_text.contains("never Normal Summon in face-up Defense Position"));
        // Ticket .118 deduplicated Cyber Dragon from prose since MainDeckSummoningDiagram carries it.
        assert!(mds_text.contains("Inherent"));
        assert!(include_str!("components/bootcamp_diagrams.rs")
            .contains("card(\"Cyber Dragon\", 70095154)"));

        // Defect 2 (tightened in Ticket .56): Lesson 2.5 explains Activation Legality Upfront with 2 crisp examples.
        let fizzle = lesson_meta_by_slug(
            BootcampChapterKey::Chains,
            "fizzling-resolving-without-effect",
        )
        .expect("Lesson 2.5 must exist");
        let mut fizzle_text = String::new();
        visit_walkthrough_text(fizzle.walkthrough, &mut |s| fizzle_text.push_str(s));
        assert!(fizzle_text.contains("Activation Legality"));
        assert!(fizzle_text.contains("Raigeki"));
        assert!(fizzle_text.contains("Reinforcement of the Army"));

        // Defect 3: Lesson 5.6 explains Spell/Trap Card Activation vs. Spell/Trap Effect Activation.
        let ave = lesson_meta_by_slug(BootcampChapterKey::Rulings, "activation-vs-effect")
            .expect("Lesson 5.6 must exist");
        let mut ave_text = String::new();
        visit_walkthrough_text(ave.walkthrough, &mut |s| ave_text.push_str(s));
        assert!(ave_text.contains("Spell/Trap Card Activation"));
        assert!(ave_text.contains("Spell/Trap Effect Activation"));
        assert!(ave_text.contains("Dragon Ravine"));

        // Defect 4 (scoped cleanly in Ticket .67): Lesson 5.3 stays focused on the 3 ongoing rule types (Lonefire Blossom vs. Skill Drain), while Lesson 5.8 explains Where Effects Resolve & Sangan GY triggers.
        let flood = lesson_meta_by_slug(BootcampChapterKey::Rulings, "floodgates-disruption")
            .expect("Lesson 5.3 must exist");
        let mut flood_text = String::new();
        visit_walkthrough_text(flood.walkthrough, &mut |s| flood_text.push_str(s));
        assert!(flood_text.contains("Lonefire Blossom"));
        assert!(!flood_text.contains("Where Effects Resolve"));

        let resets =
            lesson_meta_by_slug(BootcampChapterKey::Rulings, "leaves-field-trigger-location")
                .expect("Lesson 5.8 must exist");
        let mut resets_text = String::new();
        visit_walkthrough_text(resets.walkthrough, &mut |s| resets_text.push_str(s));
        assert!(resets_text.contains("location where they were activated"));
        assert!(resets_text.contains("Sangan"));
        assert!(resets_text.contains("Called by the Grave"));

        // Defect 5: >= 108 glossary terms + Once While Face-Up alias + 4 new entries (expanded to 110 in Ticket .52).
        assert!(GLOSSARY_TERMS.len() >= 108);
        let hopt = GLOSSARY_TERMS
            .iter()
            .find(|t| t.id == "hopt-soft-opt")
            .expect("hopt-soft-opt must exist");
        assert!(hopt.aliases.contains(&"Once While Face-Up"));
        for required_id in ["contact-fusion", "rank", "vanilla", "activation-legality"] {
            assert!(
                GLOSSARY_TERMS.iter().any(|t| t.id == required_id),
                "Missing Ticket .47 glossary entry `{required_id}`"
            );
        }
    }

    #[test]
    fn audit_ticket_51_official_rules_accuracy_invariants() {
        // Defect 1 & 2 (deduplicated in Ticket .121 / D3): Lesson 5.7 states the general rule in prose
        // while SummonNegationWindowsDiagram & MODULE5_SUMMON_NEGATE_PROOFS carry the card-by-card matchups.
        let snw = lesson_meta_by_slug(BootcampChapterKey::Rulings, "summon-negation-windows")
            .expect("Lesson 5.7 must exist");
        let mut snw_text = String::new();
        visit_walkthrough_text(snw.walkthrough, &mut |s| snw_text.push_str(s));
        assert!(snw_text.contains("negates only Special Summons outside a Chain"));
        assert!(snw_text.contains("summoning card or effect while it is still on the Chain"));
        assert!(!snw_text.contains("all four summon activations"));
        let diag_src = include_str!("components/bootcamp_diagrams.rs");
        assert!(diag_src.contains("Tearlaments Scheiren"));
        assert!(MODULE5_SUMMON_NEGATE_PROOFS
            .iter()
            .any(|p| p.card_id == 84749824));

        // Defect 3: Lesson 4.1 does not claim Garura's summon can be negated by Solemn Judgment.
        let ed = lesson_meta_by_slug(BootcampChapterKey::Summoning, "extra-deck-rules")
            .expect("Lesson 4.1 must exist");
        let mut ed_text = String::new();
        visit_walkthrough_text(ed.walkthrough, &mut |s| ed_text.push_str(s));
        assert!(ed_text.contains("if a Synchro, Xyz, or Link Monster has its summon negated"));
        assert!(!ed_text.contains("or if its summon was negated by Solemn Judgment"));

        // Defect 4 (scoped cleanly in Ticket .55): Lesson 2.2 points concisely to Lesson 3.4, while Lesson 3.4 holds the complete Damage Step catalog.
        let ss = lesson_meta_by_slug(BootcampChapterKey::Chains, "spell-speeds-damage-step")
            .expect("Lesson 2.2 must exist");
        let mut ss_text = String::new();
        visit_walkthrough_text(ss.walkthrough, &mut |s| ss_text.push_str(s));
        assert!(ss_text.contains("Battle Phase & Replay (3.4)"));
        assert!(!ss_text.contains("Before Damage Calculation"));

        let bp = lesson_meta_by_slug(BootcampChapterKey::Board, "battle-phase-combat-replay")
            .expect("Lesson 3.4 must exist");
        let mut bp_text = String::new();
        visit_walkthrough_text(bp.walkthrough, &mut |s| bp_text.push_str(s));
        assert!(bp_text.contains("flipping face-up"));
        assert!(bp_text.contains("battle destruction"));

        // Defect 6: Glossary battle-replay uses Compulsory Evacuation Device (94192409), not S:P Little Knight (29301450).
        let replay = GLOSSARY_TERMS
            .iter()
            .find(|t| t.id == "battle-replay")
            .expect("battle-replay glossary entry must exist");
        assert_eq!(replay.example_card_id, Some(94192409));

        // Defect 7: Lesson 2.4 & Glossary trigger-effect do not say "automatically".
        let cb = lesson_meta_by_slug(BootcampChapterKey::Chains, "chain-blocking-segoc")
            .expect("Lesson 2.4 must exist");
        let mut cb_text = String::new();
        visit_walkthrough_text(cb.walkthrough, &mut |s| cb_text.push_str(s));
        assert!(!cb_text.to_ascii_lowercase().contains("automatically"));
        let trig = GLOSSARY_TERMS
            .iter()
            .find(|t| t.id == "trigger-effect")
            .expect("trigger-effect glossary entry must exist");
        assert!(!trig.summary.to_ascii_lowercase().contains("automatically"));

        // Defect 8: PSCT_CONJUNCTIONS[1] clarifies Impermanence's own column.
        assert_eq!(PSCT_CONJUNCTIONS[1].key, "then");
        assert!(PSCT_CONJUNCTIONS[1]
            .example_note
            .contains("Impermanence's column"));

        // Defect 9: TURN_PHASE_REFERENCE[0] (DP) is labeled "No Turn 1 Draw".
        assert_eq!(TURN_PHASE_REFERENCE[0].code, "DP");
        assert_eq!(TURN_PHASE_REFERENCE[0].timing_note, "No Turn 1 Draw");

        // Defect 10: Glossary extra-deck reflects all field-to-GY Pendulum redirects.
        let ed_term = GLOSSARY_TERMS
            .iter()
            .find(|t| t.id == "extra-deck")
            .expect("extra-deck glossary entry must exist");
        assert!(ed_term
            .summary
            .contains("sent from the field instead of the GY"));
    }

    #[test]
    fn audit_ticket_50_scope_clarity_tone_visual_invariants() {
        // Defect 1: Lesson 5.8 stays scoped to leaving-the-field & state resets without off-title control-change tactics.
        let lf = lesson_meta_by_slug(BootcampChapterKey::Rulings, "leaves-field-trigger-location")
            .expect("Lesson 5.8 must exist");
        let mut lf_text = String::new();
        visit_walkthrough_text(lf.walkthrough, &mut |s| lf_text.push_str(s));
        assert!(lf_text.contains("Gameciel, the Sea Turtle Kaiju"));
        assert!(!lf_text.contains("Taking control requires an open Main Monster Zone"));
        assert!(!lf_text.contains("temporary control expires"));

        // Defect 2: Lesson 5.3 Shifter caption uses "lingering", not "continuous".
        assert!(!INLINE_BOARD_FLOODGATES[0]
            .what_to_watch
            .to_ascii_lowercase()
            .contains("continuous"));
        assert!(INLINE_BOARD_FLOODGATES[0]
            .what_to_watch
            .to_ascii_lowercase()
            .contains("lingering"));

        // Defect 3 & 9: Glossary links point to the exact lessons teaching Book of Moon / FD / Excavate.
        let find_term = |id: &str| {
            GLOSSARY_TERMS
                .iter()
                .find(|t| t.id == id)
                .unwrap_or_else(|| panic!("Missing glossary term `{id}`"))
        };
        assert_eq!(
            find_term("book-of-moon").related_lesson,
            Some((BootcampChapterKey::Rulings, "leaves-field-trigger-location"))
        );
        assert_eq!(
            find_term("face-down-fd").related_lesson,
            Some((BootcampChapterKey::Rulings, "leaves-field-trigger-location"))
        );
        assert_eq!(
            find_term("excavate").related_lesson,
            Some((BootcampChapterKey::Chains, "conjunctions-causation"))
        );
        assert_eq!(
            find_term("temp-banish").related_lesson,
            Some((BootcampChapterKey::Rulings, "leaves-field-trigger-location"))
        );
        assert_eq!(
            find_term("archetype").related_lesson,
            Some((
                BootcampChapterKey::Anatomy,
                "quoted-names-archetypes-bullets"
            ))
        );
        assert_eq!(
            find_term("mentions").related_lesson,
            Some((
                BootcampChapterKey::Anatomy,
                "quoted-names-archetypes-bullets"
            ))
        );
        assert_eq!(
            find_term("modal-effect").related_lesson,
            Some((
                BootcampChapterKey::Anatomy,
                "quoted-names-archetypes-bullets"
            ))
        );

        // Defect 5 (updated in Ticket .60): Lesson 5.3 bridges "Conditions" cleanly without circular filler.
        let flood = lesson_meta_by_slug(BootcampChapterKey::Rulings, "floodgates-disruption")
            .expect("Lesson 5.3 must exist");
        let mut flood_text = String::new();
        visit_walkthrough_text(flood.walkthrough, &mut |s| flood_text.push_str(s));
        assert!(flood_text.contains("Conditions"));
        assert!(flood_text.contains("built-in restrictions rather than effects"));

        // Defect 6: No undefined slang/jargon before introduction.
        assert!(!TURN_PHASE_REFERENCE[4].summary.contains("backrow"));
        assert_eq!(MODULE4_ED_PROOFS[0].label, "Direct Extra Deck Send");
        assert_eq!(MODULE4_ED_PROOFS[1].label, "Extra Deck Send Payoff");
        assert_eq!(MODULE4_XYZ_PROOFS[2].label, "Rank 4 Defense Lock");
        assert_eq!(MODULE4_LINK_PROOFS[0].label, "Co-Link Deck Return");
        assert!(!LINK_ANATOMY_LANDMARKS[4].description.contains("spin"));

        // Defect 8: Lesson 3.1 removes "go Going 1st".
        let setup = lesson_meta_by_slug(BootcampChapterKey::Board, "duel-setup-win-conditions")
            .expect("Lesson 3.1 must exist");
        let mut setup_text = String::new();
        visit_walkthrough_text(setup.walkthrough, &mut |s| setup_text.push_str(s));
        assert!(!setup_text.contains("go Going 1st"));

        // Defect 9: Lesson 5.4 removes desktop-only "on the right" phrasing.
        let ht = lesson_meta_by_slug(BootcampChapterKey::Rulings, "hand-traps-counterplay")
            .expect("Lesson 5.4 must exist");
        let mut ht_text = String::new();
        visit_walkthrough_text(ht.walkthrough, &mut |s| ht_text.push_str(s));
        assert!(!ht_text.to_ascii_lowercase().contains("on the right"));

        // Defect 12: Lesson 1.9 Ash Blossom stays strictly inside Module 01 scope.
        let ash = PSCT_DISSECTOR_CARDS
            .iter()
            .find(|c| c.card_id == 14558127)
            .expect("Ash Blossom must be in PSCT_DISSECTOR_CARDS");
        assert_eq!(ash.concept_badge, ": Condition · ; Cost · Trigger List ●");

        // Defect 13: Lesson 1.5 Tab 1 uses One for One (2295440) with a clean Cost Send stop, zero Unrespondable aura, and zero conjunction pills.
        assert_eq!(INLINE_BOARD_COST_VS_EFFECT[0].card_id, 2295440);
        let index = CardIndex::cached_corpus_index();
        let one_for_one = index
            .get_card(2295440)
            .expect("One for One (2295440) must exist in corpus");
        let doc = ygo_psct_core::compile_card(one_for_one, Some(index));
        let steps = doc.all_visual_steps();
        assert!(
            !steps.is_empty(),
            "One for One must compile non-empty visual steps"
        );
        assert_eq!(
            steps[0].timing,
            ygo_psct_core::visualizer::StepTiming::Cost,
            "One for One stop 0 must be an Amber Cost Send step"
        );
        let steps_owned: Vec<ygo_psct_core::visualizer::VisualStep> =
            steps.iter().copied().cloned().collect();
        let gist = ygo_psct_core::gist::extract_card_gist(one_for_one, &doc, &steps_owned);
        let aura = crate::components::duel_board_aura::extract_board_aura_state(
            Some(&doc),
            Some(&gist),
            &steps_owned,
            None,
            (0, steps_owned.len()),
        );
        assert!(
            !aura
                .rule_modifiers
                .contains(&crate::components::duel_board_aura::AuraRuleModifierKind::Unrespondable),
            "Lesson 1.5 Tab 1 must not trigger an Unrespondable padlock aura"
        );
        assert!(
            steps.iter().all(|s| s.conjunction.is_none()),
            "Lesson 1.5 Tab 1 must not display Module 02 conjunction pills"
        );
    }

    #[test]
    fn audit_ticket_49_anatomy_pin_geometry_invariants() {
        // Defect 2: All 7 anatomy showcases use non-overlapping pin coordinates (outer radius 22px for r=20, stroke=4).
        let all_sets: [(&str, &[AnatomyLandmark]); 7] = [
            ("monster", &ANATOMY_LANDMARKS),
            ("spell", &SPELL_ANATOMY_LANDMARKS),
            ("fusion", &FUSION_ANATOMY_LANDMARKS),
            ("synchro", &SYNCHRO_ANATOMY_LANDMARKS),
            ("xyz", &XYZ_ANATOMY_LANDMARKS),
            ("link", &LINK_ANATOMY_LANDMARKS),
            ("pendulum", &PENDULUM_ANATOMY_LANDMARKS),
        ];
        for (name, set) in all_sets {
            // Pin #1 clears Card Name title text (x>=60, y>=58).
            assert_eq!(
                (set[0].pin_x, set[0].pin_y),
                (36, 36),
                "{name} Pin #1 must sit on outer upper-left frame margin (36, 36)"
            );
            // No two pins within the same card may overlap each other (min distance >= 44px for r=20, stroke=4).
            for i in 0..set.len() {
                for j in (i + 1)..set.len() {
                    let dx = set[i].pin_x as i64 - set[j].pin_x as i64;
                    let dy = set[i].pin_y as i64 - set[j].pin_y as i64;
                    assert!(
                        dx * dx + dy * dy >= 44 * 44,
                        "{name} pins #{} and #{} overlap!",
                        set[i].number,
                        set[j].number
                    );
                }
            }
        }
        // Attribute / Spell orb Pin #2 clears Attribute orb AABB (678..754, 55..131).
        for set in [
            ANATOMY_LANDMARKS.as_slice(),
            SPELL_ANATOMY_LANDMARKS.as_slice(),
            FUSION_ANATOMY_LANDMARKS.as_slice(),
        ] {
            assert!(set[1].pin_x >= 776 && set[1].pin_y <= 33);
        }
        // Spell Pin #3 clears [SPELL CARD] bracket (x=400..748).
        assert!(SPELL_ANATOMY_LANDMARKS[2].pin_x <= 376);
        // All 6 Monster Type Line pins clear lore foreignObject (y=917..1075) with pin_y + 22 < 917.
        for type_lm in [
            ANATOMY_LANDMARKS[4],
            FUSION_ANATOMY_LANDMARKS[3],
            SYNCHRO_ANATOMY_LANDMARKS[2],
            XYZ_ANATOMY_LANDMARKS[2],
            LINK_ANATOMY_LANDMARKS[2],
            PENDULUM_ANATOMY_LANDMARKS[4],
        ] {
            assert!(
                type_lm.pin_y + 22 < 917,
                "Type Line pin `{}` at y={} overlaps lore foreignObject (y=917)",
                type_lm.label,
                type_lm.pin_y
            );
        }
        // Pin rendering in bootcamp.rs uses r="20" and font_size="21".
        let bootcamp_ui_src = include_str!("components/bootcamp.rs");
        assert!(bootcamp_ui_src.contains("r: \"20\""));
        assert!(bootcamp_ui_src.contains("font_size: \"21\""));
    }

    #[test]
    fn audit_ticket_52_chain_priority_unrespondable_and_110_glossary_invariants() {
        // Defect 1 (deduplicated vs. FastEffectTimingDiagram in Ticket .118): Lesson 2.3 teaches Chain-Building Response Priority cleanly without duplicating diagram card walkthroughs.
        let pft = lesson_meta_by_slug(BootcampChapterKey::Chains, "priority-fast-effect-timing")
            .expect("Lesson 2.3 must exist");
        let mut pft_text = String::new();
        visit_walkthrough_text(pft.walkthrough, &mut |s| pft_text.push_str(s));
        assert!(pft_text.contains("Chain-Building Response Priority"));
        assert!(pft_text.contains("response priority passes immediately to your opponent"));
        assert!(pft_text.contains("simultaneous Trigger Effects"));
        assert!(MODULE2_PRIORITY_PROOFS
            .iter()
            .any(|p| p.card_id == 14087893));

        // Defect 2: Lesson 2.2 clarifies the "Spell Speed 4" myth and total vs. partial response locks.
        let ss = lesson_meta_by_slug(BootcampChapterKey::Chains, "spell-speeds-damage-step")
            .expect("Lesson 2.2 must exist");
        let mut ss_text = String::new();
        visit_walkthrough_text(ss.walkthrough, &mut |s| ss_text.push_str(s));
        assert!(ss_text.contains("Spell Speed 4"));
        assert!(ss_text.contains("Super Polymerization"));
        assert!(ss_text.contains("Forbidden Droplet"));
        assert!(ss_text.contains("Dark Ruler No More"));
        assert!(ss_text.contains("Accesscode Talker"));
        assert!(ss_text.contains("Infinite Impermanence"));
        assert!(ss_text.contains("Solemn Judgment"));

        // Defect 3 (updated in Ticket .92): 140 glossary terms (28x5 desktop / 70x2 tablet) including core foundational entries.
        assert_eq!(GLOSSARY_TERMS.len(), 140);
        assert_eq!(
            item_count_label_for_chapter(BootcampChapterKey::Glossary),
            "140 Terms"
        );
        for (query, expected_id) in [
            ("MR5", "master-rule-5"),
            ("Master Rule", "master-rule-5"),
            ("TCG", "tcg-ocg-md"),
            ("OCG", "tcg-ocg-md"),
            ("MD", "tcg-ocg-md"),
        ] {
            let hits = filter_glossary_terms(query, GlossaryCategory::All);
            assert!(
                hits.iter().any(|t| t.id == expected_id),
                "Glossary search `{query}` must find `{expected_id}`"
            );
        }
    }

    #[test]
    fn audit_ticket_53_official_rules_accuracy_invariants() {
        // Defect 1: MODULE2_PRIORITY_PROOFS Book of Moon activates as CL1 (never "chains" to a non-Chain action).
        let bom = MODULE2_PRIORITY_PROOFS
            .iter()
            .find(|p| p.card_id == 14087893)
            .expect("Book of Moon priority proof must exist");
        assert!(bom.takeaway.contains("activates as Chain Link 1"));
        assert!(!bom.takeaway.contains("Book of Moon chains after"));

        // Defect 2: Lesson 2.5 includes Pendulum Zone Spell Cards alongside Continuous/Field/Equip.
        let fizzle = lesson_meta_by_slug(
            BootcampChapterKey::Chains,
            "fizzling-resolving-without-effect",
        )
        .expect("Lesson 2.5 must exist");
        let mut fizzle_text = String::new();
        visit_walkthrough_text(fizzle.walkthrough, &mut |s| fizzle_text.push_str(s));
        assert!(fizzle_text.contains("Pendulum Zone Spell Cards"));
        let mut mistake_text = String::new();
        visit_rich_spans_text(fizzle.common_mistake, &mut |s| mistake_text.push_str(s));
        assert!(mistake_text.contains("Pendulum Zone"));
        let mut takeaway_text = String::new();
        visit_rich_spans_text(fizzle.golden_takeaway, &mut |s| takeaway_text.push_str(s));
        assert!(takeaway_text.contains("Pendulum Zone"));

        // Defect 3 (updated by Ticket .111 / ED-29): MODULE4_XYZ_PROOFS Number 41: Bagooska matches official face-up Defense Position text (Link Monster immunity is taught in Lesson 4.5, not prematurely in 4.4).
        let bagooska = MODULE4_XYZ_PROOFS
            .iter()
            .find(|p| p.card_id == 90590303)
            .expect("Bagooska Xyz proof must exist");
        assert!(bagooska.takeaway.contains("face-up Defense Position"));
        assert!(bagooska
            .takeaway
            .contains("monsters that were in Defense Position when activated"));
        assert!(!bagooska.takeaway.contains("Link Monsters are unaffected"));
    }

    #[test]
    fn audit_ticket_55_scope_jargon_and_copy_polish_invariants() {
        // Defect 1: Lesson 2.2 keeps Damage Step as a concise pointer to Lesson 3.4.
        let ss = lesson_meta_by_slug(BootcampChapterKey::Chains, "spell-speeds-damage-step")
            .expect("Lesson 2.2 must exist");
        let mut ss_text = String::new();
        visit_walkthrough_text(ss.walkthrough, &mut |s| ss_text.push_str(s));
        assert!(!ss_text.contains("Before Damage Calculation"));
        assert!(ss_text.contains("Battle Phase & Replay (3.4)"));

        // Defect 4: HANDTRAP_ROLE_CARDS[0] uses plain English "opening card" instead of undefined "starter".
        assert!(HANDTRAP_ROLE_CARDS[0].summary.contains("opening card"));
        assert!(!HANDTRAP_ROLE_CARDS[0]
            .summary
            .to_ascii_lowercase()
            .contains("starter"));

        // Defect 5 (updated by Ticket .67): Lesson 5.3 stays strictly scoped to a 3-item boxed BulletList (Continuous -> Lingering -> Conditions), while Where Effects Resolve lives cleanly in Lesson 5.8.
        let flood = lesson_meta_by_slug(BootcampChapterKey::Rulings, "floodgates-disruption")
            .expect("Lesson 5.3 must exist");
        if let WalkthroughBlock::BulletList(items) = flood.walkthrough[0] {
            assert_eq!(
                items.len(),
                3,
                "Lesson 5.3 must present 3 boxed bullets (Continuous, Lingering, Conditions)"
            );
            let mut b1 = String::new();
            visit_rich_spans_text(items[0].body, &mut |s| b1.push_str(s));
            assert!(
                b1.contains("Lonefire Blossom"),
                "Bullet 1 must cover Skill Drain's self-tribute dodge where Skill Drain is taught"
            );
        } else {
            panic!("Lesson 5.3 walkthrough[0] must be BulletList");
        }
        assert_eq!(
            flood.walkthrough.len(),
            1,
            "Lesson 5.3 must not append an unboxed prose wall after its BulletList"
        );
        let lf_where =
            lesson_meta_by_slug(BootcampChapterKey::Rulings, "leaves-field-trigger-location")
                .expect("Lesson 5.8 must exist");
        let mut lf_where_text = String::new();
        visit_walkthrough_text(lf_where.walkthrough, &mut |s| lf_where_text.push_str(s));
        assert!(lf_where_text.contains("Sangan"));
        assert!(lf_where_text.contains("Effect Veiler"));

        // Defect 6: Lesson 5.8 golden_takeaway integrates Owner vs. Controller.
        let lf = lesson_meta_by_slug(BootcampChapterKey::Rulings, "leaves-field-trigger-location")
            .expect("Lesson 5.8 must exist");
        let mut lf_take = String::new();
        visit_rich_spans_text(lf.golden_takeaway, &mut |s| lf_take.push_str(s));
        assert!(lf_take.contains("Owner"));

        // Defect 7: Module 05 short_title/subtitle plain English, no "unclassified rule", glossed MR5 / April 2020.
        let mod5 = BOOTCAMP_CHAPTERS
            .iter()
            .find(|c| c.key == BootcampChapterKey::Rulings)
            .expect("Module 05 must exist");
        assert_eq!(mod5.short_title, "Rulings & Limits");
        assert!(!mod5.subtitle.contains("OPT"));
        assert!(!SPELL_SPEED_TIERS[3]
            .members
            .to_ascii_lowercase()
            .contains("unclassified"));
        let litmus = lesson_meta_by_slug(BootcampChapterKey::Anatomy, "chain-litmus-test")
            .expect("Lesson 1.7 must exist");
        let mut litmus_text = String::new();
        visit_walkthrough_text(litmus.walkthrough, &mut |s| litmus_text.push_str(s));
        assert!(!litmus_text.to_ascii_lowercase().contains("unclassified"));
        assert!(litmus_text.contains("built-in card rule"));

        // Defect 8: Hub glossary guided path matches live 110-term count ("& 100+ more.").
        let bootcamp_ui_src = include_str!("components/bootcamp.rs");
        assert!(bootcamp_ui_src.contains("& 100+ more."));
        assert!(!bootcamp_ui_src.contains("& 90+ more."));

        // Defect 9: Lesson 5.6 five rulings, Lesson 1.8 Damage Step phrasing, Lesson 4.2 GY-Return Fusion.
        let ave = lesson_meta_by_slug(BootcampChapterKey::Rulings, "activation-vs-effect")
            .expect("Lesson 5.6 must exist");
        let mut ave_why = String::new();
        visit_rich_spans_text(ave.why_it_matters, &mut |s| ave_why.push_str(s));
        assert!(!ave_why.contains("four critical rulings"));
        assert!(ave_why.contains("five critical rulings"));
        let mut ave_take = String::new();
        visit_rich_spans_text(ave.golden_takeaway, &mut |s| ave_take.push_str(s));
        assert!(ave_take.contains("Spell/Trap Card"));

        let met = lesson_meta_by_slug(BootcampChapterKey::Anatomy, "monster-effect-types")
            .expect("Lesson 1.8 must exist");
        let mut met_text = String::new();
        visit_walkthrough_text(met.walkthrough, &mut |s| met_text.push_str(s));
        assert!(
            !met_text.contains("Damage Step") && !met_text.contains("Chain Blocking"),
            "Lesson 1.8 must stay strictly in Part 1 -> Part 2 flow without jumping ahead to Chain Blocking or Damage Step"
        );

        let fus = lesson_meta_by_slug(BootcampChapterKey::Summoning, "fusion-summoning")
            .expect("Lesson 4.2 must exist");
        let mut fus_text = String::new();
        visit_walkthrough_text(fus.walkthrough, &mut |s| fus_text.push_str(s));
        assert!(fus_text.contains("GY-Return Fusion"));
        assert!(fus_text.contains("bottom of the Deck"));
        assert!(!fus_text.contains("GY-Shuffle Fusion"));
    }

    #[test]
    fn audit_ticket_58_official_rules_accuracy_invariants() {
        // Defect 1: Lesson 2.2 distinguishes Super Polymerization (both players) vs. Accesscode Talker (opponent only).
        let ss = lesson_meta_by_slug(BootcampChapterKey::Chains, "spell-speeds-damage-step")
            .expect("Lesson 2.2 must exist");
        let mut ss_text = String::new();
        visit_walkthrough_text(ss.walkthrough, &mut |s| ss_text.push_str(s));
        assert!(!ss_text.contains("Super Polymerization and Accesscode Talker block all responses"));
        assert!(ss_text.contains("Super Polymerization stops both players from responding"));
        assert!(ss_text.contains("Accesscode Talker stops all of your opponent's responses"));

        // Defect 2: Lesson 4.6 qualifies negated activations specifically to Pendulum Scale Spell Card activations from hand.
        let pend = lesson_meta_by_slug(BootcampChapterKey::Summoning, "pendulum-scales-extra-deck")
            .expect("Lesson 4.6 must exist");
        let mut pend_text = String::new();
        visit_walkthrough_text(pend.walkthrough, &mut |s| pend_text.push_str(s));
        assert!(pend_text.contains("negated Pendulum Scale Spell Card activations from hand"));

        // Defect 4: Lesson 5.4 avoids claiming all Hand Traps are SS2 only on opponent's turn; notes SS1/SS3 exceptions.
        let ht = lesson_meta_by_slug(BootcampChapterKey::Rulings, "hand-traps-counterplay")
            .expect("Lesson 5.4 must exist");
        let mut ht_text = String::new();
        visit_walkthrough_text(ht.walkthrough, &mut |s| ht_text.push_str(s));
        assert!(!ht_text.contains("All Hand Traps act at"));
        assert!(ht_text.contains("Most Hand Traps act at"));
        assert!(ht_text.contains("Ghost Mourner & Moonlit Chill"));
        assert!(ht_text.contains("Red Reboot"));
    }

    #[test]
    fn audit_ticket_56_narrative_flow_purpose_filler_and_scope_invariants() {
        // Defect 1: Lesson 1.8 linear Part 1 (4 classes) -> Part 2 (Optional vs. Mandatory), zero Sangan duplication in Bullet 3 or proof cards.
        let met = lesson_meta_by_slug(BootcampChapterKey::Anatomy, "monster-effect-types")
            .expect("Lesson 1.8 must exist");
        if let WalkthroughBlock::BulletList(items) = met.walkthrough[0] {
            assert_eq!(items.len(), 4);
            let mut b3 = String::new();
            visit_rich_spans_text(items[2].body, &mut |s| b3.push_str(s));
            assert!(!b3.contains("Sangan"), "Bullet 3 must not duplicate Sangan");
            // Ticket .118 deduplicated Armageddon Knight out of prose since MonsterEffectTypesDiagram & MODULE1_EFFECT_TYPES_PROOFS[2] show it.
            assert!(b3.contains("Event-based effects"));
        } else {
            panic!("Lesson 1.8 walkthrough[0] must be BulletList");
        }
        assert_eq!(MODULE1_EFFECT_TYPES_PROOFS[2].card_id, 28985331);
        assert!(!MODULE1_EFFECT_TYPES_PROOFS[2].label.contains("Mandatory"));

        // Defect 2: Lesson 5.4 cohesive tutorial arc (Purpose -> Deckbuilding/Metagame -> Chokepoints -> Counterplay), zero meta-pointer filler or Excavate tangent.
        let ht = lesson_meta_by_slug(BootcampChapterKey::Rulings, "hand-traps-counterplay")
            .expect("Lesson 5.4 must exist");
        let mut ht_text = String::new();
        visit_walkthrough_text(ht.walkthrough, &mut |s| ht_text.push_str(s));
        assert!(!ht_text.contains("shown in the role cards"));
        assert!(!ht_text.contains("Excavating"));
        assert!(ht_text.contains("Consistent 1-for-1 staples"));
        assert!(ht_text.contains("Main and Side Decks"));

        // Defect 3 (updated in Ticket .60): Lesson 5.3 bridges "Conditions" cleanly without circular filler.
        let flood = lesson_meta_by_slug(BootcampChapterKey::Rulings, "floodgates-disruption")
            .expect("Lesson 5.3 must exist");
        let mut flood_text = String::new();
        visit_walkthrough_text(flood.walkthrough, &mut |s| flood_text.push_str(s));
        assert!(!flood_text.contains("officially just called a Condition"));
        assert!(flood_text.contains("Conditions"));
        assert!(flood_text.contains("built-in restrictions rather than effects"));

        // Defect 5 (updated in Ticket .67): Lesson 1.2 defines 6 Property Icons before Quick-Play rules, with Field Spell replacement moved to Lesson 3.3.
        let st = lesson_meta_by_slug(BootcampChapterKey::Anatomy, "spells-traps-icons")
            .expect("Lesson 1.2 must exist");
        if let WalkthroughBlock::BulletList(items) = st.walkthrough[0] {
            assert_eq!(items.len(), 3);
            assert_eq!(items[1].badge, Some("ICONS"));
            assert_eq!(items[2].badge, Some("QUICK"));
        } else {
            panic!("Lesson 1.2 walkthrough[0] must be BulletList");
        }
        let pz = lesson_meta_by_slug(BootcampChapterKey::Board, "playmat-zones-columns")
            .expect("Lesson 3.3 must exist");
        let mut pz_text = String::new();
        visit_walkthrough_text(pz.walkthrough, &mut |s| pz_text.push_str(s));
        assert!(pz_text.contains("independent Field Zone"));
        assert!(pz_text.contains("game mechanic"));

        // Defect 6 (refined in Ticket .118 / MIX-LIST-03): Lesson 1.5 keeps Cost vs. Effect as a symmetrical 2-item BulletList and separates Discard vs. Send wording into its own Paragraph.
        let cve = lesson_meta_by_slug(BootcampChapterKey::Anatomy, "cost-vs-effect")
            .expect("Lesson 1.5 must exist");
        if let WalkthroughBlock::BulletList(items) = cve.walkthrough[0] {
            assert_eq!(items.len(), 2);
            assert_eq!(items[0].badge, Some("COST"));
            assert_eq!(items[1].badge, Some("EFFECT"));
        } else {
            panic!("Lesson 1.5 walkthrough[0] must be BulletList");
        }
        if let WalkthroughBlock::Paragraph(spans) = cve.walkthrough[1] {
            let mut wording_text = String::new();
            visit_rich_spans_text(spans, &mut |s| wording_text.push_str(s));
            assert!(wording_text.contains("Discard vs. Send from Hand"));
        } else {
            panic!("Lesson 1.5 walkthrough[1] must be a separate Paragraph for Discard vs. Send");
        }

        // Defect 7: Lesson 2.5 orders Fizzling != Negation before concise Activation Legality Upfront.
        let fizz = lesson_meta_by_slug(
            BootcampChapterKey::Chains,
            "fizzling-resolving-without-effect",
        )
        .expect("Lesson 2.5 must exist");
        let mut fizz_p1 = String::new();
        if let WalkthroughBlock::Paragraph(s) = fizz.walkthrough[1] {
            visit_rich_spans_text(s, &mut |t| fizz_p1.push_str(t));
        }
        let mut fizz_p2 = String::new();
        if let WalkthroughBlock::Paragraph(s) = fizz.walkthrough[2] {
            visit_rich_spans_text(s, &mut |t| fizz_p2.push_str(t));
        }
        assert!(fizz_p1.contains("Why Fizzling Is Not Negation"));
        assert!(fizz_p2.contains("Activation Legality Upfront"));
        assert!(!fizz_p2.contains("Pot of Desires"));

        // Defect 8: Lesson 2.7 opens with the plain-English "Last Event" Rule paragraph.
        let mtt = lesson_meta_by_slug(BootcampChapterKey::Chains, "conjunctions-missing-timing")
            .expect("Lesson 2.7 must exist");
        let mut mtt_open = String::new();
        if let WalkthroughBlock::Paragraph(s) = mtt.walkthrough[0] {
            visit_rich_spans_text(s, &mut |t| mtt_open.push_str(t));
        } else {
            panic!("Lesson 2.7 must open with the 'Last Event' Rule paragraph");
        }
        assert!(mtt_open.contains("Last Event"));

        // Defect 9 (updated in Ticket .93 PED-11): Lesson 3.4 follows chronological combat order (Positions -> 4 Steps & Replay -> Combat Math -> Stats & LP Types -> Damage Step).
        let bp = lesson_meta_by_slug(BootcampChapterKey::Board, "battle-phase-combat-replay")
            .expect("Lesson 3.4 must exist");
        if let WalkthroughBlock::BulletList(items) = bp.walkthrough[0] {
            let badges: Vec<_> = items.iter().map(|i| i.badge).collect();
            assert_eq!(
                badges,
                vec![
                    Some("POS"),
                    Some("4 STEPS"),
                    Some("COMBAT"),
                    Some("STATS"),
                    Some("DAMAGE"),
                ]
            );
        } else {
            panic!("Lesson 3.4 walkthrough[0] must be BulletList");
        }

        // Defect 10: Lesson 3.5 separates Flip Summon out of the 1/TURN bullet.
        let mds = lesson_meta_by_slug(BootcampChapterKey::Board, "main-deck-summoning")
            .expect("Lesson 3.5 must exist");
        if let WalkthroughBlock::BulletList(items) = mds.walkthrough[0] {
            assert_eq!(items[0].badge, Some("1/TURN"));
            assert!(!items[0].lead.contains("Flip"));
            assert_eq!(items[1].badge, Some("FLIP"));
        } else {
            panic!("Lesson 3.5 walkthrough[0] must be BulletList");
        }

        // Defect 11: Lesson 4.3 puts basic rules before Synchro Climbing/Quick Synchro; Lesson 4.5 keeps EMZ rules contiguous first.
        let syn = lesson_meta_by_slug(BootcampChapterKey::Summoning, "synchro-summoning")
            .expect("Lesson 4.3 must exist");
        if let WalkthroughBlock::BulletList(items) = syn.walkthrough[0] {
            let badges: Vec<_> = items.iter().map(|i| i.badge).collect();
            assert_eq!(
                badges,
                vec![Some("LEVELS"), Some("LEGAL"), Some("CLIMB"), Some("QUICK")]
            );
        } else {
            panic!("Lesson 4.3 walkthrough[0] must be BulletList");
        }
        let lnk = lesson_meta_by_slug(BootcampChapterKey::Summoning, "link-emz-colinking")
            .expect("Lesson 4.5 must exist");
        if let WalkthroughBlock::BulletList(items) = lnk.walkthrough[1] {
            let badges: Vec<_> = items.iter().map(|i| i.badge).collect();
            assert_eq!(
                badges,
                vec![Some("EXTRA ZONE"), Some("CLIMB"), Some("NO DEF")]
            );
        } else {
            panic!("Lesson 4.5 walkthrough[1] must be BulletList");
        }

        // Defect 12: Lesson 5.5 Bullet 2 explains activate vs. use on negated activation.
        let opt = lesson_meta_by_slug(BootcampChapterKey::Rulings, "opt-rules")
            .expect("Lesson 5.5 must exist");
        if let WalkthroughBlock::BulletList(items) = opt.walkthrough[0] {
            let mut b2 = String::new();
            visit_rich_spans_text(items[1].body, &mut |s| b2.push_str(s));
            assert!(b2.contains("activation is negated"));
        } else {
            panic!("Lesson 5.5 walkthrough[0] must be BulletList");
        }

        // Defect 13 (refined in Ticket .118 / MIX-LIST-07): Lesson 5.6 separates the top-level split definition (Paragraph), 3 ruling consequences (topic-badged BulletList), and Spell/Trap Card vs. Effect split (Paragraph).
        let ave = lesson_meta_by_slug(BootcampChapterKey::Rulings, "activation-vs-effect")
            .expect("Lesson 5.6 must exist");
        assert!(
            matches!(ave.walkthrough[0], WalkthroughBlock::Paragraph(_))
                && matches!(ave.walkthrough[1], WalkthroughBlock::BulletList(items) if items.len() == 3)
                && matches!(ave.walkthrough[2], WalkthroughBlock::Paragraph(_)),
            "Lesson 5.6 must separate top-level definition Paragraph, 3-item consequences BulletList, and Spell/Trap split Paragraph"
        );

        // Defect 14 (updated in Ticket .60): Lesson 5.8 removes unnecessary "April 2020" patch trivia.
        let lf = lesson_meta_by_slug(BootcampChapterKey::Rulings, "leaves-field-trigger-location")
            .expect("Lesson 5.8 must exist");
        let mut lf_all = String::new();
        visit_rich_spans_text(lf.why_it_matters, &mut |s| lf_all.push_str(s));
        visit_walkthrough_text(lf.walkthrough, &mut |s| lf_all.push_str(s));
        visit_rich_spans_text(lf.common_mistake, &mut |s| lf_all.push_str(s));
        visit_rich_spans_text(lf.golden_takeaway, &mut |s| lf_all.push_str(s));
        assert_eq!(
            lf_all.matches("April 2020").count(),
            0,
            "Lesson 5.8 must omit unnecessary April 2020 patch trivia"
        );

        // Defect 15: CHAIN_LIFO_STEPS removes repeated '(covered in Lesson 2.2)' filler.
        for step in CHAIN_LIFO_STEPS {
            assert!(
                !step.ruling_callout.contains("(covered in Lesson 2.2)"),
                "CHAIN_LIFO_STEPS step {} must not repeat '(covered in Lesson 2.2)'",
                step.step_num
            );
        }
    }

    #[test]
    fn audit_ticket_59_duel_board_initial_steps_and_arc_colors_invariants() {
        use std::cell::RefCell;
        use std::rc::Rc;
        use ygo_psct_core::gist::extract_card_gist;
        use ygo_psct_core::types::{CardType, LinkMarkers};
        use ygo_psct_core::visualizer::{ActionKind, MoveReason, StepTiming, VisualStep};

        let index = CardIndex::cached_corpus_index();
        let resolve_opening_step = |scenario: &BoardSpotlightScenario| {
            let card = index
                .get_card(scenario.card_id)
                .expect("scenario card must exist in index");
            let doc = Rc::new(ygo_psct_core::compile_card(card, Some(index)));
            let steps_vec: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let visual_steps: Rc<[VisualStep]> = Rc::from(steps_vec);
            let gist = Rc::new(extract_card_gist(card, &doc, &visual_steps));
            let link_markers = card
                .card_type
                .contains(CardType::LINK)
                .then(|| LinkMarkers::from_bits_truncate(card.def as u32));
            let cache = RefCell::new(None);
            let meta = crate::components::duel_board::resolve_or_compute_board_meta_cached(
                &cache,
                Some(&doc),
                Some(&gist),
                &visual_steps,
                Some(card.card_type),
                link_markers,
            );
            let tab = meta
                .actionable_tabs
                .get(scenario.initial_effect_index)
                .expect("initial_effect_index must resolve");
            let entry = crate::components::duel_board::resolve_effect_entry_selection_at_stop(
                &visual_steps,
                &meta.modal_groups,
                Some(tab.block_span),
                tab.step_start,
                tab.step_count,
                scenario.initial_stop_offset,
            );
            let (step_idx, _count) = entry
                .entry_frame()
                .expect("entry stop must resolve to a Frame");
            visual_steps[step_idx].clone()
        };

        // Defect 1: Lesson 5.4 Ash Blossom opens on Step 2 (Negate Effect).
        assert_eq!(INLINE_BOARD_HAND_TRAPS[0].initial_stop_offset, 1);
        let ash_step = resolve_opening_step(&INLINE_BOARD_HAND_TRAPS[0]);
        assert_eq!(ash_step.timing, StepTiming::Resolution);
        assert_eq!(ash_step.action, ActionKind::Negate);

        // Defect 2: Lesson 5.3 Dimension Shifter opens on Step 2 (Effect Banish).
        assert_eq!(INLINE_BOARD_FLOODGATES[0].initial_stop_offset, 1);
        let shifter_step = resolve_opening_step(&INLINE_BOARD_FLOODGATES[0]);
        assert_eq!(shifter_step.timing, StepTiming::Resolution);
        assert_eq!(shifter_step.action, ActionKind::Move);
        assert_eq!(shifter_step.move_reason, Some(MoveReason::Banish));

        // Defect 3: Lesson 4.4 Dingirsu opens on modal Branch 1B (Banished -> Xyz Overlay Attach).
        assert_eq!(INLINE_BOARD_XYZ_OVERLAY[0].initial_effect_index, 2);
        assert_eq!(INLINE_BOARD_XYZ_OVERLAY[0].initial_stop_offset, 1);
        let dingirsu_step = resolve_opening_step(&INLINE_BOARD_XYZ_OVERLAY[0]);
        assert_eq!(dingirsu_step.action, ActionKind::Move);
        assert_eq!(dingirsu_step.move_reason, Some(MoveReason::Attach));

        // Defect 4: Lesson 3.7 & Duel Board captions accurately describe Sky Blue / Indigo resolution arcs (never "Emerald").
        let lab = lesson_meta_by_slug(BootcampChapterKey::Board, "live-board-lab")
            .expect("Lesson 3.7 must exist");
        let mut lab_all = String::new();
        visit_rich_spans_text(lab.why_it_matters, &mut |s| lab_all.push_str(s));
        visit_walkthrough_text(lab.walkthrough, &mut |s| lab_all.push_str(s));
        visit_rich_spans_text(lab.common_mistake, &mut |s| lab_all.push_str(s));
        assert!(!lab_all.to_ascii_lowercase().contains("emerald"));
        assert!(lab_all.contains("Sky Blue"));
        assert!(lab_all.contains("Indigo"));
        assert!(BOARD_SPOTLIGHT_SCENARIOS[0]
            .what_to_watch
            .contains("Sky Blue"));
        assert!(BOARD_SPOTLIGHT_SCENARIOS[1]
            .what_to_watch
            .contains("Indigo"));
        assert!(INLINE_BOARD_COST_VS_EFFECT[1]
            .what_to_watch
            .contains("Sky Blue"));
    }

    #[test]
    fn audit_v13_tickets_70_to_74_regression_invariants() {
        let index = CardIndex::cached_corpus_index();

        // 1. Glossary naming standardization (ZERO user-facing "Jargon Guide" / "Jargon Terms").
        let glossary_ch = BOOTCAMP_CHAPTERS[5];
        assert_eq!(glossary_ch.key, BootcampChapterKey::Glossary);
        assert_eq!(glossary_ch.short_title, "Glossary");
        assert_eq!(glossary_ch.title, "Yu-Gi-Oh! Glossary");
        let bootcamp_ui_src = include_str!("components/bootcamp.rs");
        assert!(!bootcamp_ui_src.contains("Jargon Guide"));
        assert!(!bootcamp_ui_src.contains("Jargon Terms"));
        assert!(!bootcamp_ui_src.contains("Jargon & Terms"));
        assert!(!bootcamp_ui_src.contains("searchable jargon terms"));

        // 2. Lesson 1.2 9-tab Spell/Trap subtype showcase (all 6 Spells + all 3 Traps) + Series-10 bounds.
        assert_eq!(SPELL_TRAP_ANATOMY_TABS.len(), 9);
        assert_eq!(SPELL_TRAP_ANATOMY_TABS[0].card_id, 32807846); // Reinforcement of the Army (Normal Spell)
        assert_eq!(SPELL_TRAP_ANATOMY_TABS[1].card_id, 5318639); // Mystical Space Typhoon (Quick-Play Spell)
        assert_eq!(SPELL_TRAP_ANATOMY_TABS[2].card_id, 57103969); // Fire Formation - Tenki (Continuous Spell)
        assert_eq!(SPELL_TRAP_ANATOMY_TABS[3].card_id, 62265044); // Dragon Ravine (Field Spell)
        assert_eq!(SPELL_TRAP_ANATOMY_TABS[4].card_id, 56747793); // United We Stand (Equip Spell)
        assert_eq!(SPELL_TRAP_ANATOMY_TABS[5].card_id, 21082832); // Chaos Form (Ritual Spell)
        assert_eq!(SPELL_TRAP_ANATOMY_TABS[6].card_id, 94192409); // Compulsory Evacuation Device (Normal Trap)
        assert_eq!(SPELL_TRAP_ANATOMY_TABS[7].card_id, 82732705); // Skill Drain (Continuous Trap)
        assert_eq!(SPELL_TRAP_ANATOMY_TABS[8].card_id, 41420027); // Solemn Judgment (Counter Trap)
        for tab in SPELL_TRAP_ANATOMY_TABS {
            assert!(index.get_card(tab.card_id).is_some());
            assert_eq!(tab.landmarks.len(), 5);
            for lm in tab.landmarks {
                assert!(lm.x + lm.w <= 813 && lm.y + lm.h <= 1185);
            }
        }

        // 3. Lesson 1.9 Reading Lab opens on Solemn Strike (40605147) and includes Kashtira Fenrir (32909498), never MST (5318639).
        assert_eq!(PSCT_DISSECTOR_CARDS[0].card_id, 40605147);
        assert_eq!(PSCT_DISSECTOR_CARDS[4].card_id, 32909498);
        assert!(PSCT_DISSECTOR_CARDS.iter().all(|c| c.card_id != 5318639));
        let strike = index
            .get_card(40605147)
            .expect("Solemn Strike must exist in corpus");
        let strike_doc = ygo_psct_core::compile_card(strike, Some(index));
        assert!(!strike_doc.monster_blocks.is_empty());

        // 4. 140-term Glossary (28x5 exact grid multiple) with all foundational terms & zero PSCT leakage.
        assert_eq!(GLOSSARY_TERMS.len(), 140);
        assert_eq!(GLOSSARY_TERMS.len() % 5, 0);
        assert_eq!(
            item_count_label_for_chapter(BootcampChapterKey::Glossary),
            "140 Terms"
        );
        for expected_id in [
            "fusion-summon",
            "synchro-summon",
            "xyz-summon",
            "link-summon",
            "pendulum-summon",
            "level",
            "attribute",
            "monster-type",
            "tribute-summon",
            "modal-effect",
        ] {
            assert!(
                GLOSSARY_TERMS.iter().any(|t| t.id == expected_id),
                "Missing required core Glossary term `{expected_id}`"
            );
        }

        // 5. Proofreader 1 TCG rules accuracy regressions.
        let bp_term = GLOSSARY_TERMS
            .iter()
            .find(|t| t.id == "battle-position")
            .expect("battle-position must exist");
        assert!(bp_term.summary.contains("once per turn in Main Phase"));
        assert!(!bp_term.summary.contains("once per Main Phase"));

        let link_lesson =
            lesson_meta_by_slug(BootcampChapterKey::Summoning, "link-emz-colinking").unwrap();
        let mut link_txt = String::new();
        visit_walkthrough_text(link_lesson.walkthrough, &mut |s| link_txt.push_str(s));
        assert!(link_txt.contains("S:P Little Knight"));

        let phases_lesson = lesson_meta_by_slug(BootcampChapterKey::Board, "turn-phases").unwrap();
        let mut phases_txt = String::new();
        visit_walkthrough_text(phases_lesson.walkthrough, &mut |s| phases_txt.push_str(s));
        assert!(phases_txt.contains("Albion the Branded Dragon"));
        assert!(phases_txt.contains("without starting a Chain"));

        let battle_lesson =
            lesson_meta_by_slug(BootcampChapterKey::Board, "battle-phase-combat-replay").unwrap();
        let mut battle_txt = String::new();
        visit_walkthrough_text(battle_lesson.walkthrough, &mut |s| battle_txt.push_str(s));
        assert!(battle_txt.contains("Gren Maju Da Eiza"));

        // 6. All 30 v14 first-principles HTML/CSS diagrams use RichSpansView, crisp 14–20px IconSvg glyphs,
        // zero DiagPillBar tab-accordions, zero SVG text elements, exact 13 signals (5 spotlight + 8 direct-manipulation),
        // and zero PSCT / Macro Cosmos / ATK mods / Xyz mats leaks.
        let diag_src = include_str!("components/bootcamp_diagrams.rs");
        assert!(!diag_src.to_ascii_lowercase().contains("psct"));
        assert!(!diag_src.contains("Macro Cosmos"));
        assert!(!diag_src.contains("ATK mods"));
        assert!(!diag_src.contains("Xyz mats"));
        assert!(!diag_src.contains("DiagPillBar"));
        assert!(!diag_src.contains("<text"));
        assert!(!diag_src.contains("text {"));
        assert_eq!(diag_src.matches("pub fn ").count(), 30);
        assert_eq!(diag_src.matches("use_signal(").count(), 13);
        assert!(diag_src.contains("RichSpansView"));
        assert!(diag_src.contains("IconSvg"));
    }

    #[test]
    fn audit_v16_tickets_81_to_85_regression_invariants() {
        use ygo_psct_core::types::CardType;

        let index = CardIndex::cached_corpus_index();
        let diag_src = include_str!("components/bootcamp_diagrams.rs");

        // 1. Lesson 1.2 9-tab Spell/Trap subtype showcase (Tickets .81, .82, .84, .85).
        assert_eq!(SPELL_TRAP_ANATOMY_TABS.len(), 9);
        let expected_tabs: [(&str, u32, CardType, CardType); 9] = [
            (
                "Normal Spell",
                32807846,
                CardType::SPELL,
                CardType::QUICKPLAY
                    | CardType::CONTINUOUS
                    | CardType::FIELD
                    | CardType::EQUIP
                    | CardType::RITUAL,
            ),
            (
                "Quick-Play Spell ⚡",
                5318639,
                CardType::SPELL | CardType::QUICKPLAY,
                CardType::empty(),
            ),
            (
                "Continuous Spell ∞",
                57103969,
                CardType::SPELL | CardType::CONTINUOUS,
                CardType::empty(),
            ),
            (
                "Field Spell ✦",
                62265044,
                CardType::SPELL | CardType::FIELD,
                CardType::empty(),
            ),
            (
                "Equip Spell ✚",
                56747793,
                CardType::SPELL | CardType::EQUIP,
                CardType::empty(),
            ),
            (
                "Ritual Spell 🔥",
                21082832,
                CardType::SPELL | CardType::RITUAL,
                CardType::empty(),
            ),
            (
                "Normal Trap",
                94192409,
                CardType::TRAP,
                CardType::CONTINUOUS | CardType::COUNTER,
            ),
            (
                "Continuous Trap ∞",
                82732705,
                CardType::TRAP | CardType::CONTINUOUS,
                CardType::empty(),
            ),
            (
                "Counter Trap ↩",
                41420027,
                CardType::TRAP | CardType::COUNTER,
                CardType::empty(),
            ),
        ];
        let mut seen_ids = std::collections::HashSet::new();
        let mut seen_prefixes = std::collections::HashSet::new();
        for (idx, (label, cid, required_flags, forbidden_flags)) in expected_tabs.iter().enumerate()
        {
            let tab = SPELL_TRAP_ANATOMY_TABS[idx];
            assert_eq!(tab.tab_label, *label);
            assert_eq!(tab.card_id, *cid);
            assert_eq!(tab.default_idx, 2);
            assert!(seen_ids.insert(tab.card_id));
            assert!(seen_prefixes.insert(tab.svg_id_prefix));
            let card = index
                .get_card(*cid)
                .unwrap_or_else(|| panic!("Spell/Trap showcase card {cid} must exist"));
            assert!(
                card.card_type.contains(*required_flags),
                "Card {} ({}) must have {:?}",
                card.name,
                cid,
                required_flags
            );
            assert!(
                !card.card_type.intersects(*forbidden_flags),
                "Card {} ({}) must not have {:?}",
                card.name,
                cid,
                forbidden_flags
            );
            assert_eq!(tab.landmarks.len(), 5);
            for (lm_idx, lm) in tab.landmarks.iter().enumerate() {
                assert_eq!(lm.number as usize, lm_idx + 1);
                assert!(lm.x + lm.w <= 813 && lm.y + lm.h <= 1185);
                assert!(lm.pin_x <= 813 && lm.pin_y <= 1185);
            }
        }
        let st_lesson =
            lesson_meta_by_slug(BootcampChapterKey::Anatomy, "spells-traps-icons").unwrap();
        let mut st_txt = String::new();
        visit_walkthrough_text(st_lesson.walkthrough, &mut |s| st_txt.push_str(s));
        assert!(!st_txt.contains("Switch across all 9 showcase tabs"));
        assert!(!st_txt.contains("3 showcase tabs"));
        assert!(!st_txt.contains("How to Read This Card:"));

        // 2. Ticket .83 (Proofreader 1): Foolish Burial pill & Spell Counter ruling accuracy.
        assert!(diag_src.contains("EFFECT (AFTER ; / NO ;)"));
        assert!(!diag_src.contains("\"EFFECT (AFTER ;)\""));
        let sc = GLOSSARY_TERMS
            .iter()
            .find(|t| t.id == "spell-counter")
            .expect("spell-counter must exist");
        assert!(sc
            .summary
            .contains("placed on face-up cards when Spell Cards resolve"));
        assert!(!sc.summary.contains("resolve face-up"));

        // 3. Ticket .85 (Proofreader 2): Diagram pedagogy, terminology & link accuracy.
        assert!(diag_src.contains("No icon · Main Phase only"));
        assert!(!diag_src.contains("No icon · Spell Speed 1"));
        assert!(diag_src.contains("Magenta frame · Must Set"));
        assert!(!diag_src.contains("Pink frame · Must Set"));
        assert!(diag_src.contains("SKIP TURN 1"));
        assert!(!diag_src.contains("\"SKIP T1\""));
        assert!(diag_src.contains("Hand Traps & Board Breakers (5.4)"));
        assert!(!diag_src.contains("Field Breakers (5.1)"));
        assert!(diag_src.contains("\"Tier 1\"") && diag_src.contains("\"Tier 4\""));
        assert!(diag_src.contains("4. Flip Face-Down (Book of Moon)"));
        assert!(!diag_src.contains("4. Flip FD (Book of Moon)"));
        assert!(diag_src.contains("Spell Counter Placement"));
        assert!(diag_src.contains("SPELL/TRAP CARD vs. EFFECT"));
        assert!(diag_src.contains("Zone & Flip Rules (5.8)"));

        // 4. Ticket .81 (Proofreader 3): Glossary linked-lesson coverage, TCG/OCG expansion, BossProtections "Blocked".
        let l15 = lesson_meta_by_slug(BootcampChapterKey::Anatomy, "cost-vs-effect").unwrap();
        let mut l15_txt = String::new();
        visit_walkthrough_text(l15.walkthrough, &mut |s| l15_txt.push_str(s));
        assert!(l15_txt.contains("Mill"));

        let l31 =
            lesson_meta_by_slug(BootcampChapterKey::Board, "duel-setup-win-conditions").unwrap();
        let mut l31_txt = String::new();
        visit_walkthrough_text(l31.walkthrough, &mut |s| l31_txt.push_str(s));
        assert!(l31_txt.contains("Brick"));
        assert!(l31_txt.contains("FTK (First-Turn Kill)"));
        assert!(l31_txt.contains("TCG (Trading Card Game)"));
        assert!(l31_txt.contains("OCG (Official Card Game)"));

        let l54 =
            lesson_meta_by_slug(BootcampChapterKey::Rulings, "hand-traps-counterplay").unwrap();
        let mut l54_txt = String::new();
        visit_walkthrough_text(l54.walkthrough, &mut |s| l54_txt.push_str(s));
        assert!(l54_txt.contains("Engine") && l54_txt.contains("Non-Engine"));

        // Updated by Ticket .111 / ED-32: off-topic Omni-Negate parenthetical removed from Lesson 5.6's per-turn limit bullet.
        let l56 = lesson_meta_by_slug(BootcampChapterKey::Rulings, "activation-vs-effect").unwrap();
        let mut l56_txt = String::new();
        visit_walkthrough_text(l56.walkthrough, &mut |s| l56_txt.push_str(s));
        assert!(!l56_txt.contains("Omni-Negate"));

        assert!(diag_src.contains("WHAT'S BLOCKED vs. WHAT WORKS"));
        assert!(diag_src.contains("Blocked: "));
        assert!(!diag_src.contains("Bounces: "));
        assert!(!diag_src.contains("pops it"));
        assert!(diag_src.contains("card(\"Bystial Magnamhut\", 33854624)"));
    }

    #[test]
    fn audit_v24_ticket_111_proofreader2_regression_invariants() {
        // GRAM-01 & ED-22: Lesson 3.5 Ritual grammar & Token scope.
        let l35 = lesson_meta_by_slug(BootcampChapterKey::Board, "main-deck-summoning").unwrap();
        let mut l35_txt = String::new();
        visit_walkthrough_text(l35.walkthrough, &mut |s| l35_txt.push_str(s));
        assert!(l35_txt.contains("Sprite's Blessing"));
        assert!(l35_txt.contains("exactly equal"));
        assert!(l35_txt.contains("At resolution, Tribute monsters"));
        assert!(!l35_txt.contains("Xyz Material"));
        assert!(!SUMMONING_MECHANICS[3].ruling_tip.contains("Module 04"));
        assert!(!SUMMONING_MECHANICS[3].ruling_tip.contains("Xyz Material"));

        // GRAM-02: End Phase summary grammar.
        assert_eq!(
            TURN_PHASE_REFERENCE[5].summary,
            "Resolve End Phase triggers, let end-of-turn effects expire, and then discard down to 6 cards in hand."
        );

        // GRAM-04: Lesson 3.4 Damage Step plain English.
        let l34 =
            lesson_meta_by_slug(BootcampChapterKey::Board, "battle-phase-combat-replay").unwrap();
        let mut l34_txt = String::new();
        visit_walkthrough_text(l34.walkthrough, &mut |s| l34_txt.push_str(s));
        assert!(l34_txt.contains("effects that specifically mention the Damage Step"));
        assert!(!l34_txt.contains("Damage Step-explicit"));

        // ED-01 & ED-02: Lesson 1.1 clean card anatomy.
        let l11 = lesson_meta_by_slug(BootcampChapterKey::Anatomy, "reading-a-monster").unwrap();
        let mut l11_txt = String::new();
        visit_walkthrough_text(l11.walkthrough, &mut |s| l11_txt.push_str(s));
        assert!(!l11_txt.contains("3-copy"));
        assert!(!l11_txt.contains("free Normal Summon from hand, orange Effect frame"));
        assert!(!ANATOMY_LANDMARKS[0].description.contains("3-copy"));

        // ED-03, ED-04, ED-05, ED-06: Lesson 1.2 clean Property Icon & Effect Box scope.
        let l12 = lesson_meta_by_slug(BootcampChapterKey::Anatomy, "spells-traps-icons").unwrap();
        let mut l12_txt = String::new();
        visit_walkthrough_text(l12.walkthrough, &mut |s| l12_txt.push_str(s));
        assert!(!l12_txt.contains("slow, Main Phase only"));
        assert!(!l12_txt.contains("dedicated Field Zone"));
        assert!(!NORMAL_SPELL_ANATOMY_LANDMARKS[2]
            .description
            .contains("Main Phase only"));
        assert!(!SPELL_ANATOMY_LANDMARKS[4].description.contains("semicolon"));
        assert!(!NORMAL_TRAP_ANATOMY_LANDMARKS[4]
            .description
            .contains("semicolon"));
        assert!(!CONTINUOUS_TRAP_ANATOMY_LANDMARKS[4]
            .description
            .contains("still be activated"));

        // ED-09 & ED-10: Lesson 1.5 preserves Mill without Dimension Shifter detour.
        let l15 = lesson_meta_by_slug(BootcampChapterKey::Anatomy, "cost-vs-effect").unwrap();
        let mut l15_txt = String::new();
        visit_walkthrough_text(l15.walkthrough, &mut |s| l15_txt.push_str(s));
        assert!(l15_txt.contains("(a Mill)"));
        assert!(!l15_txt.contains("Dimension Shifter"));

        // ED-11, ED-12, ED-16: Clean Module 01/02 boundaries.
        let l19 = lesson_meta_by_slug(BootcampChapterKey::Anatomy, "reading-lab").unwrap();
        let mut l19_txt = String::new();
        visit_walkthrough_text(l19.walkthrough, &mut |s| l19_txt.push_str(s));
        assert!(!l19_txt.contains("and if you do"));
        let l21 = lesson_meta_by_slug(BootcampChapterKey::Chains, "chains-lifo").unwrap();
        let mut l21_txt = String::new();
        visit_walkthrough_text(l21.walkthrough, &mut |s| l21_txt.push_str(s));
        assert!(!l21_txt.contains("Spell Speed 2"));
        assert!(!l21_txt.contains("Spell Speed 3"));
        assert!(!CHAIN_LIFO_CARDS[1].empty_prompt.contains("Spell Speed"));
        assert!(!CHAIN_LIFO_CARDS[2].empty_prompt.contains("Spell Speed"));
        assert!(!MODULE2_FIZZLE_PROOFS[2].takeaway.contains("negates"));

        // ED-23..ED-30: Module 04 clean anatomy & scope.
        assert!(!FUSION_ANATOMY_LANDMARKS[6]
            .description
            .contains("Extra Monster Zone"));
        assert!(!SYNCHRO_ANATOMY_LANDMARKS[4]
            .description
            .contains("Chain Block"));
        assert!(!SYNCHRO_ANATOMY_LANDMARKS[5]
            .description
            .contains("Master Rule 5"));
        assert!(!XYZ_ANATOMY_LANDMARKS[2]
            .description
            .contains("Overlay Materials"));
        assert!(!XYZ_ANATOMY_LANDMARKS[5]
            .description
            .contains("Extra Monster Zone"));
    }

    #[test]
    fn audit_v28_ticket_118_dedup_mixed_list_and_style_invariants() {
        // DUP-LESSON-02: Lesson 1.4 MODULE1_COST_PROOFS uses One for One (2295440) instead of MST (5318639).
        assert!(
            MODULE1_COST_PROOFS.iter().any(|p| p.card_id == 2295440),
            "MODULE1_COST_PROOFS must feature One for One (2295440) as pure non-targeting cost proof"
        );
        assert!(
            !MODULE1_COST_PROOFS.iter().any(|p| p.card_id == 5318639),
            "MODULE1_COST_PROOFS must not duplicate MST (5318639) from 1.6 targeting"
        );

        // MIX-LIST-02 & MIX-LIST-03: 2.2 uses BulletList (not LadderList) and 2.3 uses BulletList (not StepList).
        let l22 =
            lesson_meta_by_slug(BootcampChapterKey::Chains, "spell-speeds-damage-step").unwrap();
        assert!(matches!(
            l22.walkthrough[0],
            WalkthroughBlock::BulletList(_)
        ));
        let l23 =
            lesson_meta_by_slug(BootcampChapterKey::Chains, "priority-fast-effect-timing").unwrap();
        assert!(matches!(
            l23.walkthrough[0],
            WalkthroughBlock::BulletList(_)
        ));

        // MIX-LIST-08: Zero redundant hardcoded "1. "/"2. "/"3. " prefixes in StructuredListItem leads when badges/counters render.
        for chapter in BOOTCAMP_CHAPTERS {
            for lesson in lessons_for_chapter(chapter.key) {
                for block in lesson.walkthrough {
                    let items = match block {
                        WalkthroughBlock::BulletList(items)
                        | WalkthroughBlock::StepList(items)
                        | WalkthroughBlock::LadderList(items) => *items,
                        WalkthroughBlock::Paragraph(_) => &[],
                    };
                    for item in items {
                        assert!(
                            !item.lead.starts_with("1. ")
                                && !item.lead.starts_with("2. ")
                                && !item.lead.starts_with("3. ")
                                && !item.lead.starts_with("4. "),
                            "Lesson {} list item `{}` must not carry redundant hardcoded numbering prefix",
                            lesson.code,
                            item.lead
                        );
                    }
                }
            }
        }

        // STYLE-FLUFF-01..04: Zero banned filler/cringe words in all rendered user-facing copy.
        let banned = [
            "crisp",
            "cleanly",
            "classic",
            "iconic",
            "golden semicolon",
            "uniquely flexible",
            "tournament-deciding",
            "completely invincible",
            "universal glue",
            "demystif",
            "folds to",
            "pivotal",
            "mind game",
            "gold standard",
            "sniping",
            "jargon guide",
        ];
        let mut all_copy = String::new();
        for chapter in BOOTCAMP_CHAPTERS {
            all_copy.push_str(chapter.title);
            all_copy.push(' ');
            all_copy.push_str(chapter.subtitle);
            all_copy.push(' ');
            for lesson in lessons_for_chapter(chapter.key) {
                all_copy.push_str(lesson.title);
                all_copy.push(' ');
                visit_rich_spans_text(lesson.why_it_matters, &mut |s| all_copy.push_str(s));
                visit_walkthrough_text(lesson.walkthrough, &mut |s| all_copy.push_str(s));
                visit_rich_spans_text(lesson.common_mistake, &mut |s| all_copy.push_str(s));
                visit_rich_spans_text(lesson.golden_takeaway, &mut |s| all_copy.push_str(s));
            }
        }
        for term in GLOSSARY_TERMS {
            all_copy.push_str(term.term);
            all_copy.push(' ');
            all_copy.push_str(term.summary);
            all_copy.push(' ');
            all_copy.push_str(term.visual_cue);
            all_copy.push(' ');
        }
        let lower = all_copy.to_ascii_lowercase();
        for phrase in banned {
            assert!(
                !lower.contains(phrase),
                "Banned filler/cringe phrase `{phrase}` found in Bootcamp copy"
            );
        }
    }

    #[test]
    fn audit_v29_tickets_120_121_invariants() {
        let diag_src = include_str!("components/bootcamp_diagrams.rs");

        // D1 / Ticket .123: Lesson 1.9 visually separates Quoted Names/Archetypes (Sky-Blue Band 1)
        // from Choose-One Bullets (Amber Band 2) with zero "PART 1"/"PART 2" text headings and zero verbatim prose duplication.
        let bootcamp_ui_src = include_str!("components/bootcamp.rs");
        let l19 = lesson_meta_by_slug(
            BootcampChapterKey::Anatomy,
            "quoted-names-archetypes-bullets",
        )
        .expect("Lesson 1.9 must exist");
        assert_eq!(l19.walkthrough.len(), 2);
        assert!(matches!(
            l19.walkthrough[0],
            WalkthroughBlock::BulletList(_)
        ));
        assert!(matches!(
            l19.walkthrough[1],
            WalkthroughBlock::BulletList(_)
        ));
        let mut l19_txt = String::new();
        visit_rich_spans_text(l19.why_it_matters, &mut |s| l19_txt.push_str(s));
        visit_walkthrough_text(l19.walkthrough, &mut |s| l19_txt.push_str(s));
        assert!(!l19_txt.to_ascii_uppercase().contains("PART 1"));
        assert!(!l19_txt.to_ascii_uppercase().contains("PART 2"));
        assert!(!diag_src.to_ascii_uppercase().contains("PART 1"));
        assert!(!diag_src.to_ascii_uppercase().contains("PART 2"));
        assert!(!bootcamp_ui_src.contains("bootcamp-part-heading"));
        assert!(!bootcamp_ui_src.contains("bootcamp-concept-band tone-sky"));
        assert!(!bootcamp_ui_src.contains("bootcamp-concept-band tone-amber"));
        assert!(bootcamp_ui_src.contains("\"data-concept-band\": \"names-archetypes-mentions\""));
        assert!(bootcamp_ui_src.contains("\"data-concept-band\": \"choose-one-bullets\""));
        assert!(bootcamp_ui_src.contains("h2 { class: \"bootcamp-band-heading\""));
        assert!(bootcamp_ui_src.contains("band1_heading: \"Quoted Names, Archetypes & Mentions\""));
        assert!(bootcamp_ui_src
            .contains("band2_heading: \"Bullet Lists (●) & Numbered Effects (① ②)\""));
        if let WalkthroughBlock::BulletList(items) = l19.walkthrough[1] {
            assert_eq!(
                items.len(),
                3,
                "Lesson 1.9 Band 2 must separate Choice Bullets, Trigger-List Bullets, and ① ② Dividers into 3 clear items"
            );
        }
        assert!(!l19_txt.contains("Blue-Eyes White Dragon"));
        assert!(!l19_txt.contains("Fallen of Albaz"));
        assert!(!l19_txt.contains("Ash Blossom & Joyous Spring"));
        assert_eq!(MODULE1_SYNTAX_PROOFS[0].card_id, 44362883);
        assert_eq!(MODULE1_SYNTAX_PROOFS[1].card_id, 25311006);
        assert!(!MODULE1_SYNTAX_PROOFS[0].label.contains("Part 1"));
        assert!(!MODULE1_SYNTAX_PROOFS[1].label.contains("Part 2"));

        // D2: Lesson 2.1 StepList teaches general rules while ChainLifoStepper carries ROTA -> Ash -> Strike.
        let l21 = lesson_meta_by_slug(BootcampChapterKey::Chains, "chains-lifo")
            .expect("Lesson 2.1 must exist");
        if let WalkthroughBlock::StepList(items) = l21.walkthrough[0] {
            let mut step_txt = String::new();
            for item in items {
                visit_rich_spans_text(item.body, &mut |s| step_txt.push_str(s));
            }
            assert!(!step_txt.contains("Reinforcement of the Army"));
            assert!(!step_txt.contains("Ash Blossom"));
            assert!(!step_txt.contains("Solemn Strike"));
        } else {
            panic!("Lesson 2.1 walkthrough[0] must be StepList");
        }

        // D4 & D5: Zero click-crutch or academic causation filler in 1.10 and 2.6.
        let l110 = lesson_meta_by_slug(BootcampChapterKey::Anatomy, "reading-lab")
            .expect("Lesson 1.10 must exist");
        let mut l110_txt = String::new();
        visit_walkthrough_text(l110.walkthrough, &mut |s| l110_txt.push_str(s));
        assert!(!l110_txt.contains("Hover each clause"));

        let l26 = lesson_meta_by_slug(BootcampChapterKey::Chains, "conjunctions-causation")
            .expect("Lesson 2.6 must exist");
        let mut l26_txt = String::new();
        visit_walkthrough_text(l26.walkthrough, &mut |s| l26_txt.push_str(s));
        assert!(!l26_txt.contains("for causation"));
        assert!(!l26_txt.contains("Select any phrase in the chart"));
        assert!(l26_txt.contains("for whether Part B depends on Part A."));

        // D6: SpellSpeedLegalityDiagram RichBanner omits redundant GY/face-up S/T repetition.
        assert!(!diag_src.contains("Spell Graveyard & face-up Spell effects"));

        // D7: Plain-English GY Banishers & Banish Before It Triggers (no Sniper metaphor).
        assert_eq!(HANDTRAP_ROLE_CARDS[3].badge, "META CALL · GY BANISHERS");
        assert_eq!(HANDTRAP_ROLE_CARDS[3].title, "Graveyard Banishers");
        assert_eq!(
            MODULE5_STATE_RESET_PROOFS[2].label,
            "Banish Before It Triggers"
        );

        // D8: Glossary brick uses "playable" instead of hype "live".
        let brick = GLOSSARY_TERMS
            .iter()
            .find(|t| t.id == "brick")
            .expect("brick glossary term must exist");
        assert_eq!(brick.visual_cue, "NO PLAYABLE STARTER IN HAND");
        assert!(brick.summary.contains("no playable starters"));

        // D9: Zero raw escaped quotes in 1.6, 1.8, and 1.9 diagram chrome/leads.
        assert!(diag_src.contains("\"TARGETING · TARGET BEFORE ;\""));
        assert!(diag_src.contains("\"NON-TARGETING · NO TARGET BEFORE ;\""));
        assert!(diag_src.contains("\"OPTIONAL (YOU CAN)\""));
        assert!(diag_src.contains("\"MANDATORY (NO YOU CAN)\""));
        assert!(!diag_src.contains("TARGETING · \\\"TARGET\\\" BEFORE ;"));
        assert!(!diag_src.contains("\\\"YOU CAN\\\" = OPTIONAL"));
        assert!(!diag_src.contains("NO \\\"YOU CAN\\\" = MANDATORY"));
    }

    #[test]
    fn audit_v33_ticket_127_lesson_1_9_tabletop_invariants() {
        let diag_src = include_str!("components/bootcamp_diagrams.rs");
        let css_src = include_str!("../../../web/styles.css");

        // Part 1: Prominent `.bootcamp-qt-punct` micro-badges and explicit `;` / `.` contrast in Lesson 1.9.
        assert!(css_src.contains(".bootcamp-qt-punct {"));
        assert!(css_src.contains("min-width: 1.25em;"));
        let l19 = lesson_meta_by_slug(
            BootcampChapterKey::Anatomy,
            "quoted-names-archetypes-bullets",
        )
        .expect("Lesson 1.9 must exist");
        let has_punct_token = |spans: &[RichSpan], expected_text: &str, expected_punct: &str| {
            spans.iter().any(|sp| {
                if let RichSpan::Quote(tokens) = sp {
                    tokens.iter().any(|tok| tok.text == expected_text)
                        && tokens.iter().any(|tok| {
                            tok.kind == QuoteTokenKind::Punctuation && tok.text == expected_punct
                        })
                } else {
                    false
                }
            })
        };
        if let WalkthroughBlock::BulletList(items) = l19.walkthrough[1] {
            assert!(has_punct_token(
                items[0].body,
                "Activate 1 of these effects",
                ";"
            ));
            assert!(has_punct_token(
                items[0].body,
                "activate 1 of these effects",
                "."
            ));
            assert!(has_punct_token(
                items[0].body,
                "apply 1 of these effects",
                "."
            ));
        } else {
            panic!("Lesson 1.9 Band 2 walkthrough must be a BulletList");
        }
        assert!(has_punct_token(l19.golden_takeaway, "Activate 1", ";"));
        assert!(has_punct_token(l19.golden_takeaway, "apply 1", "."));

        // Part 2: Single-signal Live Card-Text Tabletop preserving all Bootcamp diagram invariants.
        assert_eq!(diag_src.matches("pub fn ").count(), 30);
        assert_eq!(diag_src.matches("use_signal(").count(), 13);
        assert!(!diag_src.to_ascii_lowercase().contains("psct"));
        assert!(!diag_src.contains("role: \"tablist\""));
        assert!(diag_src.contains("struct BulletLabState"));
        assert!(diag_src.contains("Triple Tactics Talent"));
        assert!(diag_src.contains("Mahaama the Fairy Dragon"));
        assert!(diag_src.contains("Elemental HERO Stratos"));
        assert!(diag_src.contains("Ash Blossom & Joyous Spring"));
        assert!(diag_src.contains("Kashtira Fenrir"));
        assert!(diag_src.contains("APPLIED AT RESOLUTION"));
        assert!(diag_src.contains("OPPONENT SEES: ???"));
        assert!(!diag_src.contains("① ② ③"));
    }

    #[test]
    fn lesson_2_1_spell_trap_chain_stay_paragraph_invariants() {
        let l21 = lesson_meta_by_slug(BootcampChapterKey::Chains, "chains-lifo")
            .expect("Lesson 2.1 must exist");
        let spans = match l21.walkthrough.get(2) {
            Some(WalkthroughBlock::Paragraph(spans)) => *spans,
            other => panic!("Lesson 2.1 walkthrough[2] must be Paragraph, got {other:?}"),
        };

        // Lead strong span frames the rule as not leaving immediately upon activation.
        assert_eq!(
            spans.first(),
            Some(&RichSpan::Strong(
                "Activated Spells & Traps Don't Leave Immediately: "
            ))
        );

        // Structured rich spans preserve Raigeki & ROTA examples, exclude Forbidden Droplet,
        // avoid extra Chain Link rule tags, and keep the Lesson 2.5 cross-link.
        let card_ids: Vec<u32> = spans
            .iter()
            .filter_map(|sp| match sp {
                RichSpan::Card { card_id, .. } => Some(*card_id),
                _ => None,
            })
            .collect();
        assert_eq!(card_ids, vec![12580477, 32807846]);
        assert!(!card_ids.contains(&24299458));

        let rule_tags: Vec<&str> = spans
            .iter()
            .filter_map(|sp| match sp {
                RichSpan::RuleTag(label) => Some(*label),
                _ => None,
            })
            .collect();
        assert!(
            rule_tags.is_empty(),
            "Lesson 2.1 walkthrough[2] should not include RuleTag spans, got {rule_tags:?}"
        );

        assert!(spans.iter().any(|sp| matches!(
            sp,
            RichSpan::LessonLink {
                label: "Resolving Without Effect (2.5)",
                chapter: BootcampChapterKey::Chains,
                lesson: "fizzling-resolving-without-effect",
            }
        )));

        // Rendered character length stays <= 400 chars so it stays well above the fold
        // with zero bottom-edge clipping in the 1600x900 duelist-bootcamp-lesson screenshot.
        let mut plain = String::new();
        visit_rich_spans_text(spans, &mut |s| plain.push_str(s));
        let char_count = plain.chars().count();
        assert!(
            char_count <= 400,
            "Lesson 2.1 walkthrough[2] must stay <= 400 chars to stay well above the fold, got {char_count}: {plain}"
        );
        assert!(
            !plain.contains("Forbidden Droplet"),
            "Lesson 2.1 walkthrough[2] must not mention Forbidden Droplet: {plain}"
        );
        assert!(
            plain.contains("unless another card removes them"),
            "Lesson 2.1 walkthrough[2] must state the default exception: {plain}"
        );
        assert!(
            plain.contains("Spell & Trap Zone"),
            "Lesson 2.1 walkthrough[2] must specify the Spell & Trap Zone: {plain}"
        );
    }
}
