//! Pass 2.5 Custom Yu-Gi-Oh! PSCT Dependency & Constituency Chunker.
//!
//! Segments Pass 2's `&[SpannedToken]` sub-clause token streams into zero-copy
//! constituent spans (`TokenRange { start: u16, end: u16 }`) and syntactic/semantic
//! dependency attachments (`ChunkedSubClause`, `SubjectChunk`, `PredicateFrame`,
//! `VerbChunk`, `ObjectChunk`, `ObliqueChunk`, `ModifierChunk`, `ConditionChunk`).

use std::borrow::Cow;

use crate::lexer::{
    ActionVerbToken, ClauseTokenView, HeadCategory, SpannedToken, SubTypeToken, Token,
};
use crate::types::{
    duel_zone_mask_bit, ClauseActor, ClauseLocationSemantics, Span, TargetController,
};
use crate::visualizer::DuelZone;

/// Alias for Pass 2's rich token representation.
pub type RichToken<'a> = SpannedToken<'a>;

/// Compact 32-bit zero-copy half-open token index range `[start..end)` over a `&[SpannedToken<'_>]` slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TokenRange {
    pub start: u16,
    pub end: u16,
}

impl TokenRange {
    #[inline]
    pub const fn new(start: usize, end: usize) -> Self {
        let s = start as u16;
        let e = if end < start { s } else { end as u16 };
        Self { start: s, end: e }
    }

    #[inline]
    pub const fn len(self) -> usize {
        self.end.saturating_sub(self.start) as usize
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.start >= self.end
    }

    #[inline]
    pub const fn contains(self, idx: usize) -> bool {
        let i = idx as u16;
        i >= self.start && i < self.end
    }

    #[inline]
    pub fn slice<'a, 'b>(self, tokens: &'b [SpannedToken<'a>]) -> &'b [SpannedToken<'a>] {
        let start = (self.start as usize).min(tokens.len());
        let end = (self.end as usize).min(tokens.len()).max(start);
        &tokens[start..end]
    }

    #[inline]
    pub fn text_span(self, tokens: &[SpannedToken<'_>]) -> Option<Span> {
        let slice = self.slice(tokens);
        let first = slice.first()?;
        let last = slice.last()?;
        Some(Span::new(first.span.start, last.span.end))
    }
}

/// Distinguishes conditional clauses (`if`, `when`, `while`, `each time`, `as long as`)
/// from temporal/framing adverbials (`during`, `at`, `once`, `after`, `for each/every`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConditionChunkKind {
    #[default]
    Conditional,
    Framing,
}

/// A leading or inline conditional/temporal/framing clause.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConditionChunk {
    pub span: TokenRange,
    pub kind: ConditionChunkKind,
    pub mentions_opponent: bool,
}

/// Classification of anaphoric references on a noun phrase or modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnaphoraKind {
    #[default]
    None,
    /// Direct object pronoun (`"it"`, `"them"`, `"both"`, `"1 of them"`, `"all of them"`, `"the rest"`).
    PronounItThem,
    /// Demonstrative NP (`"that target"`, `"that face-up monster"`, `"those Attack Position monsters"`, `"that card"`).
    DemonstrativeThatThose,
    /// Possessive anaphora (`"its"`, `"their"`, `"that monster's"`, `"that target's"`, `"that card's"`).
    PossessiveItsTheir,
    /// Cross-clause effect back-reference (`"by this effect"`).
    ByThisEffect,
}

impl AnaphoraKind {
    #[inline]
    pub const fn is_anaphoric(self) -> bool {
        !matches!(self, Self::None)
    }

    #[inline]
    pub const fn is_object_anaphora(self) -> bool {
        matches!(
            self,
            Self::PronounItThem | Self::DemonstrativeThatThose | Self::ByThisEffect
        )
    }
}

/// Syntactic category of a post-nominal modifier attached to a subject or object NP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModifierKind {
    #[default]
    Prepositional,
    ParticipialPassive,
    RelativeClause,
    ExclusionExcept,
    IncludingClause,
}

/// Post-nominal prepositional, participial, relative, or exclusion modifier attached to an NP.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModifierChunk {
    pub span: TokenRange,
    pub kind: ModifierKind,
    pub controller: Option<TargetController>,
    pub anaphora: AnaphoraKind,
}

/// Grammatical subject constituent of a sub-clause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubjectChunk {
    pub actor: ClauseActor,
    pub head_span: Option<TokenRange>,
    pub modifiers: Vec<ModifierChunk>,
    pub is_explicit_player: bool,
    pub is_passive_or_nominal_subject: bool,
    pub anaphora: AnaphoraKind,
    pub relative_controller: Option<TargetController>,
}

impl Default for SubjectChunk {
    fn default() -> Self {
        Self {
            actor: ClauseActor::You,
            head_span: None,
            modifiers: Vec::new(),
            is_explicit_player: false,
            is_passive_or_nominal_subject: false,
            anaphora: AnaphoraKind::None,
            relative_controller: None,
        }
    }
}

impl SubjectChunk {
    /// Returns `true` when this passive/nominal subject is an anaphoric non-self
    /// continuation referring to previously summoned Tokens or affected monsters
    /// (`"This Token"`, `"These Tokens"`, `"These monsters"`, `"They"`), rather than
    /// self (`"This card"`, `"This face-up card"`) or the equipped monster.
    pub fn is_anaphoric_continuation_subject(&self, tokens: &[SpannedToken<'_>]) -> bool {
        if !self.is_passive_or_nominal_subject || self.is_explicit_player {
            return false;
        }
        let Some(span) = self.head_span else {
            return false;
        };
        let mut iter = span.slice(tokens).iter().filter(|t| !t.in_paren);
        let Some(first) = iter.next() else {
            return false;
        };
        if first.is_word("they") {
            return iter.next().is_none();
        }
        if first.is_word("this") {
            return iter.any(|t| t.is_any_word(&["token", "tokens"]));
        }
        if first.is_word("these") {
            return iter.any(|t| {
                t.is_any_word(&["token", "tokens"])
                    || matches!(
                        t.tok,
                        Token::HeadCategory(HeadCategory::Monster | HeadCategory::Card)
                    )
            });
        }
        false
    }
}

/// Polarity of a predicate verb chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClausePolarity {
    #[default]
    Affirmative,
    ProhibitionCannot,
}

/// Alias for `ClausePolarity` to avoid ambiguity with `crate::types::ClausePolarity`.
pub type VerbPolarity = ClausePolarity;

/// Verb constituent of a `PredicateFrame`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VerbChunk {
    pub span: TokenRange,
    pub polarity: ClausePolarity,
    pub has_causative_make_opponent: bool,
    pub is_infinitive_purpose: bool,
}

/// Direct object NP constituent of a `PredicateFrame`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ObjectChunk {
    pub span: TokenRange,
    pub anaphora: AnaphoraKind,
    pub relative_controller: Option<TargetController>,
    pub modifiers: Vec<ModifierChunk>,
}

/// Semantic/syntactic role of an oblique prepositional or adverbial phrase attached to a predicate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObliqueRole {
    /// Source zone phrase (`from ...`, source-locative `in/on ...`, partitive `of ...`, `(from ...)`).
    Source {
        zones: Vec<DuelZone>,
        controller: Option<TargetController>,
        is_disjunctive: bool,
    },
    /// Destination zone phrase (`to/into/onto ...`, `on top/bottom of ...`, placement `in/on ...`).
    Destination {
        zone: Option<DuelZone>,
        controller: Option<TargetController>,
        inherits_source_owner: bool,
    },
    /// Player recipient phrase (`to your opponent`, `to each player`, `to both players`, `to either player`).
    Recipient { controller: TargetController },
    /// State, battle/face position, or card-role treatment (`as a Continuous Spell`, `as material`, `in Defense Position`, `face-up`).
    RoleOrState,
    /// Scalar quantity or comparative reference (`equal to ...`, `for each ...`, `up to the number of ...`, `with lower ATK than ...`).
    ScalarOrComparison,
    /// Temporal duration or delayed timing (`until ...`, `during ...`, `for the rest of this turn`, `at the end of ...`, `unless ...`).
    DurationOrTiming,
}

impl ObliqueRole {
    #[inline]
    pub const fn is_source(&self) -> bool {
        matches!(self, Self::Source { .. })
    }

    #[inline]
    pub const fn is_destination(&self) -> bool {
        matches!(self, Self::Destination { .. })
    }

    #[inline]
    pub const fn is_recipient(&self) -> bool {
        matches!(self, Self::Recipient { .. })
    }

    #[inline]
    pub const fn is_role_or_state(&self) -> bool {
        matches!(self, Self::RoleOrState)
    }

    #[inline]
    pub const fn is_scalar_or_comparison(&self) -> bool {
        matches!(self, Self::ScalarOrComparison)
    }

    #[inline]
    pub const fn is_duration_or_timing(&self) -> bool {
        matches!(self, Self::DurationOrTiming)
    }
}

/// A prepositional or adverbial constituent attached to a `PredicateFrame`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObliqueChunk {
    pub span: TokenRange,
    pub role: ObliqueRole,
}

/// A bounded verb-argument frame within a `ChunkedSubClause`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PredicateFrame {
    pub frame_span: TokenRange,
    pub inline_subject: Option<SubjectChunk>,
    pub verb: VerbChunk,
    pub object: Option<ObjectChunk>,
    pub obliques: Vec<ObliqueChunk>,
    pub inline_condition: Option<ConditionChunk>,
    pub actor_override: Option<ClauseActor>,
    pub is_disjunctive: bool,
}

/// Structured Pass 2.5 constituency and dependency parse of a PSCT sub-clause.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChunkedSubClause {
    pub leading_conditions: Vec<ConditionChunk>,
    pub subject: SubjectChunk,
    pub predicates: Vec<PredicateFrame>,
    /// Index of the first token after leading `Conditional` chunks (`if/when/while/each time/as long as`).
    pub post_conditional_start: u16,
    /// Index of the first token after all `leading_conditions` (including `Framing` chunks like `during/for each`).
    pub main_start: u16,
}

#[derive(Debug, Clone, Copy, Default)]
struct PhraseControllerSignals {
    player: bool,
    opp: bool,
    either: bool,
    self_card: bool,
    generic_field: bool,
    inherits_owner: bool,
}

impl PhraseControllerSignals {
    #[inline]
    const fn resolve(self, allow_generic_field: bool) -> TargetController {
        if self.either || (self.player && self.opp) {
            TargetController::Either
        } else if self.opp {
            TargetController::OpponentControl
        } else if self.player {
            TargetController::SelfControl
        } else if self.self_card {
            TargetController::SelfCard
        } else if allow_generic_field && self.generic_field {
            TargetController::AllOnField
        } else {
            TargetController::Any
        }
    }

    #[inline]
    fn merge(&mut self, other: Self) {
        self.player |= other.player;
        self.opp |= other.opp;
        self.either |= other.either;
        self.self_card |= other.self_card;
        self.generic_field |= other.generic_field;
        self.inherits_owner |= other.inherits_owner;
    }

    #[inline]
    fn apply_controller(&mut self, ctrl: TargetController) {
        match ctrl {
            TargetController::SelfControl => self.player = true,
            TargetController::OpponentControl => self.opp = true,
            TargetController::Either => self.either = true,
            TargetController::SelfCard => self.self_card = true,
            TargetController::AllOnField => self.generic_field = true,
            TargetController::Any => {}
        }
    }
}

// =============================================================================
// Public Entry Points
// =============================================================================

/// Segments and parses a sub-clause `&[SpannedToken]` slice into a `ChunkedSubClause`.
pub fn chunk_sub_clause(tokens: &[SpannedToken<'_>]) -> ChunkedSubClause {
    chunk_sub_clause_in_context(tokens, tokens)
}

/// Segments and parses a sub-clause `&[SpannedToken]` slice within a broader `full_tokens` context.
pub fn chunk_sub_clause_in_context(
    tokens: &[SpannedToken<'_>],
    full_tokens: &[SpannedToken<'_>],
) -> ChunkedSubClause {
    if tokens.is_empty() {
        return ChunkedSubClause::default();
    }

    let clause_mentions_opponent = clause_mentions_opponent_card_or_zone(full_tokens);

    // 1. Parse leading conditional and temporal/framing clauses
    let (leading_conditions, post_conditional_start, main_start) = parse_leading_conditions(tokens);

    // 2. Parse grammatical subject NP + post-nominal modifiers at `main_start`
    let (mut subject, pred_start, causative_make_opp) =
        parse_subject_chunk(tokens, main_start as usize, clause_mentions_opponent);
    let mut subject_has_negative_neither = subject
        .head_span
        .and_then(|r| tokens.get(r.start as usize))
        .is_some_and(|t| !t.in_paren && t.is_word("neither"));

    // 3. Context fallback when `tokens` is a sub-slice starting at an `ActionVerb` inside `full_tokens`
    if subject.actor == ClauseActor::You && !subject.is_explicit_player && !causative_make_opp {
        if let Some(first_tok) = tokens.first() {
            if let Some(full_pos) = full_tokens
                .iter()
                .position(|ft| ft.span.start == first_tok.span.start)
            {
                if full_pos >= 2 {
                    let min_start = full_pos.saturating_sub(6);
                    let mut pre_start = full_pos;
                    while pre_start > min_start {
                        let prev = &full_tokens[pre_start - 1];
                        if !prev.in_paren
                            && (matches!(
                                prev.tok,
                                Token::And
                                    | Token::Or
                                    | Token::AndOr
                                    | Token::Comma
                                    | Token::Semicolon
                                    | Token::Colon
                            ) || prev.is_any_word(&["and", "or", "then", "also", "otherwise"]))
                        {
                            break;
                        }
                        pre_start -= 1;
                    }
                    for idx in pre_start..full_pos {
                        if let Some((actor, _, _, _)) =
                            match_player_subject_np_at(full_tokens, idx, 0)
                        {
                            if actor != ClauseActor::You {
                                subject.actor = actor;
                                subject.is_explicit_player = true;
                                if !full_tokens[idx].in_paren && full_tokens[idx].is_word("neither")
                                {
                                    subject_has_negative_neither = true;
                                }
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    // 4. Segment and parse predicate frames over `pred_start..tokens.len()`
    let predicates = parse_predicate_frames(
        tokens,
        pred_start,
        subject.actor,
        causative_make_opp,
        subject_has_negative_neither,
        clause_mentions_opponent,
    );

    ChunkedSubClause {
        leading_conditions,
        subject,
        predicates,
        post_conditional_start,
        main_start,
    }
}

/// Bounds the argument slice `[pos..next_pos]` of a verb in a multi-verb clause so that
/// inline conditions (`if`, `when`, `while`, `unless`, `so`), infinitive purpose clauses
/// (`to <ActionVerb>`), or new clause subjects (`you`, `your opponent`, `each player`,
/// `both players`, or a nominal subject NP) preceding the next verb do not leak into the
/// earlier verb's source/destination controller or zone scan.
pub fn bound_verb_arg_end(tokens: &[SpannedToken<'_>], pos: usize, next_pos: usize) -> usize {
    let raw_end = next_pos.min(tokens.len());
    if pos + 1 >= raw_end {
        return raw_end;
    }
    find_first_frame_boundary(tokens, pos, raw_end)
}

#[inline]
fn is_gy_redirect_det_or_poss(tok: &SpannedToken<'_>) -> bool {
    !tok.in_paren
        && tok.is_any_word(&[
            "the",
            "your",
            "opponent's",
            "their",
            "a",
            "an",
            "either",
            "both",
            "player's",
            "players'",
            "its",
            "owner's",
            "any",
        ])
}

#[inline]
fn is_banished_instead_at(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    let Some(copula) = tokens.get(idx) else {
        return false;
    };
    let Some(banished) = tokens.get(idx + 1) else {
        return false;
    };
    let Some(instead) = tokens.get(idx + 2) else {
        return false;
    };
    !copula.in_paren
        && copula.is_any_word(&["is", "are"])
        && !banished.in_paren
        && (banished.tok == Token::Zone(DuelZone::Banished) || banished.is_word("banished"))
        && !instead.in_paren
        && instead.is_word("instead")
}

fn match_banished_instead_after_optional_temporal(
    tokens: &[SpannedToken<'_>],
    start: usize,
) -> bool {
    let mut k = start;
    if is_banished_instead_at(tokens, k) {
        return true;
    }
    if tokens.get(k).is_some_and(|t| {
        !t.in_paren && t.is_any_word(&["during", "until", "while", "this", "that", "in", "for"])
    }) {
        let limit = (k + 12).min(tokens.len());
        k += 1;
        while k < limit {
            let t = &tokens[k];
            if t.in_paren {
                k += 1;
                continue;
            }
            if matches!(
                t.tok,
                Token::Comma | Token::Semicolon | Token::Period | Token::Colon
            ) || t.is_any_word(&["and", "then", "but"])
            {
                return false;
            }
            if is_banished_instead_at(tokens, k) {
                return true;
            }
            k += 1;
        }
    }
    false
}

/// Structurally detects GY-to-Banished replacement redirect syntax:
/// - `"to [the|your|your opponent's|...] GY/Graveyard [during ...] is/are banished instead"`
/// - `"from [the|your|...] GY/Graveyard to [the|your|...] hand [during ...] is/are banished instead"`
pub(crate) fn is_gy_to_banish_redirect_clause(tokens: &[SpannedToken<'_>]) -> bool {
    for i in 0..tokens.len() {
        let t = &tokens[i];
        if t.in_paren {
            continue;
        }
        if t.is_word("to") {
            let mut j = i + 1;
            let det_limit = (j + 4).min(tokens.len());
            while j < det_limit && is_gy_redirect_det_or_poss(&tokens[j]) {
                j += 1;
            }
            if tokens
                .get(j)
                .is_some_and(|z| !z.in_paren && z.tok == Token::Zone(DuelZone::GY))
                && match_banished_instead_after_optional_temporal(tokens, j + 1)
            {
                return true;
            }
        } else if t.is_word("from") {
            let mut j = i + 1;
            let det_limit = (j + 4).min(tokens.len());
            while j < det_limit && is_gy_redirect_det_or_poss(&tokens[j]) {
                j += 1;
            }
            if !tokens
                .get(j)
                .is_some_and(|z| !z.in_paren && z.tok == Token::Zone(DuelZone::GY))
            {
                continue;
            }
            j += 1;
            if !tokens
                .get(j)
                .is_some_and(|w| !w.in_paren && w.is_word("to"))
            {
                continue;
            }
            j += 1;
            let hand_det_limit = (j + 4).min(tokens.len());
            while j < hand_det_limit && is_gy_redirect_det_or_poss(&tokens[j]) {
                j += 1;
            }
            if tokens
                .get(j)
                .is_some_and(|z| !z.in_paren && z.tok == Token::Zone(DuelZone::Hand))
                && match_banished_instead_after_optional_temporal(tokens, j + 1)
            {
                return true;
            }
        } else if is_banished_instead_at(tokens, i) {
            // Passive-inverted GY-to-banish redirect:
            // `"is/are banished instead of [going | being sent] to [det*] GY"`
            // (`Bazoo the Soul-Devourer`, `Winged Kuriboh LV9`).
            let after_instead = i + 3;
            if tokens
                .get(after_instead)
                .is_some_and(|w| !w.in_paren && w.is_word("of"))
            {
                let mut j = after_instead + 1;
                let scan_limit = (j + 8).min(tokens.len());
                let mut saw_to = false;
                while j < scan_limit {
                    let wt = &tokens[j];
                    if wt.in_paren {
                        j += 1;
                        continue;
                    }
                    if matches!(
                        wt.tok,
                        Token::Comma | Token::Period | Token::Semicolon | Token::Colon
                    ) {
                        break;
                    }
                    if wt.is_word("to") {
                        saw_to = true;
                    } else if saw_to && wt.tok == Token::Zone(DuelZone::GY) {
                        return true;
                    }
                    j += 1;
                }
            }
        }
    }
    false
}

/// Structurally detects a Spell/Trap subject NP modified by a passive `"activated"` participle
/// or relative clause before `"(is|are) banished instead"` (e.g. `"Spell Cards that have been
/// activated are banished instead of being sent to the GY"`).
pub(crate) fn has_activated_spell_trap_redirect_subject(
    tokens: &[SpannedToken<'_>],
    chunk: &ChunkedSubClause,
) -> bool {
    if chunk.leading_conditions.iter().any(|c| {
        c.kind == ConditionChunkKind::Conditional
            && c.span
                .slice(tokens)
                .first()
                .is_some_and(|t| !t.in_paren && t.is_any_word(&["when", "if"]))
    }) {
        return false;
    }
    let Some(head_span) = chunk.subject.head_span else {
        return false;
    };
    let head_slice = head_span.slice(tokens);
    let has_st_head = head_slice.iter().any(|t| {
        !t.in_paren
            && matches!(
                t.tok,
                Token::HeadCategory(
                    HeadCategory::Spell | HeadCategory::Trap | HeadCategory::SpellOrTrap
                )
            )
    });
    let has_monster_head = head_slice
        .iter()
        .any(|t| !t.in_paren && matches!(t.tok, Token::HeadCategory(HeadCategory::Monster)));
    if !has_st_head || has_monster_head {
        return false;
    }
    let head_end = (head_span.end as usize).min(tokens.len());
    let Some(banish_idx) =
        (head_end..tokens.len()).find(|&idx| is_banished_instead_at(tokens, idx))
    else {
        return false;
    };
    let head_has_activated = head_slice
        .iter()
        .any(|t| !t.in_paren && t.is_word("activated"));
    let mod_has_activated = chunk.subject.modifiers.iter().any(|m| {
        matches!(
            m.kind,
            ModifierKind::RelativeClause | ModifierKind::ParticipialPassive
        ) && (m.span.end as usize) <= banish_idx
            && m.span
                .slice(tokens)
                .iter()
                .any(|t| !t.in_paren && t.is_word("activated"))
    });
    if head_has_activated || mod_has_activated {
        return true;
    }
    let pre_pred = &tokens[head_end..banish_idx];
    let has_clause_break = pre_pred.iter().any(|t| {
        !t.in_paren
            && matches!(
                t.tok,
                Token::Comma | Token::Semicolon | Token::Period | Token::Colon
            )
    });
    !has_clause_break
        && pre_pred
            .iter()
            .any(|t| !t.in_paren && t.is_word("activated"))
}

fn np_has_material_grant_modifier(
    tokens: &[SpannedToken<'_>],
    head_slice: &[SpannedToken<'_>],
    mod_slice: &[SpannedToken<'_>],
) -> bool {
    if head_slice.is_empty() || mod_slice.is_empty() {
        return false;
    }
    // Reject bare self-card / pronoun heads (`"This card..."`, `"They..."`, `"It..."`).
    if crate::lexer::match_self_ref_at(head_slice, 0).is_some()
        || head_slice[0].is_any_word(&["it", "they", "them"])
    {
        return false;
    }
    let head_is_monster_np = head_slice.iter().any(|t| {
        !t.in_paren
            && matches!(
                t.tok,
                Token::HeadCategory(HeadCategory::Monster)
                    | Token::SubType(
                        SubTypeToken::Fusion
                            | SubTypeToken::Synchro
                            | SubTypeToken::Xyz
                            | SubTypeToken::Link
                            | SubTypeToken::Ritual
                            | SubTypeToken::Pendulum
                            | SubTypeToken::Effect
                            | SubTypeToken::Normal
                    )
                    | Token::Quoted
            )
    });
    if !head_is_monster_np {
        return false;
    }
    if mod_slice
        .iter()
        .any(|t| !t.in_paren && t.is_any_word(&["cannot", "can't"]))
    {
        return false;
    }
    let has_self_ref = (0..mod_slice.len()).any(|idx| {
        !mod_slice[idx].in_paren && crate::lexer::match_self_ref_at(mod_slice, idx).is_some()
    });
    if !has_self_ref {
        return false;
    }
    let has_material_word = mod_slice
        .iter()
        .any(|t| !t.in_paren && t.is_any_word(&["material", "materials"]));
    let has_summon_participle = mod_slice.iter().any(|t| {
        !t.in_paren
            && (t.is_word("summoned")
                || matches!(
                    t.tok,
                    Token::ActionVerb(
                        ActionVerbToken::SpecialSummon
                            | ActionVerbToken::NormalSummon
                            | ActionVerbToken::ExtraSummon
                    )
                ))
    });
    let has_using_or_used = mod_slice
        .iter()
        .any(|t| !t.in_paren && t.is_any_word(&["using", "used", "including"]));
    let has_by_tributing = mod_slice.windows(2).any(|w| {
        !w[0].in_paren
            && !w[1].in_paren
            && w[0].is_word("by")
            && (w[1].is_word("tributing")
                || w[1].tok == Token::ActionVerb(ActionVerbToken::Tribute))
    });
    let _ = tokens;

    (has_using_or_used && (has_material_word || has_summon_participle)) || has_by_tributing
}

/// Structurally detects affirmative material/tribute-granted effects whose subject or direct-object
/// NP is a summoned monster modified by a participial/relative clause referencing `"this card"` as
/// material or tribute (e.g., `"A Synchro Monster that used this card as material gains..."`,
/// `"Your opponent cannot target a Synchro Monster that used this card as material..."`,
/// `"The monster Ritual Summoned using this card is unaffected..."`,
/// `"If you Tribute this card for the Tribute Summon of a ... monster, that monster ..."`),
/// while excluding negated `"cannot/can't be tributed"` restrictions and `"when/if ... tribute(d)"`
/// trigger prefixes.
pub(crate) fn is_affirmative_material_granted_effect(
    tokens: &[SpannedToken<'_>],
    chunk: &ChunkedSubClause,
) -> bool {
    let view = ClauseTokenView::from_tokens(tokens);
    if view.has_any_seq(&[&["cannot", "be", "tributed"], &["can't", "be", "tributed"]]) {
        return false;
    }
    // Affirmative conditional Tribute Summon grant (`Hardened Armed Dragon`:
    // `"If you Tribute this card for the Tribute Summon of a Level 7 or higher monster,
    // that monster cannot be destroyed by card effects."`): leading condition is active
    // `"if you tribute this card for the tribute summon of ..."` AND main subject is
    // demonstrative `"that monster"` (never a Token-summoning or passive trigger).
    let is_conditional_tribute_grant = chunk.subject.anaphora
        == AnaphoraKind::DemonstrativeThatThose
        && chunk.subject.head_span.is_some_and(|hs| {
            hs.slice(tokens)
                .iter()
                .any(|t| !t.in_paren && matches!(t.tok, Token::HeadCategory(HeadCategory::Monster)))
        })
        && chunk.leading_conditions.iter().any(|c| {
            let cond_view = ClauseTokenView::from_tokens(c.span.slice(tokens));
            cond_view.has_seq(&[
                "if", "you", "tribute", "this", "card", "for", "the", "tribute", "summon",
            ])
        });
    if is_conditional_tribute_grant {
        return true;
    }
    let has_tribute_trigger_prefix = chunk.leading_conditions.iter().any(|c| {
        let slice = c.span.slice(tokens);
        let starts_when_if = slice
            .first()
            .is_some_and(|t| !t.in_paren && t.is_any_word(&["when", "if"]));
        starts_when_if
            && slice.iter().any(|t| {
                !t.in_paren
                    && (t.tok == Token::ActionVerb(ActionVerbToken::Tribute)
                        || t.is_any_word(&["tribute", "tributed", "tributing"]))
            })
    });
    if has_tribute_trigger_prefix {
        return false;
    }

    // 1. Subject-position material-granted monster NP
    if !chunk.subject.is_explicit_player {
        if let Some(head_span) = chunk.subject.head_span {
            let mod_start = (head_span.end as usize).min(tokens.len());
            let pred_start = chunk
                .predicates
                .first()
                .map(|p| (p.verb.span.start as usize).min(tokens.len()))
                .unwrap_or(tokens.len());
            let mod_end = chunk
                .subject
                .modifiers
                .iter()
                .map(|m| m.span.end as usize)
                .max()
                .unwrap_or(mod_start)
                .max(pred_start)
                .min(tokens.len());
            if mod_end > mod_start
                && np_has_material_grant_modifier(
                    tokens,
                    head_span.slice(tokens),
                    &tokens[mod_start..mod_end],
                )
            {
                return true;
            }
        }
    }

    // 2. Direct-object-position material-granted monster NP (`Deep Sea Prima Donna`:
    // `"Your opponent cannot target a Synchro Monster that used this card as material..."`)
    for frame in &chunk.predicates {
        let Some(obj) = &frame.object else {
            continue;
        };
        let obj_slice = obj.span.slice(tokens);
        let mod_start = obj
            .modifiers
            .first()
            .map(|m| m.span.start as usize)
            .unwrap_or(obj.span.start as usize)
            .min(tokens.len());
        let mod_end = obj
            .modifiers
            .iter()
            .map(|m| m.span.end as usize)
            .max()
            .unwrap_or(obj.span.end as usize)
            .max(obj.span.end as usize)
            .min(tokens.len());
        if mod_end > mod_start
            && np_has_material_grant_modifier(tokens, obj_slice, &tokens[mod_start..mod_end])
        {
            return true;
        }
    }

    false
}

/// Structurally checks whether a sub-clause's shuffle predicate shuffles the previously targeted
/// card anaphorically (`"shuffle it/them/that target/those targets into the Deck"`), rather than
/// shuffling `"this card"` or a different newly-scoped monster (e.g. `"that opponent's monster"`).
pub(crate) fn sub_shuffles_targeted_card_anaphorically(sub_tokens: &[SpannedToken<'_>]) -> bool {
    if sub_tokens.is_empty() {
        return false;
    }
    let chunk = chunk_sub_clause(sub_tokens);
    for frame in &chunk.predicates {
        let is_shuffle_verb = frame.verb.span.slice(sub_tokens).iter().any(|t| {
            !t.in_paren
                && (t.tok == Token::ActionVerb(ActionVerbToken::Return)
                    || t.is_any_word(&["shuffle", "shuffles"]))
        });
        if !is_shuffle_verb {
            continue;
        }
        let Some(obj) = &frame.object else {
            continue;
        };
        let obj_slice = obj.span.slice(sub_tokens);
        if obj_slice.is_empty() {
            continue;
        }
        // Reject self-card shuffles (`"shuffle this card into the Deck"`) or re-scoped opponent cards
        // (`"shuffle that opponent's monster into the Deck"`).
        let is_self = (0..obj_slice.len()).any(|idx| {
            !obj_slice[idx].in_paren && crate::lexer::match_self_ref_at(obj_slice, idx).is_some()
        });
        let mentions_opponent = obj_slice
            .iter()
            .any(|t| !t.in_paren && t.is_any_word(&["opponent", "opponent's"]));
        if is_self || mentions_opponent {
            continue;
        }
        if obj.anaphora == AnaphoraKind::PronounItThem {
            return true;
        }
        if obj.anaphora == AnaphoraKind::DemonstrativeThatThose {
            let obj_view = ClauseTokenView::from_tokens(obj_slice);
            if obj_view.has_any_seq(&[
                &["that", "target"],
                &["those", "targets"],
                &["that", "monster"],
                &["those", "monsters"],
                &["that", "card"],
                &["those", "cards"],
            ]) && chunk.leading_conditions.is_empty()
            {
                return true;
            }
        }
    }
    false
}

/// Structurally checks whether a cost/target clause's target NP monster-type filter
/// (including parenthetical type lists such as `"(Fusion, Synchro, Xyz, or Link)"`)
/// names any Extra Deck `SubTypeToken` (`Fusion | Synchro | Xyz | Link`), excluding
/// negated `"non-..."` or `"except ..."` exclusions.
pub(crate) fn target_np_names_extra_deck_subtype(cost_tokens: &[SpannedToken<'_>]) -> bool {
    if cost_tokens.is_empty() {
        return false;
    }
    let chunk = chunk_sub_clause(cost_tokens);
    for frame in &chunk.predicates {
        let is_target_verb = frame
            .verb
            .span
            .slice(cost_tokens)
            .iter()
            .any(|t| !t.in_paren && t.tok == Token::ActionVerb(ActionVerbToken::Target));
        if !is_target_verb {
            continue;
        }
        let Some(obj) = &frame.object else {
            continue;
        };
        let np_start = obj.span.start as usize;
        // Extend through any immediately attached parenthetical type list right after `obj.span`,
        // stopping before the first `ObliqueRole::Source` / `Destination` / `ModifierKind::ExclusionExcept`.
        let mut np_end = obj.span.end as usize;
        if let Some(next_tok) = cost_tokens.get(np_end) {
            if next_tok.tok == Token::LParen || next_tok.in_paren {
                let mut k = np_end;
                while k < cost_tokens.len()
                    && (cost_tokens[k].tok == Token::LParen
                        || cost_tokens[k].in_paren
                        || cost_tokens[k].tok == Token::RParen)
                {
                    let is_rparen = cost_tokens[k].tok == Token::RParen;
                    k += 1;
                    if is_rparen {
                        break;
                    }
                }
                np_end = k;
            }
        }
        let np_end = np_end.min(cost_tokens.len());
        if np_start >= np_end {
            continue;
        }
        for idx in np_start..np_end {
            let in_except = obj
                .modifiers
                .iter()
                .any(|m| m.kind == ModifierKind::ExclusionExcept && m.span.contains(idx));
            if in_except {
                continue;
            }
            if matches!(
                cost_tokens[idx].tok,
                Token::SubType(
                    SubTypeToken::Fusion
                        | SubTypeToken::Synchro
                        | SubTypeToken::Xyz
                        | SubTypeToken::Link
                )
            ) {
                let is_non_prefix =
                    idx > np_start && cost_tokens[idx - 1].is_any_word(&["non", "non-"]);
                if !is_non_prefix {
                    return true;
                }
            }
        }
    }
    false
}

impl ChunkedSubClause {
    /// Returns the slice of `tokens` after any leading `ConditionChunkKind::Conditional` clauses.
    #[inline]
    pub fn tokens_after_conditionals<'a, 'b>(
        &self,
        tokens: &'b [SpannedToken<'a>],
    ) -> &'b [SpannedToken<'a>] {
        let cond_end = self
            .leading_conditions
            .iter()
            .filter(|c| c.kind == ConditionChunkKind::Conditional)
            .map(|c| c.span.end as usize)
            .max()
            .unwrap_or(self.post_conditional_start as usize);
        let start = cond_end.min(tokens.len());
        &tokens[start..]
    }

    /// Returns the slice of `tokens` after all `leading_conditions` (both `Conditional` and `Framing`).
    #[inline]
    pub fn tokens_after_leading<'a, 'b>(
        &self,
        tokens: &'b [SpannedToken<'a>],
    ) -> &'b [SpannedToken<'a>] {
        let start = (self.main_start as usize).min(tokens.len());
        &tokens[start..]
    }

    /// Returns `(actor, has_causative_make_opponent)` for this sub-clause.
    #[inline]
    pub fn resolve_actor(&self) -> (ClauseActor, bool) {
        let has_causative = self
            .predicates
            .iter()
            .any(|p| p.verb.has_causative_make_opponent);
        (self.subject.actor, has_causative)
    }

    /// Returns `true` if the leading main `PredicateFrame` has `ClausePolarity::ProhibitionCannot`.
    #[inline]
    pub fn has_main_prohibition(&self) -> bool {
        self.predicates
            .first()
            .is_some_and(|p| p.verb.polarity == ClausePolarity::ProhibitionCannot)
    }

    /// Returns `true` if any `PredicateFrame` has an `ObliqueRole::Destination` targeting `target_zone`.
    #[inline]
    pub fn has_destination_zone(&self, target_zone: DuelZone) -> bool {
        self.predicates.iter().any(|f| {
            f.obliques.iter().any(
                |obl| matches!(obl.role, ObliqueRole::Destination { zone: Some(z), .. } if z == target_zone),
            )
        })
    }

    /// Resolves `ClauseLocationSemantics` directly from the structured constituents of this `ChunkedSubClause`,
    /// structurally excluding `leading_conditions`, `inline_condition`, `ObliqueRole::ScalarOrComparison`,
    /// `ObliqueRole::DurationOrTiming`, `ModifierKind::ExclusionExcept`, and `ModifierKind::IncludingClause`.
    pub fn resolve_location_semantics(
        &self,
        tokens: &[SpannedToken<'_>],
        full_tokens: &[SpannedToken<'_>],
        allow_source_default_field: bool,
    ) -> ClauseLocationSemantics {
        let (actor, has_causative_make_opponent) = self.resolve_actor();
        let clause_mentions_opponent = clause_mentions_opponent_card_or_zone(full_tokens)
            || self
                .leading_conditions
                .iter()
                .any(|c| c.kind == ConditionChunkKind::Conditional && c.mentions_opponent)
            || self.predicates.iter().any(|f| {
                f.inline_condition
                    .as_ref()
                    .is_some_and(|c| c.mentions_opponent)
            });

        let mut src_signals = PhraseControllerSignals::default();
        let mut dst_signals = PhraseControllerSignals::default();
        let mut is_anaphoric_object = false;

        let apply_subject_signals =
            |subj: &SubjectChunk,
             subj_actor: ClauseActor,
             src_signals: &mut PhraseControllerSignals,
             is_anaphoric_object: &mut bool| {
                if subj.is_passive_or_nominal_subject && !subj.is_explicit_player {
                    if subj.anaphora.is_object_anaphora() {
                        *is_anaphoric_object = true;
                    }
                    if let Some(ctrl) = subj.relative_controller {
                        src_signals.apply_controller(ctrl);
                    }
                    if let Some(head) = subj.head_span {
                        let sig = scan_phrase_controller_signals(
                            tokens,
                            head.start as usize,
                            head.end as usize,
                            &[],
                            subj_actor,
                            clause_mentions_opponent,
                            false,
                        );
                        src_signals.merge(sig);
                    }
                    let has_primary_ctrl = src_signals.player
                        || src_signals.opp
                        || src_signals.either
                        || src_signals.self_card;
                    for m in &subj.modifiers {
                        if matches!(
                            m.kind,
                            ModifierKind::ExclusionExcept | ModifierKind::IncludingClause
                        ) {
                            continue;
                        }
                        if m.anaphora.is_object_anaphora() {
                            *is_anaphoric_object = true;
                        }
                        let is_subordinate = is_subordinate_relative_clause_modifier(tokens, m)
                            || m.kind == ModifierKind::ParticipialPassive;
                        if is_subordinate && has_primary_ctrl {
                            continue;
                        }
                        if let Some(ctrl) = m.controller {
                            src_signals.apply_controller(ctrl);
                        } else if !is_subordinate {
                            let sig = scan_phrase_controller_signals(
                                tokens,
                                m.span.start as usize,
                                m.span.end as usize,
                                &[],
                                subj_actor,
                                clause_mentions_opponent,
                                false,
                            );
                            src_signals.merge(sig);
                        }
                    }
                }
            };

        // 1. Nominal/passive subject signals (e.g. "Monsters changed to Defense Position by this effect...")
        apply_subject_signals(
            &self.subject,
            actor,
            &mut src_signals,
            &mut is_anaphoric_object,
        );

        // On a passive prohibition whose grammatical subject explicitly scopes cards across both
        // sides (e.g. "monsters on the field cannot be destroyed by their opponent's card effects"),
        // preserve the subject's `AllOnField` scope rather than letting a passive `"by ..."` agent
        // phrase overwrite it with `OpponentControl`.
        let passive_prohibition_all_on_field_subject = self.subject.is_passive_or_nominal_subject
            && !self.subject.is_explicit_player
            && self.has_main_prohibition()
            && src_signals.generic_field
            && !src_signals.player
            && !src_signals.opp
            && !src_signals.either
            && !src_signals.self_card;

        // 2. Scan each PredicateFrame (excluding `inline_condition`, `ScalarOrComparison`, and `DurationOrTiming`)
        for (frame_idx, frame) in self.predicates.iter().enumerate() {
            // Do not let a subordinate infinitive purpose frame (`"to target..."`, `"to shuffle..."`)
            // overwrite source controller signals already established by the main predicate frame.
            let is_subordinate_purpose = frame_idx > 0 && frame.verb.is_infinitive_purpose;
            let allow_frame_src = !passive_prohibition_all_on_field_subject
                && (!is_subordinate_purpose
                    || (!src_signals.player
                        && !src_signals.opp
                        && !src_signals.either
                        && !src_signals.self_card
                        && !src_signals.generic_field));

            let frame_actor = frame.actor_override.unwrap_or(actor);
            if allow_frame_src {
                if let Some(inline_subj) = &frame.inline_subject {
                    apply_subject_signals(
                        inline_subj,
                        frame_actor,
                        &mut src_signals,
                        &mut is_anaphoric_object,
                    );
                }
                if let Some(obj) = &frame.object {
                    if obj.anaphora.is_object_anaphora() {
                        is_anaphoric_object = true;
                    }
                    if let Some(ctrl) = obj.relative_controller {
                        src_signals.apply_controller(ctrl);
                    }
                    let excluded_mod_ranges: Vec<TokenRange> = obj
                        .modifiers
                        .iter()
                        .filter(|m| {
                            matches!(
                                m.kind,
                                ModifierKind::ExclusionExcept
                                    | ModifierKind::IncludingClause
                                    | ModifierKind::ParticipialPassive
                            ) || is_subordinate_relative_clause_modifier(tokens, m)
                        })
                        .map(|m| m.span)
                        .collect();
                    let obj_sig = scan_phrase_controller_signals(
                        tokens,
                        obj.span.start as usize,
                        obj.span.end as usize,
                        &excluded_mod_ranges,
                        frame_actor,
                        clause_mentions_opponent,
                        false,
                    );
                    src_signals.merge(obj_sig);

                    let has_primary_obj_ctrl = obj.modifiers.iter().any(|m| {
                        !matches!(
                            m.kind,
                            ModifierKind::ExclusionExcept
                                | ModifierKind::IncludingClause
                                | ModifierKind::ParticipialPassive
                        ) && !is_subordinate_relative_clause_modifier(tokens, m)
                            && m.controller.is_some()
                    }) || obj_sig.player
                        || obj_sig.opp
                        || obj_sig.either
                        || obj_sig.self_card;

                    for m in &obj.modifiers {
                        if matches!(
                            m.kind,
                            ModifierKind::ExclusionExcept | ModifierKind::IncludingClause
                        ) {
                            continue;
                        }
                        if m.anaphora.is_object_anaphora()
                            && !is_comparative_property_modifier(tokens, m)
                        {
                            is_anaphoric_object = true;
                        }
                        let is_subordinate = is_subordinate_relative_clause_modifier(tokens, m)
                            || m.kind == ModifierKind::ParticipialPassive;
                        if is_subordinate && has_primary_obj_ctrl {
                            continue;
                        }
                        if let Some(ctrl) = m.controller {
                            src_signals.apply_controller(ctrl);
                        }
                    }
                }
            }

            for obl in &frame.obliques {
                match &obl.role {
                    ObliqueRole::Source { controller, .. } => {
                        if allow_frame_src {
                            if let Some(ctrl) = *controller {
                                src_signals.apply_controller(ctrl);
                            }
                            let sig = scan_phrase_controller_signals(
                                tokens,
                                obl.span.start as usize,
                                obl.span.end as usize,
                                &[],
                                frame_actor,
                                clause_mentions_opponent,
                                false,
                            );
                            src_signals.merge(sig);
                        }
                        let mut anaph_start =
                            (obl.span.start as usize + 1).min(obl.span.end as usize);
                        if obl.span.start < obl.span.end
                            && tokens[obl.span.start as usize].is_word("directly")
                        {
                            anaph_start = (obl.span.start as usize + 2).min(obl.span.end as usize);
                        }
                        if detect_anaphora_in_range(tokens, anaph_start, obl.span.end as usize, &[])
                            .is_object_anaphora()
                        {
                            is_anaphoric_object = true;
                        }
                    }
                    ObliqueRole::Destination {
                        controller,
                        inherits_source_owner,
                        ..
                    } => {
                        if let Some(ctrl) = *controller {
                            dst_signals.apply_controller(ctrl);
                        }
                        let sig = scan_phrase_controller_signals(
                            tokens,
                            obl.span.start as usize,
                            obl.span.end as usize,
                            &[],
                            frame_actor,
                            clause_mentions_opponent,
                            true,
                        );
                        dst_signals.merge(sig);
                        if *inherits_source_owner {
                            dst_signals.inherits_owner = true;
                        }
                    }
                    ObliqueRole::Recipient { controller } => {
                        dst_signals.apply_controller(*controller);
                    }
                    ObliqueRole::RoleOrState
                    | ObliqueRole::ScalarOrComparison
                    | ObliqueRole::DurationOrTiming => {}
                }
            }
        }

        let mut explicit_dest_zones_mask = 0u16;
        for frame in &self.predicates {
            for obl in &frame.obliques {
                if let ObliqueRole::Destination { zone: Some(z), .. } = &obl.role {
                    explicit_dest_zones_mask |= duel_zone_mask_bit(*z);
                }
            }
        }
        let explicit_source_zones_mask = self.infer_source_zones_mask(tokens);
        let explicit_prohibition_zones_mask = self.infer_prohibition_zones_mask(tokens);
        let while_presence_zones_mask = self.infer_while_presence_zones_mask(tokens);
        let mut hypothetical_if_would_zones_mask: u16 = 0;
        for c in &self.leading_conditions {
            let s = c.span.start as usize;
            let e = (c.span.end as usize).min(tokens.len());
            if s >= e {
                continue;
            }
            let slice = &tokens[s..e];
            let starts_if = slice
                .iter()
                .find(|t| !t.in_paren)
                .is_some_and(|t| t.is_word("if"));
            let has_would = slice.iter().any(|t| !t.in_paren && t.is_word("would"));
            if starts_if && has_would {
                let mut seen_from = false;
                for t in slice {
                    if t.in_paren {
                        continue;
                    }
                    if t.is_word("from") {
                        seen_from = true;
                    } else if t.is_any_word(&["to", "into", "on", "in", "by"])
                        || matches!(t.tok, Token::Comma)
                    {
                        seen_from = false;
                    } else if seen_from {
                        if let Token::Zone(z) = t.tok {
                            hypothetical_if_would_zones_mask |= duel_zone_mask_bit(z);
                        }
                    }
                }
            }
        }

        let has_rest_of_duel_duration = {
            let full_pv = ClauseTokenView::from_tokens_with_parens(tokens);
            full_pv.has_any_seq(&[
                &["for", "the", "rest", "of", "this", "duel"],
                &["for", "the", "rest", "of", "the", "duel"],
            ])
        };
        let is_rest_of_duel_slice = |sl: &[SpannedToken<'_>]| -> bool {
            let pv = ClauseTokenView::from_tokens_with_parens(sl);
            pv.has_any_seq(&[
                &["for", "the", "rest", "of", "this", "duel"],
                &["for", "the", "rest", "of", "the", "duel"],
            ])
        };
        let has_this_or_that_battle_phase = |start: usize, end: usize| -> bool {
            let mut idx = start;
            while idx + 2 < end {
                if !tokens[idx].in_paren
                    && tokens[idx].is_any_word(&["this", "that"])
                    && tokens[idx + 1].is_word("battle")
                    && tokens[idx + 2].is_word("phase")
                {
                    let prev = idx.checked_sub(1).map(|p| &tokens[p]);
                    let prev2 = idx.checked_sub(2).map(|p| &tokens[p]);
                    let excluded = prev.is_some_and(|t| {
                        t.is_any_word(&[
                            "except",
                            "of",
                            "end",
                            "ends",
                            "skip",
                            "skips",
                            "conduct",
                            "conducting",
                        ])
                    }) || (prev.is_some_and(|t| t.is_word("during"))
                        && prev2.is_some_and(|t| t.is_word("except")));
                    if !excluded {
                        return true;
                    }
                }
                idx += 1;
            }
            false
        };
        let has_duration_oblique = self.predicates.iter().any(|frame| {
            frame.obliques.iter().any(|obl| {
                if obl.role != ObliqueRole::DurationOrTiming {
                    return false;
                }
                let s = obl.span.start as usize;
                let e = (obl.span.end as usize).min(tokens.len());
                if s >= e {
                    return false;
                }
                if (s > 0 && tokens[s - 1].is_word("except")) || tokens[s].is_word("except") {
                    return false;
                }
                let obl_slice = &tokens[s..e];
                if is_rest_of_duel_slice(obl_slice) {
                    return false;
                }
                let ov = ClauseTokenView::from_tokens_with_parens(obl_slice);
                ov.has_word("until")
                    || has_this_or_that_battle_phase(s, e)
                    || ov.has_any_seq(&[
                        &["for", "the", "rest", "of", "this", "turn"],
                        &["for", "the", "rest", "of", "the", "turn"],
                        &["for", "the", "rest", "of", "that", "turn"],
                        &["during", "the", "damage", "step"],
                        &["during", "that", "damage", "calculation"],
                        &["for", "that", "battle"],
                        &["during", "that", "battle"],
                        &["in", "that", "battle"],
                        &["from", "that", "battle"],
                        &["for", "this", "battle"],
                        &["from", "this", "battle"],
                        &["during", "this", "turn"],
                        &["during", "that", "turn"],
                        &["during", "this", "main", "phase"],
                        &["during", "that", "main", "phase"],
                        &["during", "this", "battle", "phase"],
                        &["during", "that", "battle", "phase"],
                    ])
            })
        });
        let has_leading_duration_framing = self.leading_conditions.iter().any(|c| {
            let s = c.span.start as usize;
            let e = (c.span.end as usize).min(tokens.len());
            if s >= e {
                return false;
            }
            if (s > 0 && tokens[s - 1].is_word("except")) || tokens[s].is_word("except") {
                return false;
            }
            let c_slice = &tokens[s..e];
            if is_rest_of_duel_slice(c_slice) {
                return false;
            }
            let cv = ClauseTokenView::from_tokens(c_slice);
            (c.kind == ConditionChunkKind::Framing
                && tokens.get(s).is_some_and(|t| {
                    !t.in_paren
                        && (t.is_word("until")
                            || (t.is_word("for")
                                && tokens.get(s + 1).is_some_and(|n1| n1.is_word("the"))
                                && tokens.get(s + 2).is_some_and(|n2| n2.is_word("rest"))
                                && !cv.has_word("duel")))
                }))
                || has_this_or_that_battle_phase(s, e)
                || cv.has_seq(&["for", "the", "rest", "of", "this", "turn"])
                || cv.has_seq(&["for", "the", "rest", "of", "the", "turn"])
                || cv.has_seq(&["for", "the", "rest", "of", "that", "turn"])
                || cv.has_seq(&["until", "the", "end", "of", "this", "turn"])
                || cv.has_seq(&["until", "the", "end", "of", "your", "next", "turn"])
                || cv.has_seq(&["until", "the", "end", "of", "the", "next", "turn"])
                || cv.has_seq(&["during", "the", "battle", "phase", "this", "turn"])
                || cv.has_seq(&["during", "the", "battle", "phase", "of", "this", "turn"])
                || cv.has_seq(&["during", "the", "damage", "step", "only"])
                || cv.has_seq(&["during", "that", "damage", "calculation"])
                || cv.has_seq(&["for", "that", "battle"])
                || cv.has_seq(&["during", "that", "battle"])
                || cv.has_seq(&["from", "that", "battle"])
                || cv.has_seq(&["from", "this", "battle"])
                || cv.has_seq(&["during", "this", "turn"])
                || cv.has_seq(&["during", "that", "turn"])
                || cv.has_seq(&["during", "this", "main", "phase"])
                || cv.has_seq(&["during", "that", "main", "phase"])
                || cv.has_seq(&["during", "this", "battle", "phase"])
                || cv.has_seq(&["during", "that", "battle", "phase"])
                || cv.has_seq(&[
                    "until",
                    "the",
                    "end",
                    "of",
                    "your",
                    "opponent's",
                    "next",
                    "turn",
                ])
                || cv.has_any_seq(&[
                    &["during", "the", "turn", "you", "activate"],
                    &["during", "the", "turn", "you", "activated"],
                    &["during", "the", "turn", "you", "special", "summon"],
                    &["during", "the", "turn", "you", "normal", "summon"],
                    &["during", "the", "turn", "you", "summon"],
                    &["during", "the", "turn", "this", "card", "is"],
                    &["during", "the", "turn", "this", "card", "was"],
                    &["during", "the", "turn", "this", "effect", "is"],
                    &["during", "the", "turn", "this", "effect", "was"],
                    &["the", "turn", "you", "activate"],
                    &["the", "turn", "you", "activated"],
                ])
                || (cv.has_seq(&["this", "turn"])
                    && cv.has_any_word(&["battles", "attacks"])
                    && !cv.has_any_word(&["was", "were", "battled", "attacked"]))
        });
        let main_start_idx = (self.main_start as usize).min(tokens.len());
        let main_tail = &tokens[main_start_idx..];
        let is_inside_filter_modifier = |abs_idx: usize| -> bool {
            let in_mods = |mods: &[ModifierChunk]| {
                mods.iter().any(|m| {
                    matches!(
                        m.kind,
                        ModifierKind::RelativeClause | ModifierKind::ParticipialPassive
                    ) && m.span.contains(abs_idx)
                })
            };
            if in_mods(&self.subject.modifiers) {
                return true;
            }
            self.predicates.iter().any(|frame| {
                frame
                    .inline_subject
                    .as_ref()
                    .is_some_and(|s| in_mods(&s.modifiers))
                    || frame.object.as_ref().is_some_and(|o| in_mods(&o.modifiers))
            })
        };
        let ends_with_this_or_that_turn = main_tail.windows(2).enumerate().any(|(rel, w)| {
            let abs_idx = main_start_idx + rel;
            let prev_is_past_event = abs_idx
                .checked_sub(1)
                .and_then(|p| tokens.get(p))
                .is_some_and(|pt| {
                    pt.is_any_word(&[
                        "summoned",
                        "activated",
                        "destroyed",
                        "sent",
                        "banished",
                        "inflicted",
                        "used",
                        "applied",
                        "set",
                        "declared",
                        "tributed",
                        "discarded",
                        "drawn",
                        "attacked",
                        "battled",
                    ])
                });
            !w[0].in_paren
                && !w[1].in_paren
                && w[0].is_any_word(&["this", "that"])
                && w[1].is_word("turn")
                && !prev_is_past_event
                && !is_inside_filter_modifier(abs_idx)
        }) || main_tail.windows(4).enumerate().any(|(rel, w)| {
            let abs_idx = main_start_idx + rel;
            !w[0].in_paren
                && !w[1].in_paren
                && !w[2].in_paren
                && !w[3].in_paren
                && !is_inside_filter_modifier(abs_idx)
                && w[0].is_word("the")
                && w[1].is_word("turn")
                && ((w[2].is_word("you") && w[3].is_any_word(&["activate", "activated"]))
                    || (w[2].is_word("it")
                        && w[3].is_word("is")
                        && main_tail.get(rel + 4).is_some_and(|n4| {
                            !n4.in_paren
                                && (matches!(
                                    n4.tok,
                                    Token::ActionVerb(
                                        ActionVerbToken::NormalSummon
                                            | ActionVerbToken::SpecialSummon
                                            | ActionVerbToken::ExtraSummon
                                            | ActionVerbToken::Set
                                    )
                                ) || n4.is_any_word(&["summoned", "set", "activated"]))
                        }))
                    || (w[2].is_word("this")
                        && w[3].is_any_word(&["effect", "card"])
                        && main_tail
                            .get(rel + 4)
                            .is_some_and(|n4| !n4.in_paren && n4.is_word("is"))))
        });
        let is_single_battle_slice = |sl: &[SpannedToken<'_>]| -> bool {
            let cv = ClauseTokenView::from_tokens_with_parens(sl);
            cv.has_any_seq(&[
                &["for", "that", "battle"],
                &["during", "that", "battle"],
                &["in", "that", "battle"],
                &["from", "that", "battle"],
                &["for", "this", "battle"],
                &["from", "this", "battle"],
                &["during", "the", "damage", "step"],
                &["during", "that", "damage", "calculation"],
                &["until", "the", "end", "of", "the", "damage", "step"],
                &["during", "that", "battle", "phase"],
            ])
        };
        let has_single_battle_duration = self.leading_conditions.iter().any(|c| {
            let s = c.span.start as usize;
            let e = (c.span.end as usize).min(tokens.len());
            s < e && is_single_battle_slice(&tokens[s..e])
        }) || self.predicates.iter().any(|frame| {
            frame.obliques.iter().any(|obl| {
                obl.role == ObliqueRole::DurationOrTiming && {
                    let s = obl.span.start as usize;
                    let e = (obl.span.end as usize).min(tokens.len());
                    s < e && is_single_battle_slice(&tokens[s..e])
                }
            })
        });
        let has_main_battle_phase_duration = main_tail.windows(3).enumerate().any(|(rel, w)| {
            let abs_idx = main_start_idx + rel;
            if w[0].in_paren
                || w[1].in_paren
                || w[2].in_paren
                || !w[0].is_any_word(&["this", "that"])
                || !w[1].is_any_word(&["battle", "main"])
                || !w[2].is_word("phase")
                || is_inside_filter_modifier(abs_idx)
            {
                return false;
            }
            let prev = abs_idx.checked_sub(1).map(|p| &tokens[p]);
            let prev2 = abs_idx.checked_sub(2).map(|p| &tokens[p]);
            !(prev.is_some_and(|t| {
                t.is_any_word(&[
                    "except",
                    "of",
                    "end",
                    "ends",
                    "skip",
                    "skips",
                    "conduct",
                    "conducting",
                ])
            }) || (prev.is_some_and(|t| t.is_word("during"))
                && prev2.is_some_and(|t| t.is_word("except"))))
        });
        let has_temporary_duration = !has_rest_of_duel_duration
            && (has_duration_oblique
                || has_leading_duration_framing
                || ends_with_this_or_that_turn
                || has_main_battle_phase_duration);
        let has_until_end_snapshot_duration = {
            let full_v = ClauseTokenView::from_tokens_with_parens(tokens);
            (full_v.has_any_seq(&[
                &["until", "the", "end", "of", "this", "turn"],
                &["until", "the", "end", "of", "the", "battle", "phase"],
                &["until", "the", "end", "of", "the", "damage", "step"],
                &["until", "the", "end", "of", "your", "opponent's", "turn"],
            ]) || (full_v.has_seq(&["until", "the", "end", "phase"])
                && !full_v.has_any_seq(&[
                    &["until", "the", "end", "phase", "of", "the", "next", "turn"],
                    &[
                        "until",
                        "the",
                        "end",
                        "phase",
                        "of",
                        "your",
                        "opponent's",
                        "next",
                        "turn",
                    ],
                ])))
                && !full_v.has_any_seq(&[
                    &["for", "the", "rest", "of", "this", "turn"],
                    &["for", "the", "rest", "of", "the", "turn"],
                    &["for", "the", "rest", "of", "that", "turn"],
                ])
        };
        let targets_face_up_cards = {
            let mv = ClauseTokenView::from_tokens(main_tail);
            mv.has_any_seq(&[
                &["face-up", "monsters"],
                &["face-up", "cards"],
                &["face-up", "spell", "trap"],
                &["face-up", "spells", "traps"],
                &["face-up", "spells"],
                &["face-up", "traps"],
            ])
        };
        let is_xmaterial_grant_sub = {
            let fv = ClauseTokenView::from_tokens(tokens);
            fv.has_any_seq(&[
                &["has", "this", "card", "as", "material"],
                &["has", "this", "card", "as", "xyz", "material"],
            ]) && fv.has_any_word(&["gains", "gain"])
        };
        let is_hypothetical_reveal_replacement = self.leading_conditions.iter().any(|c| {
            let s = c.span.start as usize;
            let e = (c.span.end as usize).min(tokens.len());
            s < e
                && tokens[s..e]
                    .iter()
                    .any(|t| !t.in_paren && t.is_word("would"))
        }) && {
            let mv = ClauseTokenView::from_tokens(main_tail);
            mv.has_word("instead") && mv.has_word("reveal") && mv.has_zone(DuelZone::Hand)
        };
        let is_roll_result_continuation = {
            let fv = ClauseTokenView::from_tokens(tokens);
            fv.has_any_seq(&[
                &["equal", "to", "the", "roll"],
                &["equal", "to", "that", "roll"],
            ])
        };
        let has_when_condition_prefix = self.leading_conditions.iter().any(|c| {
            c.kind == ConditionChunkKind::Conditional
                && tokens
                    .get(c.span.start as usize)
                    .is_some_and(|t| !t.in_paren && t.is_word("when"))
        }) || tokens
            .first()
            .is_some_and(|t| !t.in_paren && t.is_word("otherwise"))
            || is_xmaterial_grant_sub
            || is_hypothetical_reveal_replacement
            || is_roll_result_continuation;
        let has_event_trigger_if_prefix = self.leading_conditions.iter().any(|c| {
            if c.kind != ConditionChunkKind::Conditional {
                return false;
            }
            let s = c.span.start as usize;
            let e = (c.span.end as usize).min(tokens.len());
            if s >= e {
                return false;
            }
            let cond_slice = &tokens[s..e];
            let cond_view = ClauseTokenView::from_tokens(cond_slice);
            if cond_view.starts_with_seq(&["immediately", "after"])
                || cond_view.starts_with_seq(&["each", "time"])
            {
                return true;
            }
            if !tokens
                .get(s)
                .is_some_and(|t| !t.in_paren && t.is_word("if"))
            {
                return false;
            }
            if cond_view.has_any_word(&["battles", "battling"])
                || cond_view.has_seq(&["would", "be", "destroyed"])
            {
                return false;
            }
            cond_view.has_any_word(&["attacks", "attacked", "destroys", "destroyed", "inflicts"])
                || cond_view.has_any_seq(&[
                    &["is", "banished"],
                    &["was", "banished"],
                    &["are", "banished"],
                    &["were", "banished"],
                    &["declares", "an", "attack"],
                    &["is", "special", "summoned"],
                    &["is", "normal", "summoned"],
                    &["is", "flip", "summoned"],
                    &["is", "summoned"],
                    &["sent", "to"],
                    &["leaves", "the", "field"],
                ])
        }) || {
            let full_v = ClauseTokenView::from_tokens(tokens);
            full_v.starts_with_seq(&["immediately", "after"])
                || full_v.starts_with_seq(&["each", "time"])
        };
        let has_summon_method_if_prefix = self.leading_conditions.iter().any(|c| {
            if c.kind != ConditionChunkKind::Conditional {
                return false;
            }
            let s = c.span.start as usize;
            let e = (c.span.end as usize).min(tokens.len());
            if s >= e
                || !tokens
                    .get(s)
                    .is_some_and(|t| !t.in_paren && t.is_word("if"))
            {
                return false;
            }
            let cond_view = ClauseTokenView::from_tokens(&tokens[s..e]);
            cond_view.has_any_seq(&[
                &["if", "summoned", "this", "way"],
                &["if", "special", "summoned", "this", "way"],
                &["was", "special", "summoned"],
                &["was", "normal", "summoned"],
                &["was", "tribute", "summoned"],
                &["was", "fusion", "summoned"],
                &["was", "synchro", "summoned"],
                &["was", "xyz", "summoned"],
                &["was", "link", "summoned"],
                &["was", "ritual", "summoned"],
            ])
        });
        let is_currently_controlled_snapshot = main_tail.windows(2).any(|w| {
            !w[0].in_paren
                && !w[1].in_paren
                && w[0].is_word("currently")
                && w[1].is_any_word(&["control", "controls", "controlled", "on"])
        }) || main_tail.windows(3).any(|w| {
            !w[0].in_paren
                && !w[1].in_paren
                && !w[2].in_paren
                && w[0].is_word("currently")
                && w[2].is_any_word(&["control", "controls", "controlled"])
        });
        let is_self_subject_clause = self.subject.head_span.is_some_and(|span| {
            let mut it = span.slice(tokens).iter().filter(|t| !t.in_paren);
            matches!(it.next(), Some(t) if t.is_word("this"))
                && it.any(|t| t.is_any_word(&["card", "card's", "monster", "monster's"]))
        }) || {
            let mv = ClauseTokenView::from_tokens(main_tail);
            mv.starts_with_seq(&["this", "card"])
                || mv.starts_with_seq(&["this", "card's"])
                || mv.starts_with_seq(&["this", "monster"])
                || mv.starts_with_seq(&["this", "monster's"])
        };
        let is_while_equipped_condition = {
            let full_v = ClauseTokenView::from_tokens(tokens);
            let words = full_v.words();
            let has_host_equipped_monster = words.windows(3).enumerate().any(|(i, w)| {
                w[0].eq_ignore_ascii_case("the")
                    && w[1].eq_ignore_ascii_case("equipped")
                    && (w[2].eq_ignore_ascii_case("monster")
                        || w[2].eq_ignore_ascii_case("monster's"))
                    && !(is_self_subject_clause && i > 0 && words[i - 1].eq_ignore_ascii_case("of"))
            });
            full_v.has_any_seq(&[
                &["while", "this", "card", "is", "an", "equip"],
                &["while", "this", "card", "is", "equipped"],
                &["while", "equipped", "to"],
                &["while", "equipped", "with", "this"],
                &["while", "equipped", "with", "a", "monster", "by", "this"],
                &["while", "a", "monster", "is", "equipped"],
                &["when", "equipped", "to", "a", "monster"],
                &["equipped", "with", "this", "card"],
                &["equipped", "with", "this", "monster"],
            ]) || has_host_equipped_monster
                || (full_v.has_seq(&["while", "equipped"])
                    && !full_v.has_seq(&["while", "equipped", "with"]))
        };
        let is_plural_field_group = {
            let is_singular_self_or_anaphoric_subject = {
                let subject_tokens = self
                    .subject
                    .head_span
                    .map(|span| span.slice(tokens))
                    .filter(|s| !s.is_empty())
                    .unwrap_or(main_tail);
                let sv = ClauseTokenView::from_tokens(subject_tokens);
                let mv = ClauseTokenView::from_tokens(main_tail);
                let has_coord_subject = self.subject.head_span.is_some_and(|span| {
                    span.slice(tokens).iter().any(|t| {
                        !t.in_paren && matches!(t.tok, Token::And | Token::Or | Token::AndOr)
                    })
                }) || {
                    mv.starts_with_seq(&["this", "card", "and"])
                        || mv.starts_with_seq(&["this", "monster", "and"])
                        || mv.starts_with_seq(&["that", "monster", "and"])
                        || mv.starts_with_seq(&["that", "target", "and"])
                        || mv.has_seq(&["as", "well", "as"])
                };
                let starts_with_elided_self_stat_verb =
                    mv.starts_with_seq(&["gains"]) || mv.starts_with_seq(&["loses"]);
                !has_coord_subject
                    && (is_self_subject_clause
                        || starts_with_elided_self_stat_verb
                        || sv.starts_with_seq(&["this", "card"])
                        || sv.starts_with_seq(&["this", "card's"])
                        || sv.starts_with_seq(&["this", "monster"])
                        || sv.starts_with_seq(&["this", "monster's"])
                        || sv.starts_with_seq(&["that", "monster"])
                        || sv.starts_with_seq(&["that", "monster's"])
                        || sv.starts_with_seq(&["that", "target"])
                        || sv.starts_with_seq(&["that", "target's"])
                        || sv.starts_with_seq(&["it"])
                        || sv.starts_with_seq(&["its"]))
            };
            let mut plural_end = main_tail.len();
            for i in 0..main_tail.len() {
                if main_tail[i].in_paren {
                    continue;
                }
                if main_tail[i]
                    .is_any_word(&["equal", "equals", "if", "while", "unless", "when", "using"])
                {
                    plural_end = i;
                    break;
                }
                if i + 1 < main_tail.len() && !main_tail[i + 1].in_paren {
                    let w0 = &main_tail[i];
                    let w1 = &main_tail[i + 1];
                    if (w0.is_any_word(&["unaffected", "destroyed", "targeted", "banished"])
                        && w1.is_word("by"))
                        || (i > 0 && w0.is_word("for") && w1.is_word("each"))
                        || (w0.is_word("of")
                            && w1.is_word("the")
                            && (i == 0 || !main_tail[i - 1].is_any_word(&["all", "each"])))
                        || (w0.is_word("attacks") && w1.is_word("on"))
                        || (w0.is_word("attack") && w1.tok == Token::AllKw)
                    {
                        plural_end = i;
                        break;
                    }
                }
                if i + 3 < main_tail.len()
                    && !main_tail[i + 1].in_paren
                    && !main_tail[i + 2].in_paren
                    && !main_tail[i + 3].in_paren
                    && main_tail[i].is_word("up")
                    && main_tail[i + 1].is_word("to")
                    && main_tail[i + 2].is_word("the")
                    && main_tail[i + 3].is_word("number")
                {
                    plural_end = i;
                    break;
                }
            }
            let plural_slice = &main_tail[..plural_end];
            let pv = ClauseTokenView::from_tokens(plural_slice);
            let has_all_group = !is_singular_self_or_anaphoric_subject
                && (pv.has_any_seq(&[
                    &["each", "of", "your"],
                    &["all", "monsters"],
                    &["all", "face-up", "monsters"],
                    &["all", "other", "monsters"],
                    &["all", "cards"],
                    &["all", "face-up", "cards"],
                    &["all", "other", "spell", "trap"],
                    &["all", "spell", "trap"],
                    &["all", "other", "spells", "traps"],
                    &["all", "spells", "traps"],
                    &["all", "spells"],
                    &["all", "traps"],
                ]) || plural_slice.iter().enumerate().any(|(i, t)| {
                    !t.in_paren
                        && (t.tok == Token::AllKw || t.is_word("every"))
                        && plural_slice[i + 1..plural_slice.len().min(i + 6)]
                            .iter()
                            .any(|nt| {
                                !nt.in_paren
                                    && (matches!(nt.tok, Token::Quoted | Token::HeadCategory(_))
                                        && t.is_word("every")
                                        || nt.is_any_word(&[
                                            "monsters",
                                            "monsters'",
                                            "cards",
                                            "cards'",
                                            "spells",
                                            "traps",
                                            "spell/trap",
                                            "spell/traps",
                                            "effects",
                                        ]))
                            })
                }));
            let has_plural_np_head = !is_singular_self_or_anaphoric_subject
                && plural_slice.iter().enumerate().any(|(i, t)| {
                    !t.in_paren
                        && ((matches!(t.tok, Token::HeadCategory(_)) && t.is_plural_head())
                            || t.is_any_word(&[
                                "monsters",
                                "monsters'",
                                "cards",
                                "cards'",
                                "spells",
                                "traps",
                                "spell/traps",
                                "spells/traps",
                            ])
                            || (t.is_word("effects")
                                && i > 0
                                && !plural_slice[i - 1].in_paren
                                && plural_slice[i - 1].is_word("spell/trap")))
                        && (i == 0
                            || !(i.saturating_sub(3)..i).any(|j| {
                                let pt = &plural_slice[j];
                                if pt.in_paren {
                                    return false;
                                }
                                if pt.is_any_word(&[
                                    "that", "those", "these", "1", "a", "an", "each", "both",
                                ]) {
                                    return true;
                                }
                                if matches!(pt.tok, Token::Number(_)) {
                                    // Numeric Level/Rank/Link or ATK/DEF filters (`"Level 9 or higher"`,
                                    // `"Rank 4"`, `"2000 or more ATK"`) describe a property, not a card count.
                                    let is_level_attr = j > 0
                                        && matches!(
                                            plural_slice[j - 1].tok,
                                            Token::LevelRankLinkKw(_)
                                        );
                                    let is_stat_or_cmp =
                                        plural_slice.get(j + 1).is_some_and(|nt| {
                                            !nt.in_paren
                                                && matches!(
                                                    nt.tok,
                                                    Token::CmpOp(_) | Token::StatKw(_)
                                                )
                                        });
                                    return !is_level_attr && !is_stat_or_cmp;
                                }
                                false
                            }))
                });
            has_all_group || has_plural_np_head
        };
        let restricted_sent_from_zones_mask = {
            let mut mask = 0u16;
            let mut i = 0usize;
            while i < main_tail.len() {
                let is_sent = !main_tail[i].in_paren
                    && (matches!(main_tail[i].tok, Token::ActionVerb(ActionVerbToken::Send))
                        || main_tail[i].is_word("sent"));
                if is_sent {
                    let mut j = i + 1;
                    let mut saw_from = false;
                    while j < main_tail.len() {
                        let t = &main_tail[j];
                        if t.in_paren {
                            j += 1;
                            continue;
                        }
                        if matches!(t.tok, Token::Comma | Token::Semicolon | Token::Period)
                            || t.slice.eq_ignore_ascii_case("to")
                        {
                            break;
                        }
                        if t.slice.eq_ignore_ascii_case("from") {
                            saw_from = true;
                        } else if saw_from {
                            match t.tok {
                                Token::SubType(SubTypeToken::Field) => {
                                    mask |= duel_zone_mask_bit(DuelZone::Field);
                                }
                                Token::Zone(
                                    z @ (DuelZone::Field
                                    | DuelZone::MonsterZone
                                    | DuelZone::SpellTrapZone
                                    | DuelZone::Hand
                                    | DuelZone::Deck
                                    | DuelZone::ExtraDeck),
                                ) => {
                                    mask |= duel_zone_mask_bit(z);
                                }
                                _ => {}
                            }
                        }
                        j += 1;
                    }
                    if mask != 0 {
                        break;
                    }
                }
                i += 1;
            }
            mask
        };
        let has_restricted_sent_from_source = restricted_sent_from_zones_mask != 0;

        ClauseLocationSemantics {
            actor,
            has_causative_make_opponent,
            explicit_from_controller: src_signals.resolve(allow_source_default_field),
            explicit_to_controller: dst_signals.resolve(false),
            dest_inherits_source_owner: dst_signals.inherits_owner,
            is_anaphoric_object,
            explicit_source_zones_mask,
            explicit_dest_zones_mask,
            explicit_prohibition_zones_mask,
            while_presence_zones_mask,
            hypothetical_if_would_zones_mask,
            has_temporary_duration,
            has_single_battle_duration,
            has_until_end_snapshot_duration,
            has_rest_of_duel_duration,
            targets_face_up_cards,
            has_when_condition_prefix,
            restricted_sent_from_zones_mask,
            has_restricted_sent_from_source,
            has_event_trigger_if_prefix,
            has_summon_method_if_prefix,
            is_currently_controlled_snapshot,
            is_while_equipped_condition,
            is_plural_field_group,
        }
    }

    /// Extracts explicit source/destination zones strictly from `ProhibitionCannot` predicate frames
    /// (plus nominal subject zones when the main predicate is a prohibition), excluding affirmative
    /// sibling frames (`"Special Summon from your Extra Deck, but it cannot attack"`) and any
    /// `"except ..."` exclusion clauses (`"except from the hand or the Extra Deck"`).
    pub fn infer_prohibition_zones_mask(&self, tokens: &[SpannedToken<'_>]) -> u16 {
        let mut mask = 0u16;

        // Subordinate `", but you cannot ..."` / `", you cannot ..."` / `", but neither player can ..."`
        // tails are grouped under `DurationOrTiming` or comma-spliced after an active summon frame
        // (`Dragonoid Generator`), so parse any trailing prohibition clause independently.
        if let Some(split_idx) = tokens.iter().enumerate().find_map(|(i, t)| {
            if !t.in_paren
                && (t.is_word("but") || t.is_word("also") || t.tok == Token::Comma)
                && i + 1 < tokens.len()
            {
                let tail_v = ClauseTokenView::from_tokens(&tokens[i + 1..]);
                let starts_proh = if t.tok == Token::Comma || t.is_word("also") {
                    tail_v.starts_with_seq(&["you", "cannot"])
                        || tail_v.starts_with_seq(&["your", "opponent", "cannot"])
                        || tail_v.starts_with_seq(&["neither", "player", "can"])
                        || tail_v.starts_with_seq(&["for", "the", "rest"])
                        || tail_v.starts_with_seq(&["also", "you", "cannot"])
                        || tail_v.starts_with_seq(&["also", "your", "opponent", "cannot"])
                        || tail_v.starts_with_seq(&["also", "neither", "player", "can"])
                        || tail_v.starts_with_seq(&["also", "for", "the", "rest"])
                        || tokens
                            .get(i + 1)
                            .is_some_and(|n| !n.in_paren && n.tok == Token::YouCanOnly)
                } else {
                    tail_v.has_any_seq(&[
                        &["you", "cannot"],
                        &["you", "can", "only"],
                        &["your", "opponent", "cannot"],
                        &["neither", "player", "can"],
                    ])
                };
                if starts_proh {
                    return Some(i);
                }
            }
            None
        }) {
            let tail_toks = &tokens[split_idx + 1..];
            if !tail_toks.is_empty() {
                mask |= chunk_sub_clause(tail_toks).infer_prohibition_zones_mask(tail_toks);
            }
        }

        let is_max_summon_cap_frame = |f: &PredicateFrame| -> bool {
            f.verb.polarity == VerbPolarity::Affirmative
                && f.frame_span.slice(tokens).windows(3).any(|w| {
                    !w[0].in_paren
                        && w[0].is_word("a")
                        && w[1].is_word("maximum")
                        && w[2].is_word("of")
                })
        };
        let has_prohibition_frame = self.predicates.iter().any(|f| {
            f.verb.polarity == VerbPolarity::ProhibitionCannot || is_max_summon_cap_frame(f)
        });
        if !has_prohibition_frame {
            // Column-scoped passive prohibitions whose verb is non-zonal (e.g.
            // `"Each of your opponent's monsters in the same column as one of your 'S-Force'
            // monsters cannot change its battle position / cannot be used as material"`).
            if let Some(cannot_idx) = tokens
                .iter()
                .position(|t| !t.in_paren && t.is_word("cannot"))
            {
                let pre_cannot = &tokens[..cannot_idx];
                let has_this_turn = tokens.windows(2).any(|w| {
                    !w[0].in_paren && !w[1].in_paren && w[0].is_word("this") && w[1].is_word("turn")
                });
                if !has_this_turn
                    && pre_cannot.windows(2).any(|w| {
                        !w[0].in_paren
                            && !w[1].in_paren
                            && w[0].is_any_word(&["same", "card's", "that", "this"])
                            && w[1].is_any_word(&["column", "columns"])
                    })
                {
                    mask |= duel_zone_mask_bit(DuelZone::MonsterZone);
                }
            }
            return mask;
        }

        // Helper: returns true if an oblique phrase is preceded by `except` (exclusion clause),
        // a comparison reference (`"same ... as ..."`), or a subordinating condition conjunction
        // (`while`, `if`, `when`) inside the frame.
        let is_after_except_or_cond = |obl_start: usize, frame_start: usize| -> bool {
            let scan_start = frame_start.min(obl_start);
            let slice = &tokens[scan_start..obl_start];
            let has_same_comparison_as = slice.iter().enumerate().any(|(i, t)| {
                !t.in_paren
                    && t.is_word("same")
                    && slice[i + 1..]
                        .iter()
                        .any(|nt| !nt.in_paren && nt.is_word("as"))
            });
            has_same_comparison_as
                || slice.iter().any(|t| {
                    !t.in_paren
                        && (t.is_word("except")
                            || t.is_word("while")
                            || t.is_word("if")
                            || t.is_word("when"))
                })
        };

        // If the first predicate is a prohibition, include explicit zones on the nominal subject
        // (e.g. `"Cards in your opponent's GY cannot be banished"`, `"Monsters on the field cannot..."`).
        if self.has_main_prohibition()
            && self.subject.is_passive_or_nominal_subject
            && !self.subject.is_explicit_player
        {
            let subj_start = self.main_start as usize;
            if let Some(head) = self.subject.head_span {
                scan_object_internal_source_zones(
                    tokens,
                    subj_start,
                    head.start as usize,
                    head.end as usize,
                    |_| false,
                    false,
                    false,
                    &mut |z| mask |= duel_zone_mask_bit(z),
                );
                let head_slice = head.slice(tokens);
                if head_slice.windows(2).any(|w| {
                    !w[0].in_paren
                        && !w[1].in_paren
                        && w[0].is_any_word(&["same", "card's", "that", "this"])
                        && w[1].is_any_word(&["column", "columns"])
                }) {
                    mask |= duel_zone_mask_bit(DuelZone::MonsterZone);
                }
            }
            let has_this_turn = tokens.windows(2).any(|w| {
                !w[0].in_paren && !w[1].in_paren && w[0].is_word("this") && w[1].is_word("turn")
            });
            for m in &self.subject.modifiers {
                if !has_this_turn {
                    let m_slice = m.span.slice(tokens);
                    if m_slice.windows(2).any(|w| {
                        !w[0].in_paren
                            && !w[1].in_paren
                            && w[0].is_any_word(&["same", "card's", "that", "this"])
                            && w[1].is_any_word(&["column", "columns"])
                    }) {
                        mask |= duel_zone_mask_bit(DuelZone::MonsterZone);
                    }
                }
                if matches!(
                    m.kind,
                    ModifierKind::Prepositional
                        | ModifierKind::ParticipialPassive
                        | ModifierKind::RelativeClause
                ) && !is_whose_or_comparison_modifier(tokens, m.span)
                {
                    let is_part_or_rel = matches!(
                        m.kind,
                        ModifierKind::ParticipialPassive | ModifierKind::RelativeClause
                    );
                    scan_object_internal_source_zones(
                        tokens,
                        subj_start,
                        m.span.start as usize,
                        m.span.end as usize,
                        |_| false,
                        is_part_or_rel,
                        false,
                        &mut |z| mask |= duel_zone_mask_bit(z),
                    );
                }
            }
        }

        let mut saw_prohibition_frame = false;
        for frame in &self.predicates {
            let is_max_summon_cap = is_max_summon_cap_frame(frame);
            let is_coord_or_return_proh =
                saw_prohibition_frame
                    && frame.verb.polarity == VerbPolarity::Affirmative
                    && frame
                        .frame_span
                        .start
                        .checked_sub(1)
                        .and_then(|i| tokens.get(i as usize))
                        .is_some_and(|t| !t.in_paren && t.tok == Token::Or)
                    && frame.verb.span.slice(tokens).iter().any(|t| {
                        !t.in_paren && t.tok == Token::ActionVerb(ActionVerbToken::Return)
                    });
            if frame.verb.polarity == VerbPolarity::ProhibitionCannot {
                saw_prohibition_frame = true;
            }
            if frame.verb.polarity != VerbPolarity::ProhibitionCannot
                && !is_max_summon_cap
                && !is_coord_or_return_proh
            {
                continue;
            }
            // A prohibition whose direct object is possessive-anaphoric (`"that monster's effects
            // on the field"`, `"that target's effects"`, `"its effects"`) restricts a specific
            // prior card rather than declaring a zone-wide floodgate.
            if frame
                .object
                .as_ref()
                .is_some_and(|obj| obj.anaphora == AnaphoraKind::PossessiveItsTheir)
            {
                continue;
            }
            let frame_start = frame.frame_span.start as usize;
            let frame_end = (frame.frame_span.end as usize).min(tokens.len());
            let frame_view = if frame_start < frame_end {
                Some(ClauseTokenView::from_tokens(
                    &tokens[frame_start..frame_end],
                ))
            } else {
                None
            };
            let frame_is_with_this_effect = frame_view.as_ref().is_some_and(|fv| {
                fv.has_any_seq(&[
                    &["with", "this", "effect"],
                    &["by", "the", "effect", "of"],
                    &["to", "activate", "this", "effect"],
                    &["cannot", "activate", "it"],
                    &["cards", "with", "its", "name"],
                    &["cards", "with", "the", "same", "name"],
                ]) || (fv.has_seq(&["by", "this", "effect"])
                    && !fv.has_any_seq(&[
                        &["summoned", "by", "this", "effect"],
                        &["special", "summoned", "by", "this", "effect"],
                    ]))
            });
            if frame_is_with_this_effect {
                continue;
            }
            let verb_start = frame.verb.span.start as usize;
            let verb_end = (frame.verb.span.end as usize).min(tokens.len());
            let mut frame_has_banish_verb = false;
            if verb_start < verb_end && !frame_is_with_this_effect {
                let verb_slice = &tokens[verb_start..verb_end];
                if verb_slice
                    .iter()
                    .any(|vt| !vt.in_paren && vt.tok == Token::ActionVerb(ActionVerbToken::Draw))
                {
                    // `EFFECT_CANNOT_DRAW` scopes both Deck and Hand.
                    mask |= duel_zone_mask_bit(DuelZone::Deck) | duel_zone_mask_bit(DuelZone::Hand);
                }
                if verb_slice.iter().any(|vt| {
                    !vt.in_paren
                        && matches!(
                            vt.tok,
                            Token::ActionVerb(ActionVerbToken::Banish)
                                | Token::Zone(DuelZone::Banished)
                        )
                }) {
                    frame_has_banish_verb = true;
                }
            }
            let mask_before_frame_args = mask;
            if let Some(obj) = &frame.object {
                if !is_after_except_or_cond(obj.span.start as usize, frame_start) {
                    scan_object_internal_source_zones(
                        tokens,
                        frame_start,
                        obj.span.start as usize,
                        obj.span.end as usize,
                        |idx| {
                            is_excluded_object_modifier_idx(tokens, &obj.modifiers, idx)
                                || is_after_except_or_cond(idx, obj.span.start as usize)
                        },
                        false,
                        false,
                        &mut |z| mask |= duel_zone_mask_bit(z),
                    );
                }
                for m in &obj.modifiers {
                    let starts_with_cond_conj =
                        tokens.get(m.span.start as usize).is_some_and(|t| {
                            !t.in_paren
                                && (t.is_word("while") || t.is_word("if") || t.is_word("when"))
                        });
                    if !starts_with_cond_conj
                        && !is_after_except_or_cond(m.span.start as usize, frame_start)
                        && !matches!(
                            m.kind,
                            ModifierKind::ExclusionExcept | ModifierKind::IncludingClause
                        )
                        && !is_whose_or_comparison_modifier(tokens, m.span)
                    {
                        let is_part_or_rel = matches!(
                            m.kind,
                            ModifierKind::ParticipialPassive | ModifierKind::RelativeClause
                        );
                        scan_object_internal_source_zones(
                            tokens,
                            frame_start,
                            m.span.start as usize,
                            m.span.end as usize,
                            |_| false,
                            is_part_or_rel,
                            false,
                            &mut |z| mask |= duel_zone_mask_bit(z),
                        );
                        let m_slice = m.span.slice(tokens);
                        if m_slice.windows(2).any(|w| {
                            !w[0].in_paren
                                && !w[1].in_paren
                                && w[0].is_any_word(&["same", "card's", "that", "this"])
                                && w[1].is_any_word(&["column", "columns"])
                        }) {
                            mask |= duel_zone_mask_bit(DuelZone::MonsterZone);
                        }
                    }
                }
            }
            for obl in &frame.obliques {
                if is_after_except_or_cond(obl.span.start as usize, frame_start) {
                    if let ObliqueRole::Source { zones, .. } = &obl.role {
                        if zones.contains(&DuelZone::ExtraDeck)
                            && frame_view.as_ref().is_some_and(|fv| {
                                fv.has_seq(&["special", "summon"])
                                    && fv.has_any_seq(&[
                                        &["or", "from", "the", "extra", "deck"],
                                        &["or", "from", "your", "extra", "deck"],
                                    ])
                            })
                        {
                            mask |= duel_zone_mask_bit(DuelZone::ExtraDeck);
                        }
                    }
                    continue;
                }
                match &obl.role {
                    ObliqueRole::Source { zones, .. } => {
                        for &z in zones {
                            mask |= duel_zone_mask_bit(z);
                        }
                    }
                    ObliqueRole::Destination { zone: Some(z), .. } => {
                        mask |= duel_zone_mask_bit(*z);
                    }
                    _ => {}
                }
                let obl_slice = obl.span.slice(tokens);
                if obl_slice.windows(2).any(|w| {
                    !w[0].in_paren && !w[1].in_paren && w[0].is_word("points") && w[1].is_word("to")
                }) {
                    mask |= duel_zone_mask_bit(DuelZone::MonsterZone);
                }
            }
            if frame_has_banish_verb {
                // `"Neither player can banish cards from the GY"` (`Gravekeeper's Inscription`)
                // uses `EFFECT_NECRO_VALLEY` (GY only), whereas `"Your opponent cannot banish
                // cards from [either|your] GY"` (`Kycoo`, `Blue-Eyes Ultimate Spirit Dragon`)
                // uses `EFFECT_CANNOT_REMOVE` (Banished + GY).
                let added_gy =
                    ((mask & !mask_before_frame_args) & duel_zone_mask_bit(DuelZone::GY)) != 0;
                let is_neither_player_gy = added_gy
                    && ClauseTokenView::from_tokens(tokens)
                        .has_seq(&["neither", "player", "can", "banish"]);
                if !is_neither_player_gy {
                    mask |= duel_zone_mask_bit(DuelZone::Banished);
                }
            }
        }
        mask
    }

    /// Scans top-level `"while ..."` grammatical self-presence clauses across the sub-clause
    /// tokens (e.g. `"while on the field or in the GY"`, `"while in the GY"`,
    /// `"while in the hand or field"`, `"while this card is face-up on the field"`)
    /// and returns a bitmask of the explicitly named `DuelZone`s.
    fn infer_while_presence_zones_mask(&self, tokens: &[SpannedToken<'_>]) -> u16 {
        let mut mask = 0u16;
        let mut i = 0usize;
        while i < tokens.len() {
            if tokens[i].in_paren || !tokens[i].is_word("while") {
                i += 1;
                continue;
            }
            // Advance past `while [this [face-up] [<SubType/Head>] (card|monster)[, Summoned this way,]|it|they|a [face-up] monster] [is|are] [face-up]`.
            let mut idx = i + 1;
            if idx < tokens.len()
                && !tokens[idx].in_paren
                && tokens[idx].is_any_word(&["this", "it", "they", "a"])
            {
                let started_a = tokens[idx].is_word("a");
                idx += 1;
                while idx < tokens.len()
                    && !tokens[idx].in_paren
                    && (tokens[idx].is_any_word(&[
                        "face-up",
                        "face-down",
                        "special",
                        "normal",
                        "tribute",
                        "flip",
                        "fusion",
                        "synchro",
                        "xyz",
                        "link",
                        "ritual",
                        "pendulum",
                        "summoned",
                        "set",
                        "equipped",
                        "card",
                        "monster",
                        "is",
                        "are",
                    ]) || matches!(
                        tokens[idx].tok,
                        Token::SubType(_)
                            | Token::HeadCategory(_)
                            | Token::ActionVerb(
                                ActionVerbToken::SpecialSummon
                                    | ActionVerbToken::NormalSummon
                                    | ActionVerbToken::ExtraSummon
                                    | ActionVerbToken::Set
                            )
                    ) || (!started_a
                        && tokens[idx].tok == Token::Comma
                        && tokens.get(idx + 1).is_some_and(|n| {
                            !n.in_paren && n.is_any_word(&["summoned", "special"])
                        })))
                {
                    if tokens[idx].tok == Token::Comma {
                        // Skip appositive `, Summoned this way,` (`The Bystial Alba Los`).
                        idx += 1;
                        while idx < tokens.len()
                            && !tokens[idx].in_paren
                            && tokens[idx].tok != Token::Comma
                        {
                            idx += 1;
                        }
                        if idx < tokens.len() && tokens[idx].tok == Token::Comma {
                            idx += 1;
                        }
                        continue;
                    }
                    let was_copula = tokens[idx].is_any_word(&["is", "are"]);
                    idx += 1;
                    if was_copula {
                        break;
                    }
                }
            }
            while idx < tokens.len()
                && !tokens[idx].in_paren
                && tokens[idx].is_any_word(&["face-up", "face-down"])
            {
                idx += 1;
            }
            if idx >= tokens.len() || tokens[idx].in_paren {
                i += 1;
                continue;
            }
            // Must begin a grammatical location/state predicate (`on`, `in`, `banished`),
            // NOT a player-control clause (`you control`, `your opponent`, `there is`).
            let starts_loc = tokens[idx].is_any_word(&["on", "in", "banished"])
                || matches!(tokens[idx].tok, Token::Zone(DuelZone::Banished));
            if !starts_loc {
                i = idx + 1;
                continue;
            }
            let mut j = idx;
            while j < tokens.len() {
                let tok = &tokens[j];
                if tok.in_paren {
                    j += 1;
                    continue;
                }
                if matches!(tok.tok, Token::Period | Token::Semicolon | Token::Colon) {
                    break;
                }
                if tok.tok == Token::Comma {
                    let next_continues_zone_list = tokens.get(j + 1).is_some_and(|nt| {
                        !nt.in_paren
                            && (matches!(
                                nt.tok,
                                Token::Zone(_) | Token::Or | Token::AndOr | Token::And
                            ) || nt.is_any_word(&[
                                "on",
                                "in",
                                "the",
                                "your",
                                "either",
                                "banished",
                                "banishment",
                                "field",
                                "face-up",
                                "face-down",
                            ]))
                    });
                    if next_continues_zone_list {
                        j += 1;
                        continue;
                    }
                    break;
                }
                match tok.tok {
                    Token::Zone(z) => {
                        mask |= duel_zone_mask_bit(z);
                    }
                    Token::Or | Token::AndOr | Token::And => {}
                    _ if tok.is_word("banished") || tok.is_word("banishment") => {
                        mask |= duel_zone_mask_bit(DuelZone::Banished);
                    }
                    _ if tok.is_word("field") => {
                        mask |= duel_zone_mask_bit(DuelZone::Field);
                    }
                    _ if tok.is_any_word(&[
                        "on",
                        "in",
                        "the",
                        "your",
                        "either",
                        "face-up",
                        "face-down",
                        "main",
                        "extra",
                        "monster",
                        "spell",
                        "trap",
                        "pendulum",
                        "zone",
                        "zones",
                    ]) => {}
                    _ => break,
                }
                j += 1;
            }
            i = j.max(i + 1);
        }
        mask
    }

    /// Zero-allocation bitmask counterpart of `infer_source_zones` (explicit source zones only,
    /// without default fallback).
    fn infer_source_zones_mask(&self, tokens: &[SpannedToken<'_>]) -> u16 {
        let mut mask = 0u16;

        let has_main_source_oblique = self.predicates.iter().any(|f| {
            f.obliques
                .iter()
                .any(|o| matches!(&o.role, ObliqueRole::Source { zones, .. } if !zones.is_empty()))
        });

        let scan_subject_zones = |subj: &SubjectChunk, subj_frame_start: usize, mask: &mut u16| {
            if subj.is_passive_or_nominal_subject && !subj.is_explicit_player {
                if let Some(head) = subj.head_span {
                    scan_object_internal_source_zones(
                        tokens,
                        subj_frame_start,
                        head.start as usize,
                        head.end as usize,
                        |_| false,
                        false,
                        has_main_source_oblique,
                        &mut |z| *mask |= duel_zone_mask_bit(z),
                    );
                }
                for m in &subj.modifiers {
                    if matches!(
                        m.kind,
                        ModifierKind::Prepositional
                            | ModifierKind::ParticipialPassive
                            | ModifierKind::RelativeClause
                    ) && !is_whose_or_comparison_modifier(tokens, m.span)
                    {
                        let is_part_or_rel = matches!(
                            m.kind,
                            ModifierKind::ParticipialPassive | ModifierKind::RelativeClause
                        );
                        scan_object_internal_source_zones(
                            tokens,
                            subj_frame_start,
                            m.span.start as usize,
                            m.span.end as usize,
                            |_| false,
                            is_part_or_rel,
                            false,
                            &mut |z| *mask |= duel_zone_mask_bit(z),
                        );
                    }
                }
            }
        };

        // Check nominal/passive subject if present (e.g., "Monsters your opponent controls cannot...",
        // "Cards in your opponent's GY cannot be banished", "All monsters in your GY are banished",
        // "cards in your Pendulum Zones cannot be destroyed")
        scan_subject_zones(&self.subject, self.main_start as usize, &mut mask);

        // Fronted source prepositional oblique before the first predicate (`Toy Box`:
        // `"From your hand, Deck, face-up Monster Zone, and/or GY, choose ..."`):
        let m_start = self.main_start as usize;
        if tokens
            .get(m_start)
            .is_some_and(|t| !t.in_paren && t.is_word("from"))
        {
            let fronted_end = self
                .predicates
                .first()
                .map(|f| f.frame_span.start as usize)
                .unwrap_or(tokens.len());
            if fronted_end > m_start + 1 {
                scan_object_internal_source_zones(
                    tokens,
                    m_start,
                    m_start,
                    fronted_end,
                    |_| false,
                    false,
                    false,
                    &mut |z| mask |= duel_zone_mask_bit(z),
                );
            }
        }

        for (frame_idx, frame) in self.predicates.iter().enumerate() {
            if frame_idx > 0 && frame.verb.is_infinitive_purpose && mask != 0 {
                continue;
            }
            // A trailing prohibition drawback (`"Special Summon those Rock monsters, but their
            // effects that activate on the field cannot be activated this turn"`) must never leak
            // field/zone qualifiers into the preceding affirmative action's source zones.
            if frame_idx > 0
                && frame.verb.polarity == VerbPolarity::ProhibitionCannot
                && self.predicates[0].verb.polarity == VerbPolarity::Affirmative
            {
                continue;
            }
            let frame_start = frame.frame_span.start as usize;
            if let Some(inline_subj) = &frame.inline_subject {
                scan_subject_zones(inline_subj, frame_start, &mut mask);
            }
            if let Some(obj) = &frame.object {
                scan_object_internal_source_zones(
                    tokens,
                    frame_start,
                    obj.span.start as usize,
                    obj.span.end as usize,
                    |idx| is_excluded_object_modifier_idx(tokens, &obj.modifiers, idx),
                    false,
                    has_main_source_oblique,
                    &mut |z| mask |= duel_zone_mask_bit(z),
                );
                for m in &obj.modifiers {
                    if !matches!(
                        m.kind,
                        ModifierKind::ExclusionExcept | ModifierKind::IncludingClause
                    ) && !is_whose_or_comparison_modifier(tokens, m.span)
                    {
                        let is_part_or_rel = matches!(
                            m.kind,
                            ModifierKind::ParticipialPassive | ModifierKind::RelativeClause
                        );
                        scan_object_internal_source_zones(
                            tokens,
                            frame_start,
                            m.span.start as usize,
                            m.span.end as usize,
                            |_| false,
                            is_part_or_rel,
                            is_part_or_rel && !has_main_source_oblique,
                            &mut |z| mask |= duel_zone_mask_bit(z),
                        );
                    }
                }
            }

            // Handle `"banish 2 materials from it"` / `"add 1 of your materials from a ... Xyz Monster"`
            // (strictly excluding `"Fusion/Synchro/Link/Ritual Materials from your GY/hand/Deck"`).
            if frame.object.as_ref().is_some_and(|obj| {
                let obj_slice = obj.span.slice(tokens);
                obj_slice
                    .iter()
                    .any(|t| !t.in_paren && t.is_any_word(&["material", "materials"]))
                    && !obj_slice.iter().any(|t| {
                        !t.in_paren
                            && matches!(
                                t.tok,
                                Token::HeadCategory(_)
                                    | Token::SubType(
                                        SubTypeToken::Fusion
                                            | SubTypeToken::Synchro
                                            | SubTypeToken::Link
                                            | SubTypeToken::Ritual
                                    )
                            )
                    })
            }) && frame.obliques.iter().any(|obl| {
                let os = obl.span.slice(tokens);
                os.first()
                    .is_some_and(|ft| !ft.in_paren && ft.is_word("from"))
                    && !os
                        .iter()
                        .any(|t| !t.in_paren && matches!(t.tok, Token::Zone(_)))
                    && os.iter().any(|t| {
                        !t.in_paren
                            && (t.tok == Token::SubType(SubTypeToken::Xyz)
                                || t.is_any_word(&["it", "them", "that", "this", "those"]))
                    })
            }) {
                mask |= duel_zone_mask_bit(DuelZone::XyzMaterial);
                continue;
            }
            for obl in &frame.obliques {
                if let ObliqueRole::Source { zones, .. } = &obl.role {
                    for &z in zones {
                        mask |= duel_zone_mask_bit(z);
                    }
                }
            }
        }
        mask
    }

    /// Infers source `DuelZone`s from the structured `SubjectChunk`, `ObjectChunk`, and `ObliqueRole::Source`
    /// constituents, structurally excluding `leading_conditions`, `inline_condition`,
    /// `ObliqueRole::Destination`, `ObliqueRole::Recipient`, `ObliqueRole::RoleOrState`,
    /// `ObliqueRole::ScalarOrComparison`, and `ObliqueRole::DurationOrTiming`.
    pub fn infer_source_zones(
        &self,
        tokens: &[SpannedToken<'_>],
        default_zones: &[DuelZone],
    ) -> Vec<DuelZone> {
        let mask = self.infer_source_zones_mask(tokens);
        let has = |z: DuelZone| (mask & duel_zone_mask_bit(z)) != 0;

        let mut zones = Vec::new();
        if has(DuelZone::Hand) {
            zones.push(DuelZone::Hand);
        }
        if has(DuelZone::Deck) {
            zones.push(DuelZone::Deck);
        }
        if has(DuelZone::ExtraDeck) {
            zones.push(DuelZone::ExtraDeck);
        }
        if has(DuelZone::GY) {
            zones.push(DuelZone::GY);
        }
        if has(DuelZone::Banished) {
            zones.push(DuelZone::Banished);
        }
        if has(DuelZone::Field) || (has(DuelZone::SpellTrapZone) && has(DuelZone::MonsterZone)) {
            zones.push(DuelZone::Field);
        } else if has(DuelZone::SpellTrapZone) {
            zones.push(DuelZone::SpellTrapZone);
        } else if has(DuelZone::MonsterZone) {
            zones.push(DuelZone::MonsterZone);
        }

        if zones.is_empty()
            || (default_zones.is_empty()
                && zones
                    .iter()
                    .all(|z| matches!(z, DuelZone::Field | DuelZone::MonsterZone)))
        {
            let has_attached_obj_mod = default_zones.is_empty()
                && self.predicates.iter().any(|f| {
                    f.object.as_ref().is_some_and(|obj| {
                        let s = obj.span.start as usize;
                        let e = obj.span.end as usize;
                        let obj_slice = &tokens[s..e.min(tokens.len())];
                        obj_slice.windows(2).any(|w| {
                            !w[0].in_paren && w[0].is_word("attached") && w[1].is_word("to")
                        }) || (zones.is_empty()
                            && obj_slice
                                .iter()
                                .any(|t| !t.in_paren && t.is_any_word(&["material", "materials"]))
                            && !obj_slice.iter().any(|t| {
                                !t.in_paren
                                    && matches!(
                                        t.tok,
                                        Token::SubType(
                                            SubTypeToken::Fusion
                                                | SubTypeToken::Synchro
                                                | SubTypeToken::Link
                                                | SubTypeToken::Ritual
                                        )
                                    )
                            })
                            && f.obliques.iter().any(|obl| {
                                let os = obl.span.slice(tokens);
                                os.first()
                                    .is_some_and(|ft| !ft.in_paren && ft.is_word("from"))
                                    && !os
                                        .iter()
                                        .any(|t| !t.in_paren && matches!(t.tok, Token::Zone(_)))
                                    && os.iter().any(|t| {
                                        !t.in_paren
                                            && (t.tok == Token::SubType(SubTypeToken::Xyz)
                                                || t.is_any_word(&["it", "them", "that", "this"]))
                                    })
                            }))
                    })
                });
            if has_attached_obj_mod {
                vec![DuelZone::XyzMaterial]
            } else if !zones.is_empty() {
                zones
            } else {
                default_zones.to_vec()
            }
        } else {
            zones
        }
    }

    /// Excises subordinate modifiers (`subject.modifiers` and `object.modifiers` of kind
    /// `ParticipialPassive`, `ExclusionExcept`, and subordinate `RelativeClause`, plus
    /// delayed `but ...` timing clauses and `equal to ...` scalar damage comparisons)
    /// directly from this `ChunkedSubClause`'s constituents.
    pub fn top_level_action_tokens<'a>(
        &self,
        tokens: &'a [SpannedToken<'a>],
    ) -> Cow<'a, [SpannedToken<'a>]> {
        if tokens.is_empty() {
            return Cow::Borrowed(tokens);
        }
        let mut excluded_ranges: Vec<TokenRange> = Vec::new();

        let is_excisable_modifier = |m: &ModifierChunk| -> bool {
            match m.kind {
                ModifierKind::ExclusionExcept => true,
                ModifierKind::ParticipialPassive => {
                    // A participle immediately governed by a finite passive auxiliary (`"is sent"`,
                    // `"are destroyed"`, `"is also banished"`, e.g. `Sinful Spoils of Doom - Rciela`)
                    // is a coordinated finite passive predicate, never a post-nominal modifier.
                    let s = m.span.start as usize;
                    let preceded_by_passive_aux = (s >= 1
                        && !tokens[s - 1].in_paren
                        && tokens[s - 1].is_any_word(&["is", "are"]))
                        || (s >= 2
                            && !tokens[s - 2].in_paren
                            && tokens[s - 2].is_any_word(&["is", "are"])
                            && !tokens[s - 1].in_paren
                            && tokens[s - 1].is_word("also"));
                    !preceded_by_passive_aux
                }
                ModifierKind::RelativeClause => {
                    let s = m.span.start as usize;
                    let e = (m.span.end as usize).min(tokens.len());
                    let is_copular_locative_zone = s + 2 < e
                        && tokens[s].tok == Token::That
                        && tokens[s + 1].is_any_word(&["is", "are"])
                        && (tokens[s + 2].is_any_word(&["in", "on", "banished"])
                            || (s + 3 < e
                                && tokens[s + 2].is_any_word(&["face-up", "face-down"])
                                && tokens[s + 3].is_any_word(&["in", "on"])))
                        && tokens[s + 2..e]
                            .iter()
                            .any(|t| !t.in_paren && matches!(t.tok, Token::Zone(_)))
                        && !tokens[s + 2..e].iter().any(|t| {
                            !t.in_paren
                                && matches!(
                                    t.tok,
                                    Token::ActionVerb(v) if v != ActionVerbToken::Banish
                                )
                        });
                    !is_copular_locative_zone
                        && s < tokens.len()
                        && (is_subordinate_modifier_start(tokens, s)
                            || tokens[s].is_any_word(&["which", "who"]))
                }
                ModifierKind::Prepositional | ModifierKind::IncludingClause => false,
            }
        };

        // 1. Excise subordinate modifiers attached to the subject NP
        for m in &self.subject.modifiers {
            if is_excisable_modifier(m) {
                excluded_ranges.push(m.span);
            }
        }

        let has_damage_or_lp_before = |limit: usize| -> bool {
            tokens[..limit].iter().any(|t| {
                !t.in_paren && t.is_any_word(&["damage", "lp", "life", "inflict", "inflicts"])
            })
        };

        // 2. Excise subordinate modifiers on each frame's `inline_subject`, `ObjectChunk`, and scalar/delayed-`but` obliques
        for frame in &self.predicates {
            if let Some(inline_subj) = &frame.inline_subject {
                for m in &inline_subj.modifiers {
                    if is_excisable_modifier(m) {
                        excluded_ranges.push(m.span);
                    }
                }
            }
            if let Some(obj) = &frame.object {
                for m in &obj.modifiers {
                    if is_excisable_modifier(m) {
                        excluded_ranges.push(m.span);
                    }
                }
            }
            for obl in &frame.obliques {
                let s = obl.span.start as usize;
                if obl.role.is_scalar_or_comparison() {
                    if s < tokens.len()
                        && tokens[s].is_any_word(&["equal", "equals"])
                        && has_damage_or_lp_before(s)
                    {
                        excluded_ranges.push(obl.span);
                    }
                } else if obl.role.is_duration_or_timing()
                    && s > 1
                    && s < tokens.len()
                    && tokens[s].is_word("but")
                    && is_subordinate_modifier_start(tokens, s)
                {
                    excluded_ranges.push(obl.span);
                }
            }
        }

        if excluded_ranges.is_empty() {
            return Cow::Borrowed(tokens);
        }

        let mut out = Vec::with_capacity(tokens.len());
        for (i, &tok) in tokens.iter().enumerate() {
            if !excluded_ranges.iter().any(|r| r.contains(i)) {
                out.push(tok);
            }
        }
        Cow::Owned(out)
    }
}

/// Excises subordinate modifiers (`subject.modifiers` and `object.modifiers` of kind
/// `ParticipialPassive`, `ExclusionExcept`, and subordinate `RelativeClause`, plus
/// delayed `but ...` clauses and `equal to half ...` scalar damage comparisons)
/// while preserving main-clause action tokens.
pub fn top_level_action_tokens<'a>(tokens: &'a [SpannedToken<'a>]) -> Cow<'a, [SpannedToken<'a>]> {
    if tokens.is_empty() {
        return Cow::Borrowed(tokens);
    }
    let chunk = chunk_sub_clause(tokens);
    chunk.top_level_action_tokens(tokens)
}

// =============================================================================
// Stage 1: Leading Conditional & Framing Clauses
// =============================================================================

fn is_cond_starter_at(slice: &[SpannedToken<'_>]) -> bool {
    let Some(first) = slice.first() else {
        return false;
    };
    if first.in_paren {
        return false;
    }
    first.is_any_word(&["if", "when", "while", "whenever"])
        || (first.is_word("after")
            && slice
                .get(1)
                .is_some_and(|n| n.is_any_word(&["you", "this"])))
        || (first.is_word("each") && slice.get(1).is_some_and(|n| n.is_word("time")))
        || (first.is_word("as")
            && slice.get(1).is_some_and(|n| n.is_word("long"))
            && slice.get(2).is_some_and(|n| n.is_word("as")))
}

fn build_condition_chunk(
    tokens: &[SpannedToken<'_>],
    start: usize,
    end: usize,
    kind: ConditionChunkKind,
) -> ConditionChunk {
    let slice = &tokens[start..end.min(tokens.len())];
    let mentions_opponent = slice
        .iter()
        .any(|t| !t.in_paren && t.is_any_word(&["opponent", "opponent's"]));
    ConditionChunk {
        span: TokenRange::new(start, end),
        kind,
        mentions_opponent,
    }
}

/// Skips a leading comma-delimited trigger or state condition (`"If ..., "`, `"When ..., "`,
/// `"While ..., "`, `"Each time ..., "`, `"Whenever ..., "`, `"As long as ..., "`) without
/// running full predicate/oblique chunking.
pub fn skip_leading_condition_clause<'a>(tokens: &'a [SpannedToken<'a>]) -> &'a [SpannedToken<'a>] {
    if tokens.is_empty() {
        return tokens;
    }
    let mut cur = tokens;
    if is_cond_starter_at(cur) {
        for _ in 0..3 {
            if !is_cond_starter_at(cur) {
                break;
            }
            if let Some(after_comma) = scan_conditional_clause_end(cur, 0) {
                cur = &cur[after_comma..];
            } else {
                break;
            }
        }
        return cur;
    } else if let Some(first_comma) = tokens[..tokens.len().min(6)]
        .iter()
        .position(|t| !t.in_paren && t.tok == Token::Comma)
    {
        if is_cond_starter_at(&tokens[first_comma + 1..]) {
            if let Some(after_comma) = scan_conditional_clause_end(tokens, first_comma + 1) {
                cur = &tokens[after_comma..];
                for _ in 0..2 {
                    if !is_cond_starter_at(cur) {
                        break;
                    }
                    if let Some(next_after) = scan_conditional_clause_end(cur, 0) {
                        cur = &cur[next_after..];
                    } else {
                        break;
                    }
                }
                return cur;
            }
        }
    }
    tokens
}

/// Returns `true` when `tokens[idx]` (within `..frame_end`) begins a genuine trailing
/// subordinate conditional guard (`"... if you control ..."`, `"... while you control ..."`,
/// `"... when you have ..."`, `"... unless ..."`, `"... even if ..."`), excluding `"as if"`,
/// `"for a while"`, coordinated branches (`", or if ..."`, `", and when ..."`, `", or unless ..."`),
/// delayed `"when <ref> leave(s) the field"` triggers, and inline conditions followed by a
/// comma-delimited main action/oblique continuation (`"if ..., negate ..."`, `"if ..., from your Deck"`).
fn is_trailing_condition_guard_at(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    frame_end: usize,
) -> bool {
    if idx == 0 || idx >= frame_end {
        return false;
    }
    let t = &tokens[idx];
    if t.in_paren {
        return false;
    }
    let is_even_if = t.is_word("even")
        && tokens
            .get(idx + 1)
            .is_some_and(|n| !n.in_paren && n.is_word("if"));
    let is_when = t.is_word("when");
    let is_subordinator = t.is_any_word(&["if", "while", "when", "unless"]);
    if !is_even_if && !is_subordinator {
        return false;
    }
    let prev = &tokens[idx - 1];
    if !prev.in_paren
        && (prev.is_any_word(&["as", "a", "or", "and"])
            || (is_subordinator && prev.is_word("even")))
    {
        return false;
    }
    if prev.tok == Token::Comma
        && idx >= 2
        && !tokens[idx - 2].in_paren
        && tokens[idx - 2].is_any_word(&["or", "and"])
    {
        return false;
    }
    let tail_start = if is_even_if { idx + 2 } else { idx + 1 };
    let tail = &tokens[tail_start..frame_end];
    if is_when
        && tail.windows(3).any(|w| {
            !w[0].in_paren
                && !w[1].in_paren
                && !w[2].in_paren
                && w[0].is_any_word(&["leave", "leaves"])
                && w[1].is_word("the")
                && w[2].is_word("field")
        })
    {
        return false;
    }
    let has_closing_comma = tail.iter().any(|ct| !ct.in_paren && ct.tok == Token::Comma);
    !has_closing_comma
}

/// Strips a trailing subordinate conditional guard (`"... if you control ..."`,
/// `"... while you control ..."`, `"... when you have ..."`, `"... unless ..."`,
/// `"... even if ..."`) from an action-clause token slice, while preserving coordinated
/// disjunctive branches (`"..., or if ..., negate ..."`), delayed `"when it leaves the field"`
/// triggers, and inline conditions followed by another main clause.
pub fn strip_trailing_condition_clause<'a>(
    tokens: &'a [SpannedToken<'a>],
) -> &'a [SpannedToken<'a>] {
    let len = tokens.len();
    for i in 1..len {
        if is_trailing_condition_guard_at(tokens, i, len) {
            let cut = if tokens[i - 1].tok == Token::Comma {
                i - 1
            } else {
                i
            };
            return &tokens[..cut];
        }
    }
    tokens
}

fn scan_conditional_clause_end(tokens: &[SpannedToken<'_>], mut cur: usize) -> Option<usize> {
    let clause_start = cur;
    let mut prev_was_coord_verb = false;
    while let Some(rel_comma) = tokens[cur..]
        .iter()
        .position(|t| !t.in_paren && t.tok == Token::Comma)
    {
        let after_comma = cur + rel_comma + 1;
        if after_comma >= tokens.len() {
            break;
        }
        let next_tok = &tokens[after_comma];
        let is_hypothetical_would = tokens[clause_start..after_comma]
            .iter()
            .any(|t| !t.in_paren && t.is_word("would"));
        let has_later_comma = tokens[after_comma..]
            .iter()
            .any(|ct| !ct.in_paren && ct.tok == Token::Comma);
        if is_hypothetical_would && has_later_comma {
            if matches!(next_tok.tok, Token::Or | Token::And | Token::AndOr) {
                prev_was_coord_verb = tokens
                    .get(after_comma + 1)
                    .is_some_and(|t2| !t2.in_paren && matches!(t2.tok, Token::ActionVerb(_)));
                cur = after_comma + 1;
                continue;
            }
            if next_tok.is_word("to")
                && tokens.get(after_comma + 1).is_some_and(|t2| {
                    !t2.in_paren
                        && (matches!(t2.tok, Token::ActionVerb(_))
                            || t2.is_any_word(&["activate", "pay", "summon", "perform"]))
                })
            {
                prev_was_coord_verb = false;
                cur = after_comma + 1;
                continue;
            }
            if prev_was_coord_verb {
                if let Some(next_rel_comma) = tokens[after_comma..]
                    .iter()
                    .position(|ct| !ct.in_paren && ct.tok == Token::Comma)
                {
                    let between = &tokens[after_comma..after_comma + next_rel_comma];
                    let between_has_clause_verb = between.iter().any(|bt| {
                        !bt.in_paren
                            && (matches!(bt.tok, Token::ActionVerb(_))
                                || bt.is_any_word(&[
                                    "can", "cannot", "must", "is", "are", "was", "were", "has",
                                    "have", "gains", "gain", "loses", "lose", "becomes", "become",
                                    "takes", "take", "inflict", "inflicts", "skip", "end",
                                ]))
                    });
                    if !between_has_clause_verb {
                        prev_was_coord_verb = false;
                        cur = after_comma;
                        continue;
                    }
                }
            }
        }
        prev_was_coord_verb = false;
        if matches!(next_tok.tok, Token::Or | Token::And)
            && tokens.get(after_comma + 1).is_some_and(|t2| {
                t2.is_any_word(&["if", "when", "while", "whenever", "flipped", "a", "an"])
                    || matches!(t2.tok, Token::Quoted | Token::Number(_) | Token::UpToKw)
                    || (t2.is_word("monster")
                        && tokens
                            .get(after_comma + 2)
                            .is_some_and(|t3| t3.is_word("effect")))
            })
        {
            cur = after_comma + 1;
            continue;
        }
        if next_tok.tok == Token::That
            && tokens
                .get(after_comma + 1)
                .is_some_and(|t2| t2.is_any_word(&["includes", "include", "contains", "contain"]))
            && tokens[after_comma..]
                .iter()
                .any(|ct| !ct.in_paren && ct.tok == Token::Comma)
        {
            cur = after_comma + 1;
            continue;
        }
        if matches!(next_tok.tok, Token::Except | Token::Including)
            && tokens[after_comma..]
                .iter()
                .any(|ct| !ct.in_paren && ct.tok == Token::Comma)
        {
            cur = after_comma + 1;
            continue;
        }
        if next_tok.is_any_word(&["before", "at"])
            && tokens[after_comma..]
                .iter()
                .any(|ct| !ct.in_paren && ct.tok == Token::Comma)
        {
            cur = after_comma + 1;
            continue;
        }
        if next_tok.is_any_word(&["on", "in"])
            && tokens[after_comma..].iter().enumerate().any(|(r, ct)| {
                !ct.in_paren
                    && ct.tok == Token::Comma
                    && tokens.get(after_comma + r + 1).is_some_and(|nt| {
                        nt.is_any_word(&["you", "your", "that", "it", "they"])
                            || matches!(nt.tok, Token::ActionVerb(_))
                    })
            })
        {
            cur = after_comma + 1;
            continue;
        }
        return Some(after_comma);
    }
    None
}

fn parse_leading_conditions(tokens: &[SpannedToken<'_>]) -> (Vec<ConditionChunk>, u16, u16) {
    let mut chunks = Vec::new();
    let mut cur = 0usize;
    let mut post_conditional_start = 0u16;

    while cur < tokens.len() {
        let slice = &tokens[cur..];

        // 1. Check if `slice` starts with a conditional starter (`if`, `when`, `while`, `each time`, `whenever`, `as long as`)
        if is_cond_starter_at(slice) {
            if let Some(after_comma) = scan_conditional_clause_end(tokens, cur) {
                chunks.push(build_condition_chunk(
                    tokens,
                    cur,
                    after_comma,
                    ConditionChunkKind::Conditional,
                ));
                cur = after_comma;
                post_conditional_start = cur as u16;
                continue;
            }
            break;
        }

        // 2. Check for leading temporal/framing adverbial (`during ...`, `at ...`, `once ...`, `after ...`, `until ...`, `before ...`, `for each/every/the rest ...`)
        if slice.first().is_some_and(|t| {
            !t.in_paren
                && t.is_any_word(&["during", "at", "once", "for", "after", "until", "before"])
        }) {
            let is_timing_or_for_each = !slice[0].is_word("for")
                || slice
                    .get(1)
                    .is_some_and(|n| n.is_any_word(&["each", "every"]))
                || (slice.get(1).is_some_and(|n1| n1.is_word("the"))
                    && slice.get(2).is_some_and(|n2| n2.is_word("rest")))
                || (slice
                    .get(1)
                    .is_some_and(|n1| n1.is_any_word(&["that", "this"]))
                    && slice.get(2).is_some_and(|n2| n2.is_word("battle")));
            if is_timing_or_for_each {
                // Comma-less duration prefix (`"for the rest of this turn [after this card resolves] you cannot..."`
                // or `"until the end of [this | the next | your opponent's [next]] turn you cannot..."`):
                // terminate the framing chunk cleanly after `"turn"` / `"duel"` (plus optional `"after this card resolves"`)
                // instead of swallowing a main predicate up to a later comma.
                let unpunctuated_dur_end = if slice.len() > 6
                    && slice[1].is_word("the")
                    && slice[3].is_word("of")
                    && ((slice[0].is_word("for") && slice[2].is_word("rest"))
                        || (slice[0].is_word("until") && slice[2].is_word("end")))
                {
                    let scan_max = slice.len().min(10);
                    let mut found_end = None;
                    for ti in 4..scan_max {
                        if slice[ti].tok == Token::Comma {
                            break;
                        }
                        if slice[ti].is_any_word(&["turn", "duel"]) {
                            let mut end = ti + 1;
                            // Optional trailing `"after this card resolves"` without comma
                            if slice.get(end).is_some_and(|w| w.is_word("after"))
                                && slice.get(end + 1).is_some_and(|w| w.is_word("this"))
                                && slice
                                    .get(end + 2)
                                    .is_some_and(|w| w.is_any_word(&["card", "effect"]))
                                && slice.get(end + 3).is_some_and(|w| w.is_word("resolves"))
                            {
                                end += 4;
                            }
                            if slice.get(end).is_some_and(|w| w.tok != Token::Comma) {
                                found_end = Some(end);
                            }
                            break;
                        }
                    }
                    found_end
                } else {
                    None
                };
                if let Some(dur_end) = unpunctuated_dur_end {
                    chunks.push(build_condition_chunk(
                        tokens,
                        cur,
                        cur + dur_end,
                        ConditionChunkKind::Framing,
                    ));
                    cur += dur_end;
                    continue;
                }
                if let Some(comma_idx) = slice[..slice.len().min(16)]
                    .iter()
                    .position(|t| !t.in_paren && t.tok == Token::Comma)
                {
                    let has_main_prohibition_before_comma = slice[1..comma_idx].iter().any(|t| {
                        !t.in_paren && (t.is_word("cannot") || t.tok == Token::YouCanOnly)
                    });
                    let after_framing = cur + comma_idx + 1;
                    if !has_main_prohibition_before_comma && after_framing < tokens.len() {
                        chunks.push(build_condition_chunk(
                            tokens,
                            cur,
                            after_framing,
                            ConditionChunkKind::Framing,
                        ));
                        cur = after_framing;
                        continue;
                    }
                }
            }
        }

        // 3. Check for a short framing phrase (`<= 6` tokens) followed by a comma and a conditional starter
        if let Some(first_comma) = slice[..slice.len().min(6)]
            .iter()
            .position(|t| !t.in_paren && t.tok == Token::Comma)
        {
            if is_cond_starter_at(&slice[first_comma + 1..]) {
                if let Some(after_comma) =
                    scan_conditional_clause_end(tokens, cur + first_comma + 1)
                {
                    chunks.push(build_condition_chunk(
                        tokens,
                        cur,
                        cur + first_comma + 1,
                        ConditionChunkKind::Framing,
                    ));
                    chunks.push(build_condition_chunk(
                        tokens,
                        cur + first_comma + 1,
                        after_comma,
                        ConditionChunkKind::Conditional,
                    ));
                    cur = after_comma;
                    post_conditional_start = cur as u16;
                    continue;
                }
            }
        }

        break;
    }

    let main_start = cur as u16;
    (chunks, post_conditional_start, main_start)
}

// =============================================================================
// Stage 2: Subject NP & Post-Nominal Modifier Chunking
// =============================================================================

fn is_actor_verb_follower(tok: &SpannedToken<'_>) -> bool {
    matches!(tok.tok, Token::ActionVerb(_))
        || tok.is_any_word(&[
            "can",
            "cannot",
            "can't",
            "may",
            "must",
            "will",
            "also",
            "then",
            "immediately",
            "draws",
            "draw",
            "discards",
            "discard",
            "sends",
            "send",
            "banishes",
            "banish",
            "shuffles",
            "shuffle",
            "returns",
            "return",
            "adds",
            "add",
            "tributes",
            "tribute",
            "chooses",
            "choose",
            "selects",
            "select",
            "reveals",
            "reveal",
            "excavates",
            "excavate",
            "looks",
            "look",
            "gains",
            "gain",
            "loses",
            "lose",
            "takes",
            "take",
            "places",
            "place",
            "sets",
            "set",
            "special",
            "normal",
            "inflicts",
            "inflict",
            "applies",
            "apply",
            "activates",
            "activate",
            "declares",
            "declare",
            "destroys",
            "destroy",
        ])
}

fn is_player_only_verb_after_they(slice: &[SpannedToken<'_>], verb_idx: usize) -> bool {
    let Some(t) = slice.get(verb_idx) else {
        return false;
    };
    let check_tok = if t.is_any_word(&["can", "cannot", "can't", "must", "may", "also", "then"]) {
        let Some(nt) = slice.get(verb_idx + 1) else {
            return false;
        };
        nt
    } else {
        t
    };
    matches!(
        check_tok.tok,
        Token::ActionVerb(
            ActionVerbToken::Draw
                | ActionVerbToken::Discard
                | ActionVerbToken::Shuffle
                | ActionVerbToken::Add
                | ActionVerbToken::Tribute
                | ActionVerbToken::SpecialSummon
                | ActionVerbToken::NormalSummon
                | ActionVerbToken::ExtraSummon
                | ActionVerbToken::Excavate
                | ActionVerbToken::Reveal
                | ActionVerbToken::Declare
                | ActionVerbToken::Pay
                | ActionVerbToken::Set
        )
    ) || check_tok.is_any_word(&[
        "draw",
        "draws",
        "discard",
        "discards",
        "shuffle",
        "shuffles",
        "add",
        "adds",
        "tribute",
        "tributes",
        "choose",
        "chooses",
        "select",
        "selects",
        "reveal",
        "reveals",
        "excavate",
        "excavates",
        "look",
        "looks",
        "declare",
        "declares",
        "pay",
        "pays",
        "send",
        "sends",
    ])
}

/// Attempts to match a player subject NP starting at `slice[idx]` (where `base` is the offset of `slice` in `tokens`).
/// Returns `(actor, head_range, modifiers, verb_idx_in_slice)`.
fn match_player_subject_np_at(
    slice: &[SpannedToken<'_>],
    idx: usize,
    base: usize,
) -> Option<(ClauseActor, TokenRange, Vec<ModifierChunk>, usize)> {
    let t = slice.get(idx)?;
    if t.in_paren {
        return None;
    }
    if idx > 0 {
        let prev = &slice[idx - 1];
        if !prev.in_paren
            && prev.is_any_word(&[
                "to", "from", "of", "by", "with", "for", "against", "than", "as", "attack",
                "attacks", "damage", "inflict", "inflicts", "except", "in", "on", "into", "onto",
                "at",
            ])
        {
            return None;
        }
    }

    let mut is_they_subj = false;
    let (actor, head_end) = if t.is_word("you") {
        (ClauseActor::You, idx + 1)
    } else if t.is_word("they") {
        is_they_subj = true;
        (ClauseActor::Opponent, idx + 1)
    } else if t.is_word("players") {
        (ClauseActor::Both, idx + 1)
    } else {
        let n1 = slice.get(idx + 1).filter(|n| !n.in_paren)?;
        if t.is_any_word(&["each", "both", "either", "neither"])
            && n1.is_any_word(&["player", "players"])
        {
            (ClauseActor::Both, idx + 2)
        } else if (t.is_any_word(&["your", "the"]) && n1.is_word("opponent"))
            || (t.is_any_word(&["its", "their"]) && n1.is_any_word(&["owner", "controller"]))
            || (t.is_word("that") && n1.is_any_word(&["player", "owner", "controller"]))
        {
            (ClauseActor::Opponent, idx + 2)
        } else if t.is_word("that")
            && n1.is_any_word(&["card's", "monster's"])
            && slice
                .get(idx + 2)
                .is_some_and(|n2| !n2.in_paren && n2.is_any_word(&["owner", "controller"]))
        {
            (ClauseActor::Opponent, idx + 3)
        } else if t.is_any_word(&["any", "a"])
            && n1.is_word("player")
            && slice
                .get(idx + 2)
                .is_some_and(|n2| !n2.in_paren && n2.is_any_word(&["who", "that", "whose"]))
        {
            (ClauseActor::Both, idx + 2)
        } else if t.is_word("the")
            && n1.is_any_word(&["player", "owner", "controller"])
            && slice
                .get(idx + 2)
                .is_some_and(|n2| !n2.in_paren && n2.is_any_word(&["who", "that", "whose"]))
        {
            (ClauseActor::Opponent, idx + 2)
        } else {
            return None;
        }
    };

    let head_range = TokenRange::new(base + idx, base + head_end);
    let mut modifiers = Vec::new();
    let mut cur = head_end;

    while cur < slice.len() {
        let ct = &slice[cur];
        if ct.in_paren {
            cur += 1;
            continue;
        }
        if ct.is_word("with")
            && slice.get(cur + 1).is_some_and(|n1| n1.is_word("a"))
            && slice.get(cur + 2).is_some_and(|n2| n2.is_word("hand"))
        {
            modifiers.push(ModifierChunk {
                span: TokenRange::new(base + cur, base + cur + 3),
                kind: ModifierKind::Prepositional,
                controller: None,
                anaphora: AnaphoraKind::None,
            });
            cur += 3;
            continue;
        }
        if ct.is_any_word(&["who", "that", "whose"]) {
            let mod_start = cur;
            let is_whose = ct.is_word("whose");
            let mut rel = cur + 1;
            if is_whose {
                // Advance past the `whose <NP> <aux/copula> [participle]` predicate before looking for the main clause verb
                while rel < slice.len() {
                    let rt = &slice[rel];
                    if !rt.in_paren
                        && rt.is_any_word(&["is", "are", "was", "were", "has", "have", "had"])
                    {
                        rel += 1;
                        if rel < slice.len()
                            && !slice[rel].in_paren
                            && is_passive_participle_verb_token(&slice[rel])
                        {
                            rel += 1;
                        }
                        break;
                    }
                    rel += 1;
                }
            } else {
                if rel < slice.len()
                    && slice[rel].is_any_word(&[
                        "was", "were", "is", "are", "has", "have", "had", "did", "does", "can",
                        "could", "would", "special", "normal", "flip",
                    ])
                {
                    rel += 1;
                }
                if rel < slice.len() {
                    rel += 1;
                }
            }
            let limit = slice.len().min(rel + 12);
            for (k_off, tk) in slice[rel..limit].iter().enumerate() {
                if tk.in_paren {
                    continue;
                }
                if matches!(tk.tok, Token::Comma | Token::Semicolon | Token::Colon) {
                    break;
                }
                if is_actor_verb_follower(tk) {
                    let v_idx = rel + k_off;
                    let mod_anaphora = detect_anaphora_in_range(slice, mod_start, v_idx, &[]);
                    modifiers.push(ModifierChunk {
                        span: TokenRange::new(base + mod_start, base + v_idx),
                        kind: ModifierKind::RelativeClause,
                        controller: None,
                        anaphora: mod_anaphora,
                    });
                    return Some((actor, head_range, modifiers, v_idx));
                }
            }
            return None;
        }
        if ct.is_any_word(&[
            "randomly",
            "immediately",
            "also",
            "then",
            "first",
            "currently",
        ]) {
            cur += 1;
            continue;
        }
        break;
    }

    if is_they_subj && !is_player_only_verb_after_they(slice, cur) {
        return None;
    }

    if slice.get(cur).is_some_and(is_actor_verb_follower) {
        Some((actor, head_range, modifiers, cur))
    } else {
        None
    }
}

fn is_imperative_starter_at(slice: &[SpannedToken<'_>]) -> bool {
    let mut non_paren = slice.iter().enumerate().filter(|(_, t)| !t.in_paren);
    let Some((mut first_idx, mut first)) = non_paren.next() else {
        return false;
    };
    if first.is_any_word(&["randomly", "immediately", "also", "then", "first", "either"]) {
        let Some((next_idx, next_tok)) = non_paren.next() else {
            return false;
        };
        first_idx = next_idx;
        first = next_tok;
    }
    if first.tok == Token::HeadCategory(HeadCategory::Tribute) {
        return crate::lexer::is_active_tribute_verb_at(slice, first_idx);
    }
    if matches!(
        first.tok,
        Token::ActionVerb(vt)
            if vt != ActionVerbToken::Banish || !first.slice.eq_ignore_ascii_case("banished")
    ) {
        // Exclude passive participle at index 0 (`Special Summoned`, `Normal Summoned/Set`, `Destroyed`, etc.)
        if first.slice.ends_with("ed")
            || first.slice.ends_with("en")
            || crate::visualizer::is_passive_summon_noun(slice, first_idx)
        {
            return false;
        }
        // Exclude pre-nominal `Set` modifying a subject head noun (`Set cards on the field cannot...`, `Set Spells/Traps cannot...`)
        if first.tok == Token::ActionVerb(ActionVerbToken::Set)
            && slice.get(first_idx + 1).is_some_and(|n| {
                matches!(n.tok, Token::HeadCategory(_) | Token::SubType(_))
                    || n.is_any_word(&[
                        "monster", "monsters", "card", "cards", "spell", "spells", "trap", "traps",
                    ])
            })
            && (first_idx + 2..slice.len()).any(|k| is_nominal_subject_predicate_starter(slice, k))
        {
            return false;
        }
        return true;
    }
    first.is_any_word(&[
        "change",
        "switch",
        "flip",
        "take",
        "give",
        "make",
        "increase",
        "decrease",
        "reduce",
        "double",
        "halve",
        "gain",
        "lose",
        "recover",
        "remove",
        "distribute",
        "transfer",
        "put",
        "look",
        "choose",
        "select",
        "apply",
        "copy",
        "replace",
        "treat",
        "substitute",
        "use",
        "move",
        "skip",
        "end",
        "win",
        "proceed",
        "perform",
        "conduct",
        "activate",
        "equip",
        "unequip",
        "toss",
        "roll",
    ])
}

fn is_predicate_starter_token(slice: &[SpannedToken<'_>], idx: usize) -> bool {
    if idx == 0 || idx >= slice.len() {
        return false;
    }
    let t = &slice[idx];
    if t.in_paren {
        return false;
    }
    if slice[idx - 1].is_word("you")
        || (slice[idx - 1].is_word("they") && (idx > 1 || !t.is_any_word(&["cannot", "can't"])))
    {
        return false;
    }
    if t.is_any_word(&["cannot", "can't", "must", "can", "may"]) {
        return true;
    }
    if t.is_any_word(&["is", "are", "was", "were", "has", "have", "had"]) {
        return true;
    }
    if t.is_any_word(&[
        "gains", "gain", "loses", "lose", "becomes", "become", "returns", "leaves", "remains",
        "remain", "attacks", "takes",
    ]) && !slice[idx - 1].is_any_word(&[
        "opponent",
        "player",
        "owner",
        "controller",
        "can",
        "cannot",
        "can't",
        "must",
        "may",
    ]) && !(slice[idx - 1].is_word("to")
        && (idx < 2
            || !slice[idx - 2].is_any_word(&[
                "points",
                "pointed",
                "next",
                "adjacent",
                "attached",
                "equipped",
                "relocated",
            ])))
    {
        return true;
    }
    false
}

fn is_nominal_subject_predicate_starter(slice: &[SpannedToken<'_>], idx: usize) -> bool {
    if !is_predicate_starter_token(slice, idx) {
        return false;
    }
    if slice[..idx]
        .iter()
        .any(|pt| !pt.in_paren && pt.is_any_word(&["but", "unless", "until", "so"]))
    {
        return false;
    }

    // Check if inside an unclosed `that` / `which` / `who` / `whose` / `where` relative clause
    let last_comma = slice[..idx]
        .iter()
        .rposition(|pt| !pt.in_paren && pt.tok == Token::Comma)
        .map(|p| p + 1)
        .unwrap_or(0);

    let mut rel_start: Option<usize> = None;
    for p in (last_comma..idx).rev() {
        let pt = &slice[p];
        if pt.in_paren {
            continue;
        }
        if pt.is_any_word(&["which", "who", "whose", "where"])
            || (pt.tok == Token::That && !matches_demonstrative_np_at(slice, p, slice.len()))
        {
            rel_start = Some(p);
            break;
        }
    }

    if let Some(rp) = rel_start {
        let is_whose = slice[rp].is_word("whose");
        // Check if the relative clause has already completed its internal finite/modal verb before `idx`
        let rel_has_prior_verb = ((rp + 1)..idx).any(|k| {
            if slice[k].in_paren {
                return false;
            }
            if is_predicate_starter_token(slice, k) {
                // If `slice[k]` is an auxiliary (`has`, `have`, `had`, `can`, `must`, `may`) immediately preceding `slice[idx]` (`been`, `be`, etc.),
                // treat `k..=idx` as the same verb complex rather than two separate verbs.
                if k + 1 == idx
                    && slice[k].is_any_word(&[
                        "has", "have", "had", "can", "cannot", "can't", "must", "may",
                    ])
                    && slice[idx].is_any_word(&["been", "be", "have"])
                {
                    return false;
                }
                return true;
            }
            !is_whose
                && slice[k].is_any_word(&[
                    "controls",
                    "controlled",
                    "points",
                    "pointed",
                    "summoned",
                    "sent",
                    "destroyed",
                    "banished",
                    "activated",
                    "equipped",
                    "used",
                    "targeted",
                    "flipped",
                    "changed",
                    "battled",
                    "battles",
                    "attacked",
                    "inflicted",
                    "drew",
                    "drawn",
                ])
        });

        if !rel_has_prior_verb {
            return false;
        }
        // Suppress a second coordinated verb inside the same relative clause (`"whose original Type is Beast-Warrior and has this card as material"`)
        if matches!(slice[idx - 1].tok, Token::And | Token::Or | Token::AndOr) {
            return false;
        }
    }

    true
}

/// Parses `SubjectChunk` starting at `main_start` in `tokens`.
/// Returns `(SubjectChunk, pred_start_in_tokens, has_causative_make_opponent)`.
fn parse_subject_chunk(
    tokens: &[SpannedToken<'_>],
    main_start: usize,
    clause_mentions_opponent: bool,
) -> (SubjectChunk, usize, bool) {
    if main_start >= tokens.len() {
        return (SubjectChunk::default(), main_start, false);
    }
    let slice = &tokens[main_start..];

    // 1. Check causative `"make your opponent"` / `"make each player"` / `"make both players"`
    for idx in 0..slice.len().saturating_sub(2) {
        let t = &slice[idx];
        if t.in_paren || !t.is_any_word(&["make", "makes"]) {
            continue;
        }
        let n1 = &slice[idx + 1];
        let n2 = &slice[idx + 2];
        if n1.is_word("your") && n2.is_word("opponent") {
            let subj = SubjectChunk {
                actor: ClauseActor::Opponent,
                head_span: Some(TokenRange::new(main_start + idx + 1, main_start + idx + 3)),
                modifiers: Vec::new(),
                is_explicit_player: true,
                is_passive_or_nominal_subject: false,
                anaphora: AnaphoraKind::None,
                relative_controller: None,
            };
            return (subj, main_start, true);
        }
        if (n1.is_word("each") && n2.is_word("player"))
            || (n1.is_word("both") && n2.is_word("players"))
        {
            let subj = SubjectChunk {
                actor: ClauseActor::Both,
                head_span: Some(TokenRange::new(main_start + idx + 1, main_start + idx + 3)),
                modifiers: Vec::new(),
                is_explicit_player: true,
                is_passive_or_nominal_subject: false,
                anaphora: AnaphoraKind::None,
                relative_controller: None,
            };
            return (subj, main_start, false);
        }
    }

    // 2. Scan for explicit player subject NP before the main verb in `slice[..12]`
    let scan_limit = slice.len().min(12);
    for idx in 0..scan_limit {
        let t = &slice[idx];
        if t.in_paren {
            continue;
        }
        if t.tok == Token::Except || t.is_any_word(&["but", "unless", "until", "so"]) {
            break;
        }
        if idx > 0
            && t.is_any_word(&["gain", "gains", "lose", "loses", "become", "becomes"])
            && is_nominal_subject_predicate_starter(slice, idx)
        {
            break;
        }
        if let Some((actor, head_range, modifiers, verb_rel_idx)) =
            match_player_subject_np_at(slice, idx, main_start)
        {
            let subj = SubjectChunk {
                actor,
                head_span: Some(head_range),
                modifiers,
                is_explicit_player: true,
                is_passive_or_nominal_subject: false,
                anaphora: AnaphoraKind::None,
                relative_controller: None,
            };
            return (subj, main_start + verb_rel_idx, false);
        }
        if (matches!(t.tok, Token::ActionVerb(_))
            || t.tok == Token::HeadCategory(HeadCategory::Tribute))
            && idx == 0
            && is_imperative_starter_at(slice)
        {
            break;
        }
    }

    // 3. Check for non-player nominal/passive subject NP (e.g. "Monsters changed to face-down Defense Position by this effect cannot change...")
    let starts_with_modal_or_aux = slice.iter().find(|t| !t.in_paren).is_some_and(|ft| {
        ft.tok == Token::YouCanOnly
            || ft.is_any_word(&[
                "cannot", "can't", "must", "can", "may", "is", "are", "was", "were", "has", "have",
                "had", "do", "does", "did", "will", "would",
            ])
    });
    if !starts_with_modal_or_aux && !is_imperative_starter_at(slice) {
        if let Some(pred_rel_idx) =
            (1..slice.len()).find(|&idx| is_nominal_subject_predicate_starter(slice, idx))
        {
            let subj_end = main_start + pred_rel_idx;
            let subj =
                build_nominal_subject_chunk(tokens, main_start, subj_end, clause_mentions_opponent);
            return (subj, subj_end, false);
        }
    }

    (SubjectChunk::default(), main_start, false)
}

fn is_post_nominal_subject_modifier_start(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    seen_head_noun: bool,
) -> bool {
    if !seen_head_noun || idx >= tokens.len() {
        return false;
    }
    let t = &tokens[idx];
    if t.in_paren {
        return false;
    }
    if matches!(
        t.tok,
        Token::Except | Token::With | Token::That | Token::Including
    ) || t.is_any_word(&[
        "which",
        "who",
        "whose",
        "where",
        "in",
        "on",
        "from",
        "of",
        "by",
        "changed",
        "flipped",
        "sent",
        "banished",
        "destroyed",
        "placed",
        "equipped",
        "targeted",
        "created",
        "affected",
        "unaffected",
        "summoned",
    ]) {
        return true;
    }
    if matches!(
        t.tok,
        Token::ActionVerb(
            ActionVerbToken::SpecialSummon
                | ActionVerbToken::NormalSummon
                | ActionVerbToken::ExtraSummon
                | ActionVerbToken::Banish
        )
    ) && (crate::query::contains_ignore_ascii_case(t.slice, "summoned")
        || crate::query::contains_ignore_ascii_case(t.slice, "banished")
        || crate::query::contains_ignore_ascii_case(t.slice, "removed"))
    {
        return true;
    }
    if match_contact_relative_clause(tokens, idx, tokens.len(), ClauseActor::You, false).is_some() {
        return true;
    }
    false
}

fn build_nominal_subject_chunk(
    tokens: &[SpannedToken<'_>],
    start: usize,
    end: usize,
    clause_mentions_opponent: bool,
) -> SubjectChunk {
    let mut head_end = end;
    let mut seen_head_noun = false;

    for idx in start..end {
        let t = &tokens[idx];
        if t.in_paren {
            continue;
        }
        if is_post_nominal_subject_modifier_start(tokens, idx, seen_head_noun) {
            head_end = idx;
            break;
        }
        if matches!(
            t.tok,
            Token::HeadCategory(_) | Token::StatKw(_) | Token::LevelRankLinkKw(_) | Token::Quoted
        ) || t.is_any_word(&[
            "monster", "monsters", "card", "cards", "spell", "spells", "trap", "traps", "token",
            "tokens", "effect", "effects", "it", "they", "both", "neither",
        ]) {
            seen_head_noun = true;
        }
    }

    let head_span = Some(TokenRange::new(start, head_end));
    let mut modifiers = Vec::new();
    let mut relative_controller = None;

    if head_end < end {
        let mut cur = head_end;
        while cur < end {
            if tokens[cur].in_paren || tokens[cur].tok == Token::Comma {
                cur += 1;
                continue;
            }
            if let Some((rel_end, ctrl)) = match_contact_relative_clause(
                tokens,
                cur,
                end,
                ClauseActor::You,
                clause_mentions_opponent,
            ) {
                if relative_controller.is_none() {
                    relative_controller = ctrl;
                }
                modifiers.push(ModifierChunk {
                    span: TokenRange::new(cur, rel_end),
                    kind: ModifierKind::RelativeClause,
                    controller: ctrl,
                    anaphora: detect_anaphora_in_range(tokens, cur, rel_end, &[]),
                });
                cur = rel_end;
                continue;
            }

            let kind = classify_modifier_kind_at(tokens, cur);
            let mut mod_end = cur + 1;
            while mod_end < end {
                if !tokens[mod_end].in_paren
                    && (tokens[mod_end].tok == Token::Comma
                        || match_contact_relative_clause(
                            tokens,
                            mod_end,
                            end,
                            ClauseActor::You,
                            clause_mentions_opponent,
                        )
                        .is_some()
                        || (kind != ModifierKind::RelativeClause
                            && ((tokens[mod_end].tok == Token::That
                                && !matches_demonstrative_np_at(tokens, mod_end, end))
                                || tokens[mod_end]
                                    .is_any_word(&["which", "who", "whose", "where"]))))
                {
                    break;
                }
                mod_end += 1;
            }
            let ctrl = resolve_modifier_controller_signals(
                tokens,
                cur,
                mod_end,
                kind,
                ClauseActor::You,
                clause_mentions_opponent,
                true,
            );
            let is_subordinate = matches!(kind, ModifierKind::ParticipialPassive)
                || (kind == ModifierKind::RelativeClause
                    && (tokens[cur].tok == Token::That
                        || tokens[cur].is_any_word(&["whose", "where", "which", "who"])));
            if relative_controller.is_none()
                && !is_subordinate
                && !matches!(
                    kind,
                    ModifierKind::ExclusionExcept | ModifierKind::IncludingClause
                )
            {
                relative_controller = ctrl;
            }
            let mod_anaphora = detect_anaphora_in_range(tokens, cur, mod_end, &[]);
            modifiers.push(ModifierChunk {
                span: TokenRange::new(cur, mod_end),
                kind,
                controller: ctrl,
                anaphora: mod_anaphora,
            });
            cur = mod_end;
        }
    }

    let head_anaphora = detect_anaphora_in_range(tokens, start, head_end, &[]);
    let anaphora = if head_anaphora.is_anaphoric() {
        head_anaphora
    } else {
        modifiers
            .iter()
            .filter(|m| {
                !matches!(
                    m.kind,
                    ModifierKind::ExclusionExcept | ModifierKind::IncludingClause
                ) && !is_comparative_property_modifier(tokens, m)
            })
            .find_map(|m| m.anaphora.is_anaphoric().then_some(m.anaphora))
            .unwrap_or(AnaphoraKind::None)
    };

    if relative_controller.is_none() {
        let head_sig = scan_phrase_controller_signals(
            tokens,
            start,
            head_end,
            &[],
            ClauseActor::You,
            clause_mentions_opponent,
            false,
        );
        let c = head_sig.resolve(true);
        if c.is_specified() {
            relative_controller = Some(c);
        } else {
            relative_controller = modifiers
                .iter()
                .filter(|m| {
                    !matches!(
                        m.kind,
                        ModifierKind::ExclusionExcept | ModifierKind::IncludingClause
                    )
                })
                .find_map(|m| m.controller);
        }
    }

    SubjectChunk {
        actor: ClauseActor::You,
        head_span,
        modifiers,
        is_explicit_player: false,
        is_passive_or_nominal_subject: true,
        anaphora,
        relative_controller,
    }
}

fn classify_modifier_kind_at(tokens: &[SpannedToken<'_>], idx: usize) -> ModifierKind {
    let t = &tokens[idx];
    if t.tok == Token::Except {
        ModifierKind::ExclusionExcept
    } else if t.tok == Token::Including {
        ModifierKind::IncludingClause
    } else if t.tok == Token::That || t.is_any_word(&["which", "who", "whose", "where"]) {
        ModifierKind::RelativeClause
    } else if t.is_any_word(&[
        "changed",
        "flipped",
        "sent",
        "banished",
        "destroyed",
        "placed",
        "equipped",
        "targeted",
        "created",
        "affected",
        "unaffected",
        "summoned",
    ]) || matches!(
        t.tok,
        Token::ActionVerb(
            ActionVerbToken::SpecialSummon
                | ActionVerbToken::NormalSummon
                | ActionVerbToken::ExtraSummon
                | ActionVerbToken::Banish
        )
    ) {
        ModifierKind::ParticipialPassive
    } else {
        ModifierKind::Prepositional
    }
}

// =============================================================================
// Stage 3: Segmenting Predicate Frames
// =============================================================================

fn is_infinitive_purpose_start_at(tokens: &[SpannedToken<'_>], idx: usize, limit: usize) -> bool {
    if idx == 0 || idx + 1 >= limit.min(tokens.len()) {
        return false;
    }
    let t = &tokens[idx];
    if t.in_paren || !t.is_word("to") {
        return false;
    }
    let prev = &tokens[idx - 1];
    if prev.tok == Token::UpToKw
        || prev.is_any_word(&[
            "up",
            "equal",
            "equals",
            "according",
            "prior",
            "due",
            "next",
            "adjacent",
            "points",
            "pointed",
            "attached",
            "equipped",
            "relocated",
            "addition",
            "response",
            "able",
            "unable",
            "compared",
            "immune",
            "unaffected",
            "have",
            "has",
            "had",
            "used",
            "going",
            "about",
        ])
    {
        return false;
    }
    let next = &tokens[idx + 1];
    if next.in_paren {
        return false;
    }
    if next.tok == Token::HeadCategory(HeadCategory::Tribute) && next.is_word("tribute") {
        return true;
    }
    if matches!(next.tok, Token::ActionVerb(vt) if vt != ActionVerbToken::Set)
        && !crate::visualizer::is_passive_summon_noun(tokens, idx + 1)
        && !next.slice.ends_with("ed")
        && !next.slice.ends_with("ing")
        && !next.slice.ends_with('s')
    {
        return true;
    }
    next.is_any_word(&[
        "activate", "summon", "destroy", "banish", "send", "add", "draw", "shuffle", "return",
        "target", "negate", "equip", "attach", "detach", "discard", "pay", "make", "change",
        "increase", "decrease", "reduce", "double", "halve", "gain", "lose", "inflict", "take",
        "prevent", "declare", "reveal", "excavate", "look", "place", "put", "move", "switch",
        "give", "choose", "select", "apply", "copy", "treat",
    ])
}

fn has_arg_in_range(tokens: &[SpannedToken<'_>], start: usize, end: usize) -> bool {
    (start..end.min(tokens.len())).any(|k| {
        !tokens[k].in_paren
            && (matches!(
                tokens[k].tok,
                Token::HeadCategory(_) | Token::Zone(_) | Token::Number(_) | Token::Quoted
            ) || tokens[k].is_any_word(&[
                "it", "its", "them", "their", "this", "that", "those", "lp", "effect", "effects",
            ]))
    })
}

/// Finds the end index (in `tokens`) of the first verb's argument span in `pos..raw_end` before
/// an inline condition (`if`, `when`, `while`, `unless`, `so`), an infinitive purpose clause
/// (`to <ActionVerb>`), or a coordinated clause with its own player or nominal subject.
fn find_first_frame_boundary(tokens: &[SpannedToken<'_>], pos: usize, raw_end: usize) -> usize {
    if pos + 1 >= raw_end {
        return raw_end;
    }
    for idx in (pos + 1)..raw_end {
        let t = &tokens[idx];
        if t.in_paren {
            continue;
        }
        if t.is_word("but")
            && tokens[idx - 1].tok == Token::Comma
            && !tokens.get(idx + 1).is_some_and(|n| {
                !n.in_paren
                    && n.is_any_word(&["a", "an", "different", "with", "whose", "not", "only"])
            })
        {
            return idx - 1;
        }
        if t.is_any_word(&["if", "when", "while", "unless", "so"])
            && !tokens[idx - 1].is_any_word(&["even", "and"])
        {
            let mut end = idx;
            while end > pos + 1
                && !tokens[end - 1].in_paren
                && (tokens[end - 1].tok == Token::Comma
                    || matches!(tokens[end - 1].tok, Token::Or | Token::And | Token::AndOr))
            {
                end -= 1;
            }
            return end;
        }
        // Infinitive purpose clause (`"Tribute 1 monster to target 1 monster..."`, `"choose 1 card from it to shuffle into the Deck"`)
        if is_infinitive_purpose_start_at(tokens, idx, tokens.len())
            && has_arg_in_range(tokens, pos + 1, idx)
            && !tokens[pos..idx].iter().any(|pt| {
                !pt.in_paren
                    && (pt.tok == Token::Except
                        || pt.is_any_word(&[
                            "but", "unless", "until", "cannot", "can't", "without", "instead",
                        ]))
            })
        {
            let mut end = idx;
            if end > pos + 1 && !tokens[end - 1].in_paren && tokens[end - 1].tok == Token::Comma {
                end -= 1;
            }
            return end;
        }
        if let Some((prev_end, _, _, _)) = is_coordinated_verb_frame_start(tokens, pos, idx) {
            return prev_end.min(raw_end);
        }
        if matches!(t.tok, Token::Or | Token::And | Token::AndOr) {
            if let Some(nt) = tokens.get(idx + 1) {
                if !nt.in_paren
                    && (nt.is_any_word(&["you", "each", "both", "neither"])
                        || (nt.is_word("your")
                            && tokens
                                .get(idx + 2)
                                .is_some_and(|n2| n2.is_any_word(&["opponent", "opponent's"]))))
                {
                    let mut end = idx;
                    if end > pos + 1
                        && !tokens[end - 1].in_paren
                        && tokens[end - 1].tok == Token::Comma
                    {
                        end -= 1;
                    }
                    return end;
                }
            }
        }
    }
    raw_end
}

fn is_coordinated_verb_frame_start(
    tokens: &[SpannedToken<'_>],
    frame_start: usize,
    idx: usize,
) -> Option<(usize, bool, Option<ConditionChunk>, Option<ClauseActor>)> {
    if idx <= frame_start + 1 || idx >= tokens.len() {
        return None;
    }
    let t = &tokens[idx];
    if t.in_paren {
        return None;
    }

    // Infinitive purpose clause (`"Tribute 1 monster to target 1 monster..."`, `"choose 1 card from it to shuffle into the Deck"`)
    if is_infinitive_purpose_start_at(tokens, idx, tokens.len())
        && has_arg_in_range(tokens, frame_start + 1, idx)
        && !tokens[frame_start..idx].iter().any(|pt| {
            !pt.in_paren
                && (pt.tok == Token::Except
                    || pt.is_any_word(&[
                        "but", "unless", "until", "cannot", "can't", "without", "instead",
                    ]))
        })
    {
        let mut prev_end = idx;
        if prev_end > frame_start + 1
            && !tokens[prev_end - 1].in_paren
            && tokens[prev_end - 1].tok == Token::Comma
        {
            prev_end -= 1;
        }
        return Some((prev_end, false, None, None));
    }

    // Must be at a coordinating conjunction (`or`, `and`, `and/or`, `otherwise`, `Conjunction`)
    if !matches!(
        t.tok,
        Token::Or | Token::And | Token::AndOr | Token::Conjunction(_)
    ) && !t.is_word("otherwise")
    {
        return None;
    }

    let is_disjunctive = matches!(t.tok, Token::Or | Token::AndOr) || t.is_word("otherwise");
    let mut prev_end = idx;
    if prev_end > frame_start + 1
        && !tokens[prev_end - 1].in_paren
        && tokens[prev_end - 1].tok == Token::Comma
    {
        prev_end -= 1;
    }

    let mut cur = idx + 1;
    // Skip optional comma after `or` / `and` (e.g. `, or, if you have 3 or more Spells in your GY, ...`)
    if cur < tokens.len() && !tokens[cur].in_paren && tokens[cur].tok == Token::Comma {
        cur += 1;
    }
    if cur >= tokens.len() {
        return None;
    }

    // Case 1: Inline conditional (`if`, `when`, `while`) followed by a comma and a clause
    if !tokens[cur].in_paren && tokens[cur].is_any_word(&["if", "when", "while"]) {
        if let Some(rel_comma) = tokens[cur..]
            .iter()
            .position(|ct| !ct.in_paren && ct.tok == Token::Comma)
        {
            let cond_end = cur + rel_comma;
            let after_cond = cond_end + 1;
            if after_cond < tokens.len() {
                let inline_cond =
                    build_condition_chunk(tokens, cur, cond_end, ConditionChunkKind::Conditional);
                let mut actor_override = None;
                if let Some((act, _, _, _)) =
                    match_player_subject_np_at(&tokens[after_cond..], 0, after_cond)
                {
                    actor_override = Some(act);
                }
                return Some((prev_end, is_disjunctive, Some(inline_cond), actor_override));
            }
        }
    }

    // Case 2: Coordinated new player subject + verb (`", or your opponent can Special Summon..."`, `", and you shuffle..."`)
    if let Some((act, _, _, _)) = match_player_subject_np_at(&tokens[cur..], 0, cur) {
        return Some((prev_end, is_disjunctive, None, Some(act)));
    }

    let first_has_arg = has_arg_in_range(tokens, frame_start + 1, prev_end);
    let preceded_by_comma = idx > frame_start && tokens[idx - 1].tok == Token::Comma;
    let is_uncommad_and = !preceded_by_comma && t.tok == Token::And;

    // Case 3: Coordinated clause introducing a new nominal subject + finite/modal predicate after `, and` / `, also`
    // (or an uncomma'd `and <bounded nominal subject NP> <finite/modal predicate>`, e.g.
    //  `"this card gains 100 ATK/DEF and monsters your opponent controls lose 100 ATK/DEF"`,
    //  `", and monsters your opponent controls lose 500 ATK"`,
    //  `", also cards in your Pendulum Zones cannot be destroyed"`).
    if first_has_arg
        && (preceded_by_comma || matches!(t.tok, Token::Conjunction(_)) || is_uncommad_and)
    {
        let rest = &tokens[cur..];
        let starts_with_prep_or_rel = rest.first().is_some_and(|ft| {
            matches!(
                ft.tok,
                Token::Except | Token::Including | Token::With | Token::Using
            ) || (ft.tok == Token::That && !matches_demonstrative_np_at(rest, 0, rest.len()))
                || ft.is_any_word(&[
                    "from", "to", "into", "onto", "in", "on", "by", "as", "for", "of", "until",
                    "unless", "during", "which", "who", "whose", "where", "equal", "equals", "up",
                ])
        });
        if !starts_with_prep_or_rel && !is_imperative_starter_at(rest) {
            if let Some(pred_rel) =
                (1..rest.len()).find(|&ri| is_nominal_subject_predicate_starter(rest, ri))
            {
                let or_crosses_clause_conj = t.tok == Token::Or
                    && (1..pred_rel).any(|k| {
                        !rest[k].in_paren
                            && (matches!(rest[k].tok, Token::Conjunction(_))
                                || (rest[k - 1].tok == Token::Comma && rest[k].tok == Token::And))
                    });
                let subj_slice = &rest[..pred_rel];
                let uncommad_and_bounded = !is_uncommad_and
                    || (!rest[pred_rel].is_any_word(&["has", "have", "had"])
                        && pred_rel + 1 < rest.len()
                        && !rest[pred_rel + 1].in_paren
                        && rest[pred_rel + 1].tok != Token::Comma
                        && !subj_slice.iter().enumerate().any(|(si, st)| {
                            !st.in_paren
                                && (matches!(
                                    st.tok,
                                    Token::Comma
                                        | Token::Conjunction(_)
                                        | Token::And
                                        | Token::Or
                                        | Token::AndOr
                                ) || st.is_any_word(&[
                                    "if",
                                    "when",
                                    "while",
                                    "unless",
                                    "until",
                                    "but",
                                    "so",
                                    "then",
                                    "also",
                                    "otherwise",
                                ]) || (matches!(st.tok, Token::ActionVerb(_))
                                    && !is_passive_participle_verb_token(st)
                                    && !crate::visualizer::is_passive_summon_noun(subj_slice, si)
                                    && !st.slice.ends_with("ing")
                                    && !st.is_any_word(&["control", "controls", "controlled"])))
                        }));
                let subj_has_head = subj_slice.iter().enumerate().any(|(si, st)| {
                    !st.in_paren
                        && (matches!(st.tok, Token::HeadCategory(_) | Token::Quoted)
                            || st.is_any_word(&[
                                "monster", "monsters", "card", "cards", "spell", "spells", "trap",
                                "traps", "token", "tokens", "effect", "effects", "it", "they",
                            ])
                            || (st.is_any_word(&["monster's", "card's", "target's"])
                                && subj_slice
                                    .get(si + 1)
                                    .is_some_and(|nt| !nt.in_paren && nt.is_word("name"))))
                });
                if !or_crosses_clause_conj && uncommad_and_bounded && subj_has_head {
                    return Some((prev_end, is_disjunctive, None, None));
                }
            }
        }
    }

    // Case 4: Coordinated second imperative action verb after the first verb has already taken an argument
    // (e.g. `"Take 1 monster from your Deck, and either add it to your hand or send it to the GY"`,
    //  `"Add 1 monster from your Deck to your hand, or Special Summon it"`)
    let mut v_cand = cur;
    if v_cand < tokens.len()
        && !tokens[v_cand].in_paren
        && tokens[v_cand].is_any_word(&["either", "also", "then", "immediately", "randomly"])
    {
        v_cand += 1;
    }
    if v_cand < tokens.len() && !tokens[v_cand].in_paren {
        let vt = &tokens[v_cand];
        // Exclude pre-nominal `"Set"` followed immediately by a head noun (`"Destroy all face-up monsters and Set monsters on the field"`)
        // or participial zone-state `"Set on/in ..."` (`"from your hand or Set on your field to the GY"`).
        let is_prenominal_set = (vt.tok == Token::ActionVerb(ActionVerbToken::Set)
            || vt.is_word("set"))
            && tokens.get(v_cand + 1).is_some_and(|n| {
                !n.in_paren
                    && (matches!(n.tok, Token::HeadCategory(_) | Token::SubType(_))
                        || n.is_any_word(&[
                            "monster", "monsters", "card", "cards", "spell", "spells", "trap",
                            "traps", "on", "in",
                        ]))
            });

        let is_coord_action_verb = !is_prenominal_set
            && ((matches!(
                vt.tok,
                Token::ActionVerb(
                    ActionVerbToken::Add
                        | ActionVerbToken::Send
                        | ActionVerbToken::SpecialSummon
                        | ActionVerbToken::NormalSummon
                        | ActionVerbToken::ExtraSummon
                        | ActionVerbToken::Destroy
                        | ActionVerbToken::Banish
                        | ActionVerbToken::Return
                        | ActionVerbToken::Shuffle
                        | ActionVerbToken::Place
                        | ActionVerbToken::Set
                        | ActionVerbToken::Discard
                        | ActionVerbToken::Draw
                        | ActionVerbToken::Attach
                        | ActionVerbToken::Detach
                        | ActionVerbToken::Negate
                        | ActionVerbToken::Inflict
                        | ActionVerbToken::ChangeStat
                        | ActionVerbToken::Target
                        | ActionVerbToken::Tribute
                        | ActionVerbToken::Reveal
                        | ActionVerbToken::Excavate
                        | ActionVerbToken::Declare
                        | ActionVerbToken::Pay
                )
            ) && !crate::visualizer::is_passive_summon_noun(tokens, v_cand)
                && !vt.slice.ends_with("ed")
                && !vt.slice.eq_ignore_ascii_case("drew")
                && !vt.slice.ends_with("ing"))
                || (vt.tok == Token::HeadCategory(HeadCategory::Tribute)
                    && crate::lexer::is_active_tribute_verb_at(tokens, v_cand))
                || vt.is_any_word(&[
                    "change", "switch", "flip", "equip", "unequip", "look", "choose", "select",
                    "apply", "copy", "move",
                ])
                || (vt.is_any_word(&["take", "give"])
                    && tokens
                        .get(v_cand + 1)
                        .is_some_and(|n| !n.in_paren && n.is_word("control"))));

        // Also ensure we are not inside a relative clause (`that ...`, `whose ...`) unless preceded by a comma
        let in_unclosed_rel = !preceded_by_comma
            && (frame_start..idx).any(|k| {
                !tokens[k].in_paren
                    && ((tokens[k].tok == Token::That
                        && tokens.get(k + 1).is_some_and(|n| {
                            n.is_any_word(&[
                                "is", "are", "was", "were", "has", "have", "had", "can", "cannot",
                            ])
                        }))
                        || tokens[k].is_any_word(&["whose", "where", "which", "who"]))
            });

        let is_coord_modal_prohibition = vt.is_word("cannot") || vt.is_word("can't");
        // Do not split a disjunctive verb governed by an earlier `cannot`/`not`/`neither`
        // (`"you cannot Normal Summon/Set or Special Summon..."`), which would sever the
        // second verb from its governing negation and allow `top_level_action_tokens` to
        // excise `but ... cannot` while leaving `or Special Summon` affirmative.
        let is_negated_disj_coord = is_disjunctive
            && !is_coord_modal_prohibition
            && crate::visualizer::is_negated_token_window(tokens, v_cand);
        let first_has_verb = (frame_start..prev_end)
            .any(|k| !tokens[k].in_paren && matches!(tokens[k].tok, Token::ActionVerb(_)));

        if (is_coord_action_verb && first_has_arg && !in_unclosed_rel && !is_negated_disj_coord)
            || (is_coord_modal_prohibition && (first_has_arg || first_has_verb) && !in_unclosed_rel)
        {
            return Some((prev_end, is_disjunctive, None, None));
        }
    }

    None
}

fn parse_predicate_frames(
    tokens: &[SpannedToken<'_>],
    pred_start: usize,
    clause_actor: ClauseActor,
    causative_make_opp: bool,
    subject_has_negative_neither: bool,
    clause_mentions_opponent: bool,
) -> Vec<PredicateFrame> {
    if pred_start >= tokens.len() {
        return Vec::new();
    }

    let mut frames = Vec::new();
    let mut cur_start = pred_start;
    let mut pending_disjunctive = false;
    let mut pending_inline_cond: Option<ConditionChunk> = None;
    let mut pending_actor_override: Option<ClauseActor> = None;

    while cur_start < tokens.len() {
        // Find if a coordinated next frame starts after `cur_start`
        let mut split_found = None;
        for idx in (cur_start + 1)..tokens.len() {
            if let Some((prev_end, is_disj, inline_cond, actor_ov)) =
                is_coordinated_verb_frame_start(tokens, cur_start, idx)
            {
                split_found = Some((prev_end, idx, is_disj, inline_cond, actor_ov));
                break;
            }
        }

        let (frame_end, next_loop_start, next_disj, next_ic, next_ao) = match split_found {
            Some((prev_end, coord_idx, is_disj, inline_cond, actor_ov)) => {
                let mut next_start = if tokens[coord_idx].is_word("to") {
                    coord_idx
                } else {
                    coord_idx + 1
                };
                if next_start < tokens.len()
                    && !tokens[next_start].in_paren
                    && tokens[next_start].tok == Token::Comma
                {
                    next_start += 1;
                }
                if let Some(ic) = &inline_cond {
                    next_start = (ic.span.end as usize + 1).min(tokens.len());
                }
                (prev_end, next_start, is_disj, inline_cond, actor_ov)
            }
            None => (tokens.len(), tokens.len(), false, None, None),
        };

        let is_first_frame = frames.is_empty();
        let frame = build_single_predicate_frame(
            tokens,
            cur_start,
            frame_end,
            is_first_frame,
            pending_actor_override.unwrap_or(clause_actor),
            pending_actor_override,
            is_first_frame && causative_make_opp,
            is_first_frame && subject_has_negative_neither,
            pending_disjunctive,
            pending_inline_cond.take(),
            clause_mentions_opponent,
        );
        frames.push(frame);

        cur_start = next_loop_start;
        pending_disjunctive = next_disj;
        pending_inline_cond = next_ic;
        pending_actor_override = next_ao;
    }

    frames
}

// =============================================================================
// Stage 4: Parsing VerbChunk, ObjectChunk, and ObliqueChunks Inside a Frame
// =============================================================================

fn is_passive_participle_verb_token(t: &SpannedToken<'_>) -> bool {
    t.tok == Token::Zone(DuelZone::Banished)
        || (matches!(t.tok, Token::ActionVerb(_))
            && (t.slice.ends_with("ed") || t.slice.ends_with("en")))
        || t.is_any_word(&[
            "banished",
            "destroyed",
            "sent",
            "returned",
            "shuffled",
            "negated",
            "discarded",
            "tributed",
            "detached",
            "attached",
            "drawn",
            "excavated",
            "revealed",
            "targeted",
            "added",
            "placed",
            "summoned",
            "set",
            "changed",
            "switched",
            "flipped",
            "increased",
            "decreased",
            "reduced",
            "doubled",
            "halved",
            "treated",
            "used",
            "activated",
            "equipped",
            "removed",
        ])
}

fn is_verb_word_or_token(t: &SpannedToken<'_>) -> bool {
    matches!(t.tok, Token::ActionVerb(_))
        || t.tok == Token::HeadCategory(HeadCategory::Tribute)
        || is_passive_participle_verb_token(t)
        || t.is_any_word(&[
            "change",
            "changes",
            "changed",
            "switch",
            "switches",
            "switched",
            "flip",
            "flips",
            "flipped",
            "take",
            "takes",
            "give",
            "gives",
            "make",
            "makes",
            "increase",
            "increases",
            "increased",
            "decrease",
            "decreases",
            "decreased",
            "reduce",
            "reduces",
            "reduced",
            "double",
            "doubles",
            "doubled",
            "halve",
            "halves",
            "halved",
            "gain",
            "gains",
            "lose",
            "loses",
            "recover",
            "recovers",
            "remove",
            "removes",
            "distribute",
            "distributes",
            "transfer",
            "transfers",
            "put",
            "puts",
            "look",
            "looks",
            "choose",
            "chooses",
            "select",
            "selects",
            "apply",
            "applies",
            "copy",
            "copies",
            "replace",
            "replaces",
            "treat",
            "treats",
            "treated",
            "substitute",
            "use",
            "uses",
            "used",
            "move",
            "moves",
            "skip",
            "skips",
            "end",
            "ends",
            "win",
            "wins",
            "proceed",
            "perform",
            "conduct",
            "activate",
            "activates",
            "activated",
            "equip",
            "equips",
            "equipped",
            "unequip",
            "attack",
            "attacks",
            "become",
            "becomes",
            "control",
            "controls",
            "unaffected",
        ])
}

#[allow(clippy::too_many_arguments)]
fn build_single_predicate_frame(
    tokens: &[SpannedToken<'_>],
    frame_start: usize,
    frame_end: usize,
    is_first_frame: bool,
    effective_actor: ClauseActor,
    actor_override: Option<ClauseActor>,
    has_causative_make_opponent: bool,
    governed_by_negative_subject: bool,
    is_disjunctive: bool,
    inline_condition: Option<ConditionChunk>,
    clause_mentions_opponent: bool,
) -> PredicateFrame {
    let mut cur = frame_start;
    let mut inline_subject: Option<SubjectChunk> = None;

    // 1. Skip optional explicit subject at the start of this frame (e.g. "you can add..." after an inline condition,
    //    or an inline nominal subject in a coordinated second clause `, and monsters your opponent controls lose 500 ATK`)
    if let Some((_, _, _, v_off)) = match_player_subject_np_at(&tokens[cur..frame_end], 0, cur) {
        cur += v_off;
    } else if !is_first_frame {
        while cur < frame_end && !tokens[cur].in_paren && tokens[cur].is_any_word(&["also", "then"])
        {
            cur += 1;
        }
        let frame_slice = &tokens[cur..frame_end];
        let starts_with_modal_or_aux = frame_slice.iter().find(|t| !t.in_paren).is_some_and(|ft| {
            ft.tok == Token::YouCanOnly
                || ft.is_any_word(&[
                    "cannot",
                    "can't",
                    "must",
                    "can",
                    "may",
                    "is",
                    "are",
                    "was",
                    "were",
                    "has",
                    "have",
                    "had",
                    "do",
                    "does",
                    "did",
                    "will",
                    "would",
                    "to",
                    "immediately",
                    "randomly",
                ])
        });
        if !starts_with_modal_or_aux && !is_imperative_starter_at(frame_slice) {
            if let Some(pred_rel) = (1..frame_slice.len())
                .find(|&ri| is_nominal_subject_predicate_starter(frame_slice, ri))
            {
                let subj_end = cur + pred_rel;
                inline_subject = Some(build_nominal_subject_chunk(
                    tokens,
                    cur,
                    subj_end,
                    clause_mentions_opponent,
                ));
                cur = subj_end;
            }
        }
    }

    // 2. Collect any pre-verbal obliques (e.g. "From your Deck, ..." or "Once per turn, ...")
    let mut pre_obliques = Vec::new();
    while cur < frame_end {
        let t = &tokens[cur];
        if t.in_paren {
            cur += 1;
            continue;
        }
        if t.is_any_word(&["from", "in", "on"]) {
            let zone_end = scan_zone_prep_phrase_end(tokens, cur + 1, frame_end);
            if zone_end > cur + 1
                && zone_end + 1 < frame_end
                && tokens
                    .get(zone_end)
                    .is_some_and(|ct| !ct.in_paren && ct.tok == Token::Comma)
            {
                let obl = build_source_oblique(
                    tokens,
                    cur,
                    zone_end,
                    effective_actor,
                    clause_mentions_opponent,
                );
                pre_obliques.push(obl);
                cur = zone_end + 1;
                continue;
            }
            if let Some(c_off) = tokens[cur..frame_end]
                .iter()
                .position(|ct| !ct.in_paren && ct.tok == Token::Comma)
                .filter(|&c_off| c_off <= 8 && cur + c_off + 1 < frame_end)
            {
                let comma_pos = cur + c_off;
                let obl = build_source_oblique(
                    tokens,
                    cur,
                    comma_pos,
                    effective_actor,
                    clause_mentions_opponent,
                );
                pre_obliques.push(obl);
                cur = comma_pos + 1;
                continue;
            }
        }
        break;
    }

    // 3. Parse VerbChunk
    let verb_start = cur;
    let mut is_infinitive_purpose = false;
    let mut polarity = ClausePolarity::Affirmative;

    // Check if governed by "neither player can" or "you can only" (non-OPT)
    if governed_by_negative_subject
        || (frame_start..verb_start.min(tokens.len())).any(|k| {
            tokens[k].is_any_word(&["neither", "cannot", "can't", "never"])
                || tokens[k].tok == Token::YouCanOnly
        })
    {
        polarity = ClausePolarity::ProhibitionCannot;
    }

    let mut verb_end = verb_start;
    if verb_end < frame_end && is_infinitive_purpose_start_at(tokens, verb_end, frame_end) {
        is_infinitive_purpose = true;
        verb_end += 1;
    } else if verb_start > frame_start
        && !tokens[verb_start - 1].in_paren
        && tokens[verb_start - 1].is_word("to")
    {
        is_infinitive_purpose = true;
    }

    if has_causative_make_opponent {
        // Consume `[can] make your opponent <verb>`
        while verb_end < frame_end {
            let t = &tokens[verb_end];
            if t.in_paren {
                verb_end += 1;
                continue;
            }
            if t.is_any_word(&["cannot", "can't", "never"]) {
                polarity = ClausePolarity::ProhibitionCannot;
            }
            if t.is_any_word(&["make", "makes"])
                && tokens
                    .get(verb_end + 1)
                    .is_some_and(|n1| n1.is_word("your"))
                && tokens
                    .get(verb_end + 2)
                    .is_some_and(|n2| n2.is_word("opponent"))
            {
                verb_end += 3;
                if verb_end < frame_end && is_verb_word_or_token(&tokens[verb_end]) {
                    verb_end += 1;
                }
                break;
            }
            verb_end += 1;
        }
    } else {
        let mut seen_passive_aux = verb_start > frame_start
            && tokens[verb_start - 1].is_any_word(&["is", "are", "was", "were", "be", "been"]);
        while verb_end < frame_end {
            let t = &tokens[verb_end];
            if t.in_paren {
                break;
            }
            if t.is_any_word(&["cannot", "can't", "never"]) {
                polarity = ClausePolarity::ProhibitionCannot;
                verb_end += 1;
                continue;
            }
            if t.tok == Token::YouCanOnly {
                let tail_view = ClauseTokenView::from_tokens(&tokens[verb_end..frame_end]);
                let is_opt = tokens[verb_end..frame_end].iter().any(|nt| {
                    matches!(
                        nt.tok,
                        Token::OncePerTurn
                            | Token::OncePerDuel
                            | Token::EffectPerTurn
                            | Token::PerTurn
                    )
                }) || tail_view.has_any_seq(&[
                    &["per", "turn"],
                    &["per", "duel"],
                    &["per", "chain"],
                ]);
                if !is_opt {
                    polarity = ClausePolarity::ProhibitionCannot;
                }
                verb_end += 1;
                continue;
            }
            if t.is_word("not") {
                verb_end += 1;
                continue;
            }
            if t.is_any_word(&["is", "are", "was", "were", "be", "been"]) {
                seen_passive_aux = true;
                verb_end += 1;
                continue;
            }
            if t.is_any_word(&[
                "can",
                "must",
                "may",
                "will",
                "does",
                "do",
                "did",
                "has",
                "have",
                "had",
                "also",
                "then",
                "immediately",
                "randomly",
                "either",
                "first",
            ]) {
                verb_end += 1;
                continue;
            }
            if t.tok == Token::HeadCategory(HeadCategory::Tribute)
                && !seen_passive_aux
                && !crate::lexer::is_active_tribute_verb_at(tokens, verb_end)
                && !t.is_any_word(&["tribute", "tributes"])
            {
                break;
            }
            let is_passive_only = is_passive_participle_verb_token(t)
                && !t.is_any_word(&["set", "unaffected"])
                && !matches!(t.tok, Token::ActionVerb(ActionVerbToken::ChangeStat));
            if is_passive_only && !seen_passive_aux {
                break;
            }
            if is_verb_word_or_token(t) {
                verb_end += 1;
                // Handle multi-word verbs like "take control of", "give control of"
                if t.is_any_word(&[
                    "take", "takes", "gain", "gains", "give", "gives", "switch", "switches",
                    "change", "changes", "return", "returns",
                ]) && tokens.get(verb_end).is_some_and(|n| n.is_word("control"))
                {
                    verb_end += 1;
                    if tokens.get(verb_end).is_some_and(|n2| n2.is_word("of")) {
                        verb_end += 1;
                    }
                }
                // Handle coordinated passive participles (`"cannot be destroyed, or banished, by card effects"`, `"are negated and destroyed"`)
                if seen_passive_aux {
                    let mut next_p = verb_end;
                    if next_p < frame_end
                        && !tokens[next_p].in_paren
                        && tokens[next_p].tok == Token::Comma
                    {
                        next_p += 1;
                    }
                    if next_p + 1 < frame_end
                        && !tokens[next_p].in_paren
                        && matches!(tokens[next_p].tok, Token::Or | Token::And)
                        && is_passive_participle_verb_token(&tokens[next_p + 1])
                    {
                        verb_end = next_p + 2;
                        if verb_end < frame_end
                            && !tokens[verb_end].in_paren
                            && tokens[verb_end].tok == Token::Comma
                        {
                            verb_end += 1;
                        }
                    }
                }
                break;
            }
            break;
        }
    }

    let verb = VerbChunk {
        span: TokenRange::new(verb_start, verb_end),
        polarity,
        has_causative_make_opponent,
        is_infinitive_purpose,
    };

    // 4. Parse post-verbal ObjectChunk and ObliqueChunks over `verb_end..frame_end`
    let (object, mut post_obliques) = parse_frame_object_and_obliques(
        tokens,
        frame_start,
        verb_end,
        frame_end,
        effective_actor,
        clause_mentions_opponent,
    );
    pre_obliques.append(&mut post_obliques);

    PredicateFrame {
        frame_span: TokenRange::new(frame_start, frame_end),
        inline_subject,
        verb,
        object,
        obliques: pre_obliques,
        inline_condition,
        actor_override,
        is_disjunctive,
    }
}

fn frame_has_place_or_summon_verb(
    tokens: &[SpannedToken<'_>],
    frame_start: usize,
    verb_end: usize,
) -> (bool, bool) {
    let mut has_place = false;
    let mut has_place_or_summon = false;
    for t in &tokens[frame_start..verb_end.min(tokens.len())] {
        if t.in_paren {
            continue;
        }
        if t.tok == Token::ActionVerb(ActionVerbToken::Place)
            || t.is_any_word(&[
                "place",
                "places",
                "placed",
                "put",
                "puts",
                "set",
                "sets",
                "activate",
                "activates",
            ])
        {
            has_place = true;
            has_place_or_summon = true;
        } else if matches!(
            t.tok,
            Token::ActionVerb(
                ActionVerbToken::SpecialSummon
                    | ActionVerbToken::NormalSummon
                    | ActionVerbToken::ExtraSummon
                    | ActionVerbToken::Set
            )
        ) {
            has_place_or_summon = true;
        }
    }
    (has_place, has_place_or_summon)
}

fn is_participle_before_prep(p: &SpannedToken<'_>) -> bool {
    if p.is_word("set")
        || ((p.slice.ends_with("Set") || p.slice.ends_with("set"))
            && !crate::query::contains_ignore_ascii_case(p.slice, "summoned"))
    {
        return false;
    }
    is_passive_participle_verb_token(p)
        || p.is_any_word(&["inflicted", "dealt", "ed", "created", "moved"])
        || (matches!(
            p.tok,
            Token::ActionVerb(
                ActionVerbToken::SpecialSummon
                    | ActionVerbToken::ExtraSummon
                    | ActionVerbToken::NormalSummon
            )
        ) && crate::query::contains_ignore_ascii_case(p.slice, "summoned"))
}

fn is_from_governing_participle(p: &SpannedToken<'_>) -> bool {
    p.is_any_word(&[
        "summoned",
        "summoned/set",
        "sent",
        "banished",
        "returned",
        "discarded",
        "detached",
        "moved",
        "excavated",
        "drawn",
        "added",
        "shuffled",
        "tributed",
    ]) || (matches!(
        p.tok,
        Token::ActionVerb(
            ActionVerbToken::SpecialSummon
                | ActionVerbToken::ExtraSummon
                | ActionVerbToken::NormalSummon
        )
    ) && crate::query::contains_ignore_ascii_case(p.slice, "summoned"))
}

fn is_to_governing_participle(p: &SpannedToken<'_>) -> bool {
    p.is_any_word(&[
        "sent",
        "returned",
        "shuffled",
        "moved",
        "placed",
        "added",
        "equipped",
        "attached",
        "changed",
        "flipped",
        "switched",
        "inflicted",
        "dealt",
    ])
}

fn is_prep_governed_by_participle_in_span(
    tokens: &[SpannedToken<'_>],
    span_start: usize,
    prep_idx: usize,
) -> bool {
    if prep_idx <= span_start || prep_idx >= tokens.len() {
        return false;
    }
    let prep = &tokens[prep_idx];
    if is_participle_before_prep(&tokens[prep_idx - 1]) {
        if prep.is_word("from") {
            let prev = &tokens[prep_idx - 1];
            // A monster is never `"Normal Summoned/Set from your Deck or GY"`; `"that can/cannot be
            // Normal Summoned/Set from your Deck or GY"` attaches `"from ..."` to the main verb.
            if prev.tok == Token::ActionVerb(ActionVerbToken::NormalSummon)
                || (prev.tok == Token::ActionVerb(ActionVerbToken::Set)
                    && prep_idx >= 2
                    && tokens[prep_idx - 2].tok == Token::ActionVerb(ActionVerbToken::NormalSummon))
            {
                return false;
            }
        }
        if prep.is_any_word(&["to", "into", "onto"]) {
            let prev = &tokens[prep_idx - 1];
            let prev_is_summon = prev.is_word("summoned")
                || crate::query::contains_ignore_ascii_case(prev.slice, "summoned");
            if prev_is_summon {
                let to_non_field_zone = tokens[prep_idx + 1..tokens.len().min(prep_idx + 5)]
                    .iter()
                    .any(|zt| {
                        matches!(
                            zt.tok,
                            Token::Zone(
                                DuelZone::Hand
                                    | DuelZone::Deck
                                    | DuelZone::ExtraDeck
                                    | DuelZone::GY
                                    | DuelZone::Banished
                            )
                        ) || zt.is_any_word(&["hand", "deck", "extra", "gy", "graveyard"])
                    });
                if to_non_field_zone {
                    return false;
                }
            }
        }
        return true;
    }

    let Some(rel_p) = tokens[span_start..prep_idx]
        .iter()
        .rposition(|pt| !pt.in_paren && is_participle_before_prep(pt))
    else {
        return false;
    };
    let p_idx = span_start + rel_p;
    let part_tok = &tokens[p_idx];
    let between = &tokens[p_idx + 1..prep_idx];
    if between
        .iter()
        .any(|bt| !bt.in_paren && matches!(bt.tok, Token::Comma | Token::Semicolon | Token::Colon))
    {
        return false;
    }

    if prep.is_word("from") {
        // A prenominal adjective participle (`"the discarded monster from your Deck"`, `Chaos Grepher`)
        // or a Normal Summon eligibility modifier (`"cannot be Normal Summoned/Set and mentions ... from your Deck"`,
        // `Max Metalmorph`) never governs a following `"from <Zone>"` source oblique.
        let is_prenominal_participle = p_idx > span_start
            && tokens[p_idx - 1].is_any_word(&[
                "the", "a", "an", "that", "those", "this", "your", "their", "its",
            ])
            && between.iter().any(|bt| {
                !bt.in_paren
                    && (matches!(bt.tok, Token::HeadCategory(_))
                        || bt.is_any_word(&["monster's", "card's", "monsters'", "cards'"]))
            });
        let is_normal_summon_part =
            part_tok.tok == Token::ActionVerb(ActionVerbToken::NormalSummon);
        !is_prenominal_participle
            && !is_normal_summon_part
            && is_from_governing_participle(part_tok)
            && !between.iter().any(|bt| !bt.in_paren && bt.is_word("from"))
    } else if prep.is_any_word(&["to", "into", "onto"]) {
        is_to_governing_participle(part_tok)
            && !between
                .iter()
                .any(|bt| !bt.in_paren && bt.is_any_word(&["to", "into", "onto"]))
    } else {
        false
    }
}

fn has_later_dest_transition(
    tokens: &[SpannedToken<'_>],
    from_idx: usize,
    frame_end: usize,
) -> bool {
    let bound = frame_end.min(tokens.len());
    for k in from_idx..bound {
        if tokens[k].in_paren {
            continue;
        }
        if tokens[k].is_word("instead") && tokens.get(k + 1).is_some_and(|n| n.is_word("of")) {
            break;
        }
        if crate::query::is_destination_to_transition(tokens, k)
            || (tokens[k].is_word("on")
                && tokens[k + 1..bound.min(k + 4)]
                    .iter()
                    .any(|n| !n.in_paren && n.is_any_word(&["top", "bottom"])))
        {
            return true;
        }
    }
    false
}

fn is_scalar_or_comparison_start_at(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    arg_start: usize,
    frame_end: usize,
) -> bool {
    let t = &tokens[idx];
    if t.in_paren {
        return false;
    }
    if (t.is_word("equal") && tokens.get(idx + 1).is_some_and(|n| n.is_word("to")))
        || t.is_word("equals")
        || (t.is_word("based") && tokens.get(idx + 1).is_some_and(|n| n.is_word("on")))
    {
        return true;
    }
    if t.is_word("for")
        && tokens
            .get(idx + 1)
            .is_some_and(|n| n.is_any_word(&["each", "every"]))
    {
        return true;
    }
    if t.tok == Token::UpToKw
        && tokens.get(idx + 1).is_some_and(|n| n.is_word("the"))
        && tokens.get(idx + 2).is_some_and(|n| n.is_word("number"))
    {
        return true;
    }
    if t.is_word("but")
        && tokens.get(idx + 1).is_some_and(|n1| n1.is_word("not"))
        && tokens.get(idx + 2).is_some_and(|n2| n2.is_word("more"))
    {
        return true;
    }
    if idx > arg_start
        && matches!(t.tok, Token::CmpOp(_))
        && t.slice
            .as_bytes()
            .first()
            .is_some_and(|b| matches!(b, b'l' | b'L' | b'g' | b'G'))
        && tokens
            .get(idx + 1)
            .is_some_and(|nt| !nt.in_paren && !matches!(nt.tok, Token::Number(_)))
    {
        return true;
    }
    if idx > arg_start && t.is_word("than") && !tokens[idx - 1].is_word("other") {
        return true;
    }
    if idx > arg_start
        && t.is_word("whose")
        && tokens[idx - 1].tok == Token::Comma
        && tokens[idx + 1..frame_end.min(idx + 5)].iter().any(|nt| {
            !nt.in_paren
                && nt.is_any_word(&[
                    "original",
                    "level",
                    "rank",
                    "atk",
                    "def",
                    "link",
                    "type",
                    "attribute",
                ])
        })
    {
        return true;
    }
    if idx > arg_start
        && t.is_word("in")
        && tokens.get(idx + 1).is_some_and(|n1| n1.is_word("the"))
        && tokens.get(idx + 2).is_some_and(|n2| n2.is_word("same"))
        && tokens
            .get(idx + 3)
            .is_some_and(|n3| n3.is_any_word(&["column", "columns", "zone", "zones"]))
        && tokens[idx + 3..frame_end]
            .iter()
            .any(|ft| !ft.in_paren && ft.is_word("as"))
    {
        return true;
    }
    if idx > arg_start && is_comparative_with_phrase_at(tokens, idx, frame_end) {
        return true;
    }
    false
}

/// Returns `true` when `tokens[idx]` (`"with"`) introduces a comparative property modifier
/// (`"with [the same | a/an] <equal|lower|higher|less|greater|different> ... <than|as|had|from NP>"`)
/// within `tokens[..end]`. Shared by scalar/comparison oblique scanning and comparative benchmark scanning.
fn is_comparative_with_phrase_at(tokens: &[SpannedToken<'_>], idx: usize, end: usize) -> bool {
    let t = &tokens[idx];
    if t.tok != Token::With {
        return false;
    }
    let is_cmp_adj = |tok: &SpannedToken<'_>| {
        tok.is_any_word(&["equal", "lower", "higher", "less", "greater", "different"])
    };
    let is_prop_noun = |tok: &SpannedToken<'_>| {
        matches!(tok.tok, Token::LevelRankLinkKw(_) | Token::StatKw(_))
            || tok.is_any_word(&["name", "type", "attribute", "original"])
    };
    // `"with a Level/Rank/ATK between ..."` (e.g. `Exceed the Pendulum`)
    let is_between_range = tokens.get(idx + 1).is_some_and(|n1| {
        !n1.in_paren
            && ((matches!(n1.tok, Token::LevelRankLinkKw(_) | Token::StatKw(_))
                && tokens
                    .get(idx + 2)
                    .is_some_and(|n2| !n2.in_paren && n2.is_word("between")))
                || (n1.is_any_word(&["a", "an"])
                    && tokens.get(idx + 2).is_some_and(|n2| {
                        !n2.in_paren
                            && matches!(n2.tok, Token::LevelRankLinkKw(_) | Token::StatKw(_))
                    })
                    && tokens
                        .get(idx + 3)
                        .is_some_and(|n3| !n3.in_paren && n3.is_word("between"))))
    });
    if is_between_range {
        return true;
    }
    // `"with [a/an] <property> different from ..."` (e.g. `Sky Striker Ace - Shizuku`:
    // `"with a name different from the cards in your GY"`)
    let is_prop_different_cmp = tokens.get(idx + 1).is_some_and(|n1| {
        !n1.in_paren
            && ((is_prop_noun(n1)
                && tokens
                    .get(idx + 2)
                    .is_some_and(|n2| !n2.in_paren && n2.is_word("different")))
                || (n1.is_any_word(&["a", "an"])
                    && tokens
                        .get(idx + 2)
                        .is_some_and(|n2| !n2.in_paren && is_prop_noun(n2))
                    && tokens
                        .get(idx + 3)
                        .is_some_and(|n3| !n3.in_paren && n3.is_word("different"))))
    });
    let is_different_cmp = is_prop_different_cmp
        || tokens.get(idx + 1).is_some_and(|n1| {
            n1.is_word("different")
                || (n1.is_any_word(&["a", "an"])
                    && tokens
                        .get(idx + 2)
                        .is_some_and(|n2| n2.is_word("different")))
        });
    let has_cmp_adj = is_prop_different_cmp
        || tokens.get(idx + 1).is_some_and(|n1| {
            (n1.is_word("the") && tokens.get(idx + 2).is_some_and(|n2| n2.is_word("same")))
                || n1.is_word("same")
                || is_cmp_adj(n1)
                || (n1.is_any_word(&["a", "an"]) && tokens.get(idx + 2).is_some_and(is_cmp_adj))
        });
    if !has_cmp_adj {
        return false;
    }
    tokens[idx + 1..end].iter().enumerate().any(|(rel, ft)| {
        let f_idx = idx + 1 + rel;
        !ft.in_paren
            && (ft.is_any_word(&["than", "as", "had"])
                || (is_different_cmp
                    && ft.is_word("from")
                    && tokens.get(f_idx + 1).is_some_and(|n| {
                        !n.in_paren
                            && (n.tok == Token::That
                                || n.is_any_word(&["each", "those", "this", "it", "them"])
                                || (n.is_word("the")
                                    && tokens.get(f_idx + 2).is_some_and(|n2| {
                                        n2.tok == Token::Zone(DuelZone::Banished)
                                            || matches!(
                                                n2.tok,
                                                Token::HeadCategory(_) | Token::ActionVerb(_)
                                            )
                                            || n2.is_any_word(&[
                                                "face-up",
                                                "face-down",
                                                "other",
                                                "equipped",
                                                "targeted",
                                                "summoned",
                                                "tributed",
                                                "sent",
                                                "destroyed",
                                                "revealed",
                                                "excavated",
                                            ])
                                    }))
                                || ((n.tok == Token::AllKw
                                    || n.is_any_word(&[
                                        "a", "an", "any", "every", "your", "their",
                                    ]))
                                    && tokens.get(f_idx + 2).is_some_and(|n2| {
                                        matches!(n2.tok, Token::HeadCategory(_))
                                            || n2.is_any_word(&["face-up", "other", "opponent's"])
                                    })))
                    })))
    })
}

fn scan_scalar_or_comparison_end(
    tokens: &[SpannedToken<'_>],
    start: usize,
    frame_end: usize,
    has_place_verb: bool,
    has_place_or_summon_verb: bool,
    effective_actor: ClauseActor,
    clause_mentions_opponent: bool,
) -> usize {
    let mut cur = start + 1;
    if tokens[start].is_word("equal") && tokens.get(start + 1).is_some_and(|n| n.is_word("to")) {
        cur = start + 2;
    }
    while cur < frame_end {
        let t = &tokens[cur];
        if t.in_paren {
            cur += 1;
            continue;
        }
        if t.tok == Token::Period
            || t.tok == Token::Comma
            || matches!(t.tok, Token::Except | Token::Including | Token::Using)
            || (t.is_word("instead") && tokens.get(cur + 1).is_some_and(|n| n.is_word("of")))
            || is_duration_or_timing_start_at(tokens, cur, frame_end)
            || (match_recipient_oblique_at(tokens, cur, frame_end).is_some()
                && !is_prep_governed_by_participle_in_span(tokens, start, cur))
            || match_role_or_state_oblique_at(tokens, cur, frame_end).is_some()
            || is_infinitive_purpose_start_at(tokens, cur, frame_end)
        {
            break;
        }
        let in_between_range_cmp = tokens[start].tok == Token::With
            && tokens[start + 1..cur.min(start + 5)]
                .iter()
                .any(|bt| !bt.in_paren && bt.is_word("between"));
        if !in_between_range_cmp
            && match_destination_oblique_at(
                tokens,
                cur,
                frame_end,
                has_place_verb,
                has_place_or_summon_verb,
                effective_actor,
                clause_mentions_opponent,
            )
            .is_some()
            && !is_prep_governed_by_participle_in_span(tokens, start, cur)
        {
            break;
        }
        let next_has_zone = tokens[cur + 1..frame_end.min(cur + 5)].iter().any(|zt| {
            matches!(zt.tok, Token::Zone(_))
                || zt.is_any_word(&["field", "fields", "gys", "graveyards", "hands", "decks"])
        });
        let in_different_from_cmp = tokens[start].is_word("with")
            && tokens[start + 1..cur.min(start + 5)]
                .iter()
                .any(|dt| !dt.in_paren && dt.is_word("different"))
            && tokens.get(cur + 1).is_some_and(|n| {
                !n.in_paren
                    && (n.is_any_word(&["each", "that", "those", "this", "it", "them"])
                        || (n.is_word("the")
                            && tokens.get(cur + 2).is_some_and(|n2| {
                                n2.tok == Token::Zone(DuelZone::Banished)
                                    || matches!(n2.tok, Token::HeadCategory(_))
                            })))
            });
        if t.is_any_word(&["from", "to", "into", "onto"])
            && next_has_zone
            && (t.is_word("from") || crate::query::is_destination_to_transition(tokens, cur))
            && !(t.is_word("from") && in_different_from_cmp)
            && !is_prep_governed_by_participle_in_span(tokens, start, cur)
        {
            break;
        }
        cur += 1;
    }
    cur
}

fn is_duration_or_timing_start_at(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    frame_end: usize,
) -> bool {
    let t = &tokens[idx];
    if t.in_paren {
        return false;
    }
    if t.is_any_word(&["until", "unless"]) {
        return true;
    }
    if t.is_word("for")
        && tokens.get(idx + 1).is_some_and(|n1| n1.is_word("the"))
        && tokens.get(idx + 2).is_some_and(|n2| n2.is_word("rest"))
        && tokens.get(idx + 3).is_some_and(|n3| n3.is_word("of"))
    {
        return true;
    }
    if t.is_word("during") {
        return true;
    }
    if t.is_word("at")
        && tokens.get(idx + 1).is_some_and(|n1| n1.is_word("the"))
        && tokens
            .get(idx + 2)
            .is_some_and(|n2| n2.is_any_word(&["end", "start"]))
        && tokens.get(idx + 3).is_some_and(|n3| n3.is_word("of"))
    {
        return true;
    }
    if t.is_word("so")
        && tokens
            .get(idx + 1)
            .is_some_and(|n| n.is_any_word(&["they", "that", "you", "each", "both"]))
    {
        return true;
    }
    if t.is_word("but") && is_subordinate_modifier_start(&tokens[..frame_end], idx) {
        return true;
    }
    false
}

fn match_recipient_oblique_at(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    frame_end: usize,
) -> Option<(usize, TargetController)> {
    if idx + 1 >= frame_end || tokens[idx].in_paren || !tokens[idx].is_word("to") {
        return None;
    }
    if !crate::query::is_destination_to_transition(tokens, idx) {
        return None;
    }
    let n1 = &tokens[idx + 1];
    if n1.in_paren {
        return None;
    }
    if n1.is_any_word(&["your", "the"]) {
        if let Some(n2) = tokens.get(idx + 2) {
            if !n2.in_paren
                && n2.is_word("opponent")
                && !tokens
                    .get(idx + 3)
                    .is_some_and(|n3| !n3.in_paren && n3.is_any_word(&["controls", "controlled"]))
            {
                return Some((idx + 3, TargetController::OpponentControl));
            }
        }
    }
    if n1.is_any_word(&["each", "both", "either"]) {
        if let Some(n2) = tokens.get(idx + 2) {
            if !n2.in_paren && n2.is_any_word(&["player", "players"]) {
                return Some((idx + 3, TargetController::Either));
            }
        }
    }
    if n1.is_word("you")
        && !tokens
            .get(idx + 2)
            .is_some_and(|n2| !n2.in_paren && n2.is_any_word(&["control", "controlled"]))
    {
        return Some((idx + 2, TargetController::SelfControl));
    }
    None
}

fn match_role_or_state_oblique_at(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    frame_end: usize,
) -> Option<usize> {
    let t = &tokens[idx];
    if t.in_paren {
        return None;
    }

    // 1. `"as ..."` (excluding `"as long as"`, `"as many"`, `"the same ... as"`)
    if t.is_word("as") {
        if tokens
            .get(idx + 1)
            .is_some_and(|n| n.is_any_word(&["long", "many", "possible"]))
        {
            return None;
        }
        let prev_has_same = tokens[idx.saturating_sub(5)..idx]
            .iter()
            .any(|pt| pt.is_word("same"));
        if prev_has_same {
            return None;
        }
        let mut end = idx + 1;
        while end < frame_end {
            let ct = &tokens[end];
            if !ct.in_paren
                && (matches!(
                    ct.tok,
                    Token::Comma | Token::Period | Token::Except | Token::Including
                ) || ct.is_any_word(&[
                    "from", "to", "into", "onto", "in", "on", "until", "unless", "during", "equal",
                    "equals", "but",
                ]))
            {
                break;
            }
            end += 1;
        }
        return Some(end);
    }

    // 2. Position phrase: `in/to/into [face-up/face-down] [Attack/Defense/battle] position(s)`
    if t.is_any_word(&["in", "to", "into"]) && idx + 1 < frame_end {
        if let Some(n1) = tokens.get(idx + 1) {
            if !n1.in_paren
                && n1.is_any_word(&["face-up", "face-down", "attack", "defense", "battle"])
            {
                // Check if `position` / `positions` follows within 3 tokens, or `to/into face-up/face-down`
                let max_pos = frame_end.min(idx + 5);
                if let Some(pos_rel) = tokens[idx + 1..max_pos]
                    .iter()
                    .position(|pt| !pt.in_paren && pt.is_any_word(&["position", "positions"]))
                {
                    // Do not match if `"position"` is followed by `"monster(s)"` (pre-nominal modifier)
                    let pos_idx = idx + 1 + pos_rel;
                    if !tokens.get(pos_idx + 1).is_some_and(|nt| {
                        matches!(nt.tok, Token::HeadCategory(_))
                            || nt.is_any_word(&["monster", "monsters", "card", "cards"])
                    }) {
                        let mut end = pos_idx + 1;
                        // Include disjunctive `"or [face-up/face-down] [Attack/Defense] Position"`
                        if end + 1 < frame_end
                            && tokens
                                .get(end)
                                .is_some_and(|ot| !ot.in_paren && ot.tok == Token::Or)
                        {
                            let or_max = frame_end.min(end + 5);
                            if let Some(pos2_rel) = tokens[end + 1..or_max].iter().position(|pt| {
                                !pt.in_paren && pt.is_any_word(&["position", "positions"])
                            }) {
                                end = end + 1 + pos2_rel + 1;
                            } else if tokens
                                .get(end + 1)
                                .is_some_and(|nt| nt.is_any_word(&["face-up", "face-down"]))
                            {
                                end = (end + 2).min(frame_end);
                            }
                        }
                        return Some(end);
                    }
                } else if t.is_any_word(&["to", "into"])
                    && n1.is_any_word(&["face-up", "face-down"])
                    && !tokens[(idx + 2).min(frame_end)..frame_end.min(idx + 5)]
                        .iter()
                        .any(|zt| matches!(zt.tok, Token::Zone(_) | Token::HeadCategory(_)))
                {
                    let mut end = (idx + 2).min(frame_end);
                    if end + 1 < frame_end
                        && tokens
                            .get(end)
                            .is_some_and(|ot| !ot.in_paren && ot.tok == Token::Or)
                        && tokens
                            .get(end + 1)
                            .is_some_and(|nt| nt.is_any_word(&["face-up", "face-down"]))
                    {
                        end = (end + 2).min(frame_end);
                    }
                    return Some(end);
                }
            }
        }
    }

    // 3. Standalone adverbial `face-up` / `face-down` (not modifying a following HeadCategory or Zone)
    if t.is_any_word(&["face-up", "face-down"]) {
        let scan_start = (idx + 1).min(frame_end);
        let next_is_np_or_pos = tokens[scan_start..frame_end.min(idx + 4)].iter().any(|nt| {
            !nt.in_paren
                && (matches!(
                    nt.tok,
                    Token::HeadCategory(_) | Token::Zone(_) | Token::SubType(SubTypeToken::Field)
                ) || nt.is_any_word(&[
                    "monster",
                    "monsters",
                    "monster's",
                    "monsters'",
                    "card",
                    "cards",
                    "card's",
                    "cards'",
                    "spell",
                    "spell's",
                    "trap",
                    "trap's",
                    "position",
                    "positions",
                    "attack",
                    "defense",
                    "banished",
                    "field",
                    "fields",
                    "extra",
                    "pendulum",
                ]))
        });
        let next_starts_prep = tokens.get(idx + 1).is_some_and(|nt| {
            !nt.in_paren
                && (matches!(nt.tok, Token::Comma | Token::Period | Token::Semicolon)
                    || nt.is_any_word(&[
                        "in", "on", "to", "into", "onto", "from", "as", "until", "so",
                    ]))
        });
        if next_starts_prep || idx + 1 >= frame_end || !next_is_np_or_pos {
            return Some((idx + 1).min(frame_end));
        }
    }

    None
}

fn match_destination_oblique_at(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    frame_end: usize,
    has_place_verb: bool,
    has_place_or_summon_verb: bool,
    effective_actor: ClauseActor,
    clause_mentions_opponent: bool,
) -> Option<ObliqueChunk> {
    let t = &tokens[idx];
    if t.in_paren {
        return None;
    }

    // 1. `"on [the] top/bottom [of <Zone NP>]"`
    if t.is_word("on") {
        let has_top_or_bottom = tokens[idx + 1..frame_end.min(idx + 4)]
            .iter()
            .any(|n| !n.in_paren && n.is_any_word(&["top", "bottom"]));
        if has_top_or_bottom {
            let end = scan_zone_prep_phrase_end(tokens, idx + 1, frame_end);
            let (zone, ctrl, inherits) = resolve_destination_phrase_details(
                tokens,
                idx,
                end,
                Some(DuelZone::Deck),
                effective_actor,
                clause_mentions_opponent,
            );
            return Some(ObliqueChunk {
                span: TokenRange::new(idx, end),
                role: ObliqueRole::Destination {
                    zone,
                    controller: ctrl,
                    inherits_source_owner: inherits,
                },
            });
        }
    }

    // 2. `"to"` / `"into"` / `"onto"` destination transition
    if crate::query::is_destination_to_transition(tokens, idx) {
        let end = scan_zone_prep_phrase_end(tokens, idx + 1, frame_end);
        let (zone, ctrl, inherits) = resolve_destination_phrase_details(
            tokens,
            idx,
            end,
            None,
            effective_actor,
            clause_mentions_opponent,
        );
        return Some(ObliqueChunk {
            span: TokenRange::new(idx, end),
            role: ObliqueRole::Destination {
                zone,
                controller: ctrl,
                inherits_source_owner: inherits,
            },
        });
    }

    // 3. `"in"` / `"on"` governed by a placement/summon verb (`Place`, `Set`, `Special Summon`, `Put`, `Activate`)
    if t.is_any_word(&["in", "on"]) {
        let window_end = frame_end.min(idx + 6);
        let followed_by_field_or_st_zone = tokens[idx + 1..window_end].iter().any(|nt| {
            !nt.in_paren
                && (matches!(
                    nt.tok,
                    Token::Zone(DuelZone::Field | DuelZone::SpellTrapZone | DuelZone::MonsterZone)
                        | Token::SubType(SubTypeToken::Field)
                ) || nt.is_any_word(&["pendulum", "zone", "zones", "field"]))
        });

        let is_valid_place_dest = if t.is_word("in") {
            (has_place_verb
                || (has_place_or_summon_verb
                    && ((idx > 0 && tokens[idx - 1].is_any_word(&["face-up", "face-down"]))
                        || (tokens[idx + 1..window_end].iter().any(|nt| {
                            !nt.in_paren && nt.tok == Token::Zone(DuelZone::MonsterZone)
                        }) && ((!has_place_verb
                            && tokens[..idx].iter().any(|pt| {
                                !pt.in_paren
                                    && matches!(
                                        pt.tok,
                                        Token::ActionVerb(
                                            ActionVerbToken::SpecialSummon
                                                | ActionVerbToken::ExtraSummon
                                        )
                                    )
                            }))
                            || tokens[idx + 1..window_end].iter().any(|nt| {
                                !nt.in_paren
                                    && nt.is_any_word(&[
                                        "chosen", "unused", "same", "adjacent", "opposite", "that",
                                        "its", "their", "this",
                                    ])
                            }))))))
                && followed_by_field_or_st_zone
                && !has_later_dest_transition(tokens, idx + 1, frame_end)
        } else {
            let preceded_by_from_oblique = tokens[..idx]
                .iter()
                .any(|pt| !pt.in_paren && pt.is_word("from"));
            let is_on_the_field_dest = preceded_by_from_oblique
                && tokens.get(idx + 1).is_some_and(|n1| n1.is_word("the"))
                && tokens
                    .get(idx + 2)
                    .is_some_and(|n2| n2.is_any_word(&["field", "fields"]));
            has_place_or_summon_verb
                && followed_by_field_or_st_zone
                && !has_later_dest_transition(tokens, idx + 1, frame_end)
                && (is_on_the_field_dest
                    || (idx > 0 && tokens[idx - 1].is_any_word(&["face-up", "face-down"]))
                    || tokens[idx + 1..frame_end.min(idx + 5)].iter().any(|nt| {
                        nt.is_any_word(&[
                            "your",
                            "their",
                            "either",
                            "both",
                            "each",
                            "opponent's",
                            "owner's",
                        ])
                    }))
        };

        if is_valid_place_dest {
            let end = scan_zone_prep_phrase_end(tokens, idx + 1, frame_end);
            let (zone, ctrl, inherits) = resolve_destination_phrase_details(
                tokens,
                idx,
                end,
                None,
                effective_actor,
                clause_mentions_opponent,
            );
            return Some(ObliqueChunk {
                span: TokenRange::new(idx, end),
                role: ObliqueRole::Destination {
                    zone,
                    controller: ctrl,
                    inherits_source_owner: inherits,
                },
            });
        }
    }

    None
}

fn resolve_destination_phrase_details(
    tokens: &[SpannedToken<'_>],
    start: usize,
    end: usize,
    default_zone: Option<DuelZone>,
    effective_actor: ClauseActor,
    clause_mentions_opponent: bool,
) -> (Option<DuelZone>, Option<TargetController>, bool) {
    let mut zone = default_zone;
    let mut inherits_owner = false;

    for idx in start..end {
        let t = &tokens[idx];
        if t.in_paren {
            continue;
        }
        if let Token::Zone(z) = t.tok {
            let is_compound_extra_tail = z == DuelZone::ExtraDeck
                && matches!(zone, Some(DuelZone::Deck | DuelZone::Hand))
                && idx > start
                && (matches!(tokens[idx - 1].tok, Token::Slash | Token::Or | Token::AndOr)
                    || tokens[idx - 1].slice == "/"
                    || (idx > start + 1
                        && tokens[idx - 1].is_any_word(&["the", "your", "their"])
                        && (matches!(
                            tokens[idx - 2].tok,
                            Token::Slash | Token::Or | Token::AndOr
                        ) || tokens[idx - 2].slice == "/")));
            if !is_compound_extra_tail {
                zone = Some(z);
            }
        } else if t.tok == Token::SubType(SubTypeToken::Pendulum)
            && tokens
                .get(idx + 1)
                .is_some_and(|n| n.is_any_word(&["zone", "zones"]))
        {
            zone = Some(DuelZone::SpellTrapZone);
        } else if t.tok == Token::SubType(SubTypeToken::Field)
            || t.is_any_word(&["field", "fields"])
        {
            if zone.is_none() {
                zone = Some(DuelZone::Field);
            }
        } else if t.is_any_word(&["top", "bottom"]) && zone.is_none() {
            zone = Some(DuelZone::Deck);
        }

        if t.is_any_word(&["owner's", "owners'"])
            || (t.is_word("the")
                && tokens.get(idx + 1).is_some_and(|n| {
                    matches!(
                        n.tok,
                        Token::Zone(
                            DuelZone::Hand | DuelZone::Deck | DuelZone::ExtraDeck | DuelZone::GY
                        )
                    ) || n.is_any_word(&["hand", "deck", "extra", "gy", "graveyard"])
                }))
        {
            inherits_owner = true;
        }
    }

    let sig = scan_phrase_controller_signals(
        tokens,
        start,
        end,
        &[],
        effective_actor,
        clause_mentions_opponent,
        true,
    );
    let ctrl = {
        let c = sig.resolve(false);
        c.is_specified().then_some(c)
    };

    (zone, ctrl, inherits_owner)
}

fn match_source_oblique_at(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    frame_end: usize,
    effective_actor: ClauseActor,
    clause_mentions_opponent: bool,
) -> Option<ObliqueChunk> {
    let t = &tokens[idx];
    if t.in_paren {
        return None;
    }

    // 1. `"directly from ..."` or `"from ..."` or `"at ..."`
    if (t.is_word("directly")
        && tokens
            .get(idx + 1)
            .is_some_and(|n| !n.in_paren && n.is_word("from")))
        || t.is_any_word(&["from", "at"])
    {
        let prep_idx = if t.is_word("directly") { idx + 1 } else { idx };
        let after_prep = prep_idx + 1;
        let next = tokens.get(after_prep)?;
        if next.in_paren {
            return None;
        }
        if tokens[prep_idx].is_word("at") {
            if next.is_any_word(&["least", "most", "random", "once", "all"])
                || matches!(next.tok, Token::Number(_) | Token::UpToKw)
            {
                return None;
            }
            let win_end = frame_end.min(after_prep + 5);
            let has_zone_after_at = tokens[after_prep..win_end].iter().any(|nt| {
                !nt.in_paren
                    && (matches!(nt.tok, Token::Zone(_) | Token::SubType(SubTypeToken::Field))
                        || nt.is_any_word(&[
                            "field",
                            "fields",
                            "hand",
                            "hands",
                            "deck",
                            "decks",
                            "gy",
                            "gys",
                            "graveyard",
                            "graveyards",
                        ]))
            });
            if !has_zone_after_at {
                return None;
            }
        } else {
            // `from ...`: exclude `"from each other"`, `"from play"`, and gerunds (`"from attacking"`)
            if (next.is_word("each")
                && tokens
                    .get(after_prep + 1)
                    .is_some_and(|n2| n2.is_word("other")))
                || next.is_word("play")
                || next.slice.ends_with("ing")
            {
                return None;
            }
        }
        let end = scan_zone_prep_phrase_end(tokens, after_prep, frame_end);
        return Some(build_source_oblique(
            tokens,
            idx,
            end,
            effective_actor,
            clause_mentions_opponent,
        ));
    }

    // 2. `"in ..."` / `"on ..."` source-locative phrase
    if t.is_any_word(&["in", "on"]) {
        // Exclude locative PPs inside a `"whose ..."` or scalar benchmark (`"less than or equal to
        // the Level the Tributed monster had on the field +3"` — `Ninjitsu Art of Transformation`),
        // while preserving `"an equal number of ... in your GY"` (`Lemnisgate!`).
        let inside_scalar_or_whose = tokens[..idx]
            .iter()
            .any(|pt| !pt.in_paren && pt.is_any_word(&["whose", "than", "between", "scales"]))
            || tokens[..idx].windows(2).any(|w| {
                !w[0].in_paren && !w[1].in_paren && w[0].is_word("equal") && w[1].is_word("to")
            });
        if inside_scalar_or_whose {
            return None;
        }
        // Exclude `"in your opponent's possession"` / `"in your possession"` when modifying object
        let window_end = frame_end.min(idx + 7);
        let has_zone_or_field = tokens[idx + 1..window_end].iter().any(|nt| {
            !nt.in_paren
                && (matches!(nt.tok, Token::Zone(_) | Token::SubType(SubTypeToken::Field))
                    || nt.is_any_word(&[
                        "field",
                        "fields",
                        "side",
                        "sides",
                        "gys",
                        "graveyards",
                        "hands",
                        "decks",
                        "possession",
                        "zone",
                        "zones",
                    ]))
        });
        if has_zone_or_field {
            let end = scan_zone_prep_phrase_end(tokens, idx + 1, frame_end);
            return Some(build_source_oblique(
                tokens,
                idx,
                end,
                effective_actor,
                clause_mentions_opponent,
            ));
        }
    }

    // 3. Partitive `"of <Zone NP>"` (e.g. `"top card of your opponent's Deck"`)
    if t.is_word("of") {
        let window_end = frame_end.min(idx + 5);
        let mut has_zone = false;
        for nt in &tokens[idx + 1..window_end] {
            if nt.in_paren {
                continue;
            }
            if matches!(
                nt.tok,
                Token::That | Token::Comma | Token::HeadCategory(_) | Token::Quoted
            ) || nt.is_any_word(&["in", "on", "from", "to", "into", "which", "who", "whose"])
            {
                break;
            }
            if matches!(
                nt.tok,
                Token::Zone(DuelZone::Deck | DuelZone::ExtraDeck | DuelZone::GY | DuelZone::Hand)
            ) || nt.is_any_word(&["deck", "decks", "gy", "graveyard", "hand", "field"])
            {
                has_zone = true;
                break;
            }
        }
        if has_zone {
            let end = scan_zone_prep_phrase_end(tokens, idx + 1, frame_end);
            return Some(build_source_oblique(
                tokens,
                idx,
                end,
                effective_actor,
                clause_mentions_opponent,
            ));
        }
    }

    None
}

fn scan_zone_prep_phrase_end(tokens: &[SpannedToken<'_>], start: usize, frame_end: usize) -> usize {
    let is_zone_like = |nt: &SpannedToken<'_>| -> bool {
        matches!(
            nt.tok,
            Token::Zone(_) | Token::SubType(SubTypeToken::Field | SubTypeToken::Pendulum)
        ) || nt.is_any_word(&[
            "field",
            "fields",
            "gys",
            "graveyards",
            "hands",
            "decks",
            "zone",
            "zones",
        ])
    };

    let mut cur = start;
    let mut seen_zone = false;
    while cur < frame_end {
        let t = &tokens[cur];
        if t.in_paren {
            cur += 1;
            continue;
        }
        if is_zone_like(t) {
            seen_zone = true;
        }
        if t.tok == Token::Comma {
            // Continue across a comma only when part of a zone list (`from your hand, Deck, or GY` / `from your hand, face-up field, or GY`)
            let next_win = &tokens[(cur + 1).min(frame_end)..frame_end.min(cur + 5)];
            let mut next_is_zone_list = false;
            let mut saw_coord_after_comma = false;
            for nt in next_win {
                if nt.in_paren {
                    continue;
                }
                if is_zone_like(nt)
                    || (saw_coord_after_comma && nt.is_any_word(&["in", "on", "from"]))
                {
                    next_is_zone_list = true;
                    break;
                }
                if matches!(nt.tok, Token::Or | Token::And | Token::AndOr) {
                    saw_coord_after_comma = true;
                    continue;
                }
                if nt.is_any_word(&[
                    "your",
                    "their",
                    "the",
                    "either",
                    "both",
                    "each",
                    "opponent's",
                    "player's",
                    "players'",
                    "owner's",
                    "face-up",
                    "face-down",
                ]) {
                    continue;
                }
                break;
            }
            if next_is_zone_list {
                cur += 1;
                continue;
            }
            break;
        }
        // If we already consumed a zone (`to your hand`) and hit a shifted direct object start (`1 "Noble Arms" card`, `any number of "ZW -" Monster Cards`), stop here
        let is_shifted_obj_quantifier = matches!(
            t.tok,
            Token::Number(_) | Token::UpToKw | Token::AllKw | Token::Quoted
        ) || (t.is_word("any")
            && tokens
                .get(cur + 1)
                .is_some_and(|n1| !n1.in_paren && n1.is_word("number")));
        if seen_zone
            && is_shifted_obj_quantifier
            && (matches!(t.tok, Token::Number(_) | Token::UpToKw)
                || !tokens[cur.saturating_sub(1)].is_any_word(&["or", "and", "of"]))
        {
            break;
        }
        if matches!(t.tok, Token::Except | Token::Including | Token::Using)
            || t.is_word("instead")
            || is_scalar_or_comparison_start_at(tokens, cur, start, frame_end)
            || is_duration_or_timing_start_at(tokens, cur, frame_end)
            || match_recipient_oblique_at(tokens, cur, frame_end).is_some()
            || is_infinitive_purpose_start_at(tokens, cur, frame_end)
            || (seen_zone && is_trailing_condition_guard_at(tokens, cur, frame_end))
        {
            break;
        }
        if match_role_or_state_oblique_at(tokens, cur, frame_end).is_some()
            && !t.is_any_word(&["face-up", "face-down"])
        {
            break;
        }
        if cur > start {
            let is_coord_set_zone = t.is_word("set")
                && matches!(tokens[cur - 1].tok, Token::Or | Token::And | Token::AndOr)
                && tokens
                    .get(cur + 1)
                    .is_some_and(|n| !n.in_paren && n.is_any_word(&["on", "in"]));
            if is_explicit_relative_that_at(tokens, cur, frame_end)
                || (!is_coord_set_zone
                    && match_participial_passive_head_at(tokens, cur, frame_end).is_some())
                || t.is_any_word(&["whose", "where", "which", "who", "by"])
            {
                break;
            }
            // Stop at the start of a new preposition (`to`, `into`, `onto`, `from`, `in`, `on`)
            // unless preceded by `or` / `and` / `and/or` (`"on the field or in either GY"`,
            // `"from your hand or Set on your field"`).
            let prev_is_coord =
                matches!(tokens[cur - 1].tok, Token::Or | Token::And | Token::AndOr)
                    || (cur >= 2
                        && tokens[cur - 1].is_any_word(&["face-up", "face-down", "set"])
                        && matches!(tokens[cur - 2].tok, Token::Or | Token::And | Token::AndOr));
            if !prev_is_coord {
                if crate::query::is_destination_to_transition(tokens, cur)
                    || t.is_any_word(&["from", "into", "onto"])
                {
                    break;
                }
                if t.is_any_word(&["in", "on"]) {
                    // Allow `"in any order"` inside `"on the bottom of your Deck in any order"`
                    let is_in_any_order = t.is_word("in")
                        && tokens.get(cur + 1).is_some_and(|n1| n1.is_word("any"))
                        && tokens.get(cur + 2).is_some_and(|n2| n2.is_word("order"));
                    if !is_in_any_order {
                        break;
                    }
                }
            }
        }
        cur += 1;
    }
    cur
}

fn build_source_oblique(
    tokens: &[SpannedToken<'_>],
    start: usize,
    end: usize,
    effective_actor: ClauseActor,
    clause_mentions_opponent: bool,
) -> ObliqueChunk {
    let mut has_hand = false;
    let mut has_extra = false;
    let mut has_deck = false;
    let mut has_gy = false;
    let mut has_banished = false;
    let mut has_st_zone = false;
    let mut has_monster_zone = false;
    let mut has_field = false;
    let mut is_disjunctive = false;

    for idx in start..end {
        let t = &tokens[idx];
        if t.in_paren && !tokens[start].in_paren {
            continue;
        }
        if !t.in_paren && matches!(t.tok, Token::Or | Token::AndOr) {
            is_disjunctive = true;
        }
        match t.tok {
            Token::Zone(DuelZone::Hand) => has_hand = true,
            Token::Zone(DuelZone::ExtraDeck) => has_extra = true,
            Token::Zone(DuelZone::Deck) => has_deck = true,
            Token::Zone(DuelZone::GY) => has_gy = true,
            Token::Zone(DuelZone::Banished) => {
                let preceded_by_diff_or_same = tokens[idx.saturating_sub(5)..idx]
                    .iter()
                    .any(|pt| pt.is_any_word(&["different", "same"]));
                if !preceded_by_diff_or_same {
                    has_banished = true;
                }
            }
            Token::ActionVerb(ActionVerbToken::Banish)
                if t.slice
                    .get(..7)
                    .is_some_and(|p| p.eq_ignore_ascii_case("removed")) =>
            {
                has_banished = true;
            }
            Token::Zone(DuelZone::SpellTrapZone) => has_st_zone = true,
            Token::Zone(DuelZone::MonsterZone) => has_monster_zone = true,
            Token::SubType(SubTypeToken::Field) => {
                let is_field_spell = tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.tok == Token::HeadCategory(HeadCategory::Spell))
                    || (tokens.get(idx + 1).is_some_and(|n| {
                        !n.in_paren && matches!(n.tok, Token::Or | Token::AndOr | Token::Comma)
                    }) && tokens[idx + 2..].iter().take(4).any(|nt| {
                        !nt.in_paren && nt.tok == Token::HeadCategory(HeadCategory::Spell)
                    }));
                if !is_field_spell {
                    let preceded_by_st = tokens[..idx]
                        .iter()
                        .any(|p| p.tok == Token::HeadCategory(HeadCategory::SpellOrTrap));
                    if preceded_by_st {
                        has_st_zone = true;
                    } else {
                        has_field = true;
                    }
                }
            }
            _ => {
                if t.is_any_word(&["gys", "graveyards"]) {
                    has_gy = true;
                } else if t.is_any_word(&["hands"]) {
                    has_hand = true;
                } else if t.is_any_word(&["decks"]) {
                    has_deck = true;
                } else if t.is_any_word(&["fields"]) {
                    has_field = true;
                } else if t.slice.eq_ignore_ascii_case("control")
                    || t.slice.eq_ignore_ascii_case("controls")
                {
                    let has_monster_head = tokens[..idx]
                        .iter()
                        .any(|p| p.tok == Token::HeadCategory(HeadCategory::Monster));
                    let has_st_head = tokens[..idx].iter().any(|p| {
                        matches!(
                            p.tok,
                            Token::HeadCategory(HeadCategory::Spell | HeadCategory::Trap)
                        )
                    });
                    if has_st_head && !has_monster_head {
                        has_st_zone = true;
                    } else if has_monster_head {
                        has_monster_zone = true;
                    } else {
                        has_field = true;
                    }
                }
            }
        }
    }

    let mut zones = Vec::new();
    if has_hand {
        zones.push(DuelZone::Hand);
    }
    if has_deck {
        zones.push(DuelZone::Deck);
    }
    if has_extra {
        zones.push(DuelZone::ExtraDeck);
    }
    if has_gy {
        zones.push(DuelZone::GY);
    }
    if has_banished {
        zones.push(DuelZone::Banished);
    }
    if has_st_zone {
        zones.push(DuelZone::SpellTrapZone);
    } else if has_monster_zone && !has_field {
        zones.push(DuelZone::MonsterZone);
    } else if has_field {
        zones.push(DuelZone::Field);
    }

    let sig = scan_phrase_controller_signals(
        tokens,
        start,
        end,
        &[],
        effective_actor,
        clause_mentions_opponent,
        false,
    );
    let ctrl = {
        let c = sig.resolve(true);
        c.is_specified().then_some(c)
    };

    ObliqueChunk {
        span: TokenRange::new(start, end),
        role: ObliqueRole::Source {
            zones,
            controller: ctrl,
            is_disjunctive,
        },
    }
}

fn match_contact_relative_clause(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    limit: usize,
    effective_actor: ClauseActor,
    clause_mentions_opponent: bool,
) -> Option<(usize, Option<TargetController>)> {
    if idx >= limit || tokens[idx].in_paren {
        return None;
    }
    let t = &tokens[idx];

    // 1. `"you [currently] control / controlled / drew"`
    if t.is_word("you") {
        if let Some(n1) = tokens.get(idx + 1).filter(|_| idx + 1 < limit) {
            if !n1.in_paren && n1.is_any_word(&["control", "controlled", "drew", "own"]) {
                return Some((idx + 2, Some(TargetController::SelfControl)));
            }
            if !n1.in_paren
                && n1.is_word("currently")
                && tokens
                    .get(idx + 2)
                    .filter(|_| idx + 2 < limit)
                    .is_some_and(|n2| !n2.in_paren && n2.is_any_word(&["control", "controlled"]))
            {
                return Some((idx + 3, Some(TargetController::SelfControl)));
            }
        }
    }

    // 2. `"your/the opponent [currently] controls / controlled"`
    if t.is_any_word(&["your", "the"])
        && tokens
            .get(idx + 1)
            .filter(|_| idx + 1 < limit)
            .is_some_and(|n1| !n1.in_paren && n1.is_word("opponent"))
    {
        if let Some(n2) = tokens.get(idx + 2).filter(|_| idx + 2 < limit) {
            if !n2.in_paren && n2.is_any_word(&["controls", "controlled", "owns"]) {
                return Some((idx + 3, Some(TargetController::OpponentControl)));
            }
            if !n2.in_paren
                && n2.is_word("currently")
                && tokens
                    .get(idx + 3)
                    .filter(|_| idx + 3 < limit)
                    .is_some_and(|n3| !n3.in_paren && n3.is_any_word(&["controls", "controlled"]))
            {
                return Some((idx + 4, Some(TargetController::OpponentControl)));
            }
        }
    }

    // 3. `"they [currently] control / controlled"`
    if t.is_word("they") {
        let _ = clause_mentions_opponent;
        let ctrl = if effective_actor == ClauseActor::Both {
            Some(TargetController::Either)
        } else {
            Some(TargetController::OpponentControl)
        };
        if let Some(n1) = tokens.get(idx + 1).filter(|_| idx + 1 < limit) {
            if !n1.in_paren && n1.is_any_word(&["control", "controlled", "drew"]) {
                return Some((idx + 2, ctrl));
            }
            if !n1.in_paren
                && n1.is_word("currently")
                && tokens
                    .get(idx + 2)
                    .filter(|_| idx + 2 < limit)
                    .is_some_and(|n2| !n2.in_paren && n2.is_any_word(&["control", "controlled"]))
            {
                return Some((idx + 3, ctrl));
            }
        }
    }

    // 4. `"this card/monster [currently] points/pointed to"`
    if t.is_word("this")
        && tokens
            .get(idx + 1)
            .filter(|_| idx + 1 < limit)
            .is_some_and(|n1| !n1.in_paren && n1.is_any_word(&["card", "monster"]))
        && tokens
            .get(idx + 2)
            .filter(|_| idx + 2 < limit)
            .is_some_and(|n2| !n2.in_paren && n2.is_any_word(&["points", "pointed"]))
        && tokens
            .get(idx + 3)
            .filter(|_| idx + 3 < limit)
            .is_some_and(|n3| !n3.in_paren && n3.is_word("to"))
    {
        return Some((idx + 4, None));
    }

    None
}

fn object_slice_has_head_noun(tokens: &[SpannedToken<'_>], start: usize, end: usize) -> bool {
    let bound = end.min(tokens.len());
    for i in start..bound {
        let t = &tokens[i];
        if t.in_paren {
            continue;
        }
        if t.tok == Token::HeadCategory(HeadCategory::Tribute)
            && tokens
                .get(i + 1)
                .is_some_and(|n| n.is_any_word(&["summoned", "summon"]))
        {
            continue;
        }
        if matches!(t.tok, Token::HeadCategory(_) | Token::Quoted)
            || t.is_any_word(&[
                "monster",
                "monsters",
                "card",
                "cards",
                "spell",
                "spells",
                "trap",
                "traps",
                "token",
                "tokens",
                "material",
                "materials",
                "effect",
                "effects",
            ])
        {
            return true;
        }
    }
    false
}

fn match_participial_passive_head_at(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    frame_end: usize,
) -> Option<usize> {
    if idx >= frame_end || tokens[idx].in_paren {
        return None;
    }
    let t = &tokens[idx];
    let part_end = if (matches!(
        t.tok,
        Token::ActionVerb(
            ActionVerbToken::SpecialSummon
                | ActionVerbToken::NormalSummon
                | ActionVerbToken::ExtraSummon
        )
    ) && crate::query::contains_ignore_ascii_case(t.slice, "summoned"))
        || t.is_any_word(&[
            "summoned",
            "summoned/set",
            "sent",
            "banished",
            "destroyed",
            "changed",
            "flipped",
            "equipped",
            "placed",
            "targeted",
            "created",
            "discarded",
            "tributed",
            "detached",
        ]) {
        idx + 1
    } else if t.is_any_word(&[
        "special", "normal", "flip", "ritual", "fusion", "synchro", "xyz", "pendulum", "link",
        "tribute",
    ]) && tokens.get(idx + 1).is_some_and(|n1| {
        !n1.in_paren
            && (n1.is_any_word(&["summoned", "summoned/set"])
                || crate::query::contains_ignore_ascii_case(n1.slice, "summoned"))
    }) {
        idx + 2
    } else {
        return None;
    };

    let next = tokens
        .get(part_end)
        .filter(|nt| !nt.in_paren && part_end < frame_end)?;
    let has_valid_complement = next.is_any_word(&[
        "from",
        "to",
        "into",
        "onto",
        "in",
        "on",
        "by",
        "with",
        "as",
        "during",
        "face-up",
        "face-down",
        "there",
    ]) || (next.is_any_word(&["this", "that"])
        && tokens.get(part_end + 1).is_some_and(|n2| {
            !n2.in_paren && n2.is_any_word(&["turn", "way", "battle", "phase", "effect", "card"])
        }));

    has_valid_complement.then_some(part_end)
}

fn is_explicit_relative_that_at(tokens: &[SpannedToken<'_>], idx: usize, frame_end: usize) -> bool {
    if idx >= frame_end || tokens[idx].in_paren || tokens[idx].tok != Token::That {
        return false;
    }
    if matches_demonstrative_np_at(tokens, idx, frame_end) {
        return false;
    }
    let Some(n) = tokens.get(idx + 1).filter(|nt| !nt.in_paren) else {
        return false;
    };
    n.is_any_word(&[
        "is",
        "are",
        "was",
        "were",
        "has",
        "have",
        "had",
        "can",
        "cannot",
        "can't",
        "must",
        "may",
        "did",
        "does",
        "do",
        "will",
        "would",
        "battled",
        "battles",
        "attacked",
        "attacks",
        "destroyed",
        "destroys",
        "inflicted",
        "inflicts",
        "activated",
        "activates",
        "sent",
        "sends",
        "banished",
        "banishes",
        "summoned",
        "summons",
        "declared",
        "moved",
        "left",
        "leaves",
        "flipped",
        "changed",
        "tributed",
        "discarded",
        "detached",
        "equipped",
        "targeted",
        "used",
    ]) || (matches!(
        n.tok,
        Token::ActionVerb(
            ActionVerbToken::SpecialSummon
                | ActionVerbToken::NormalSummon
                | ActionVerbToken::ExtraSummon
        )
    ) && crate::query::contains_ignore_ascii_case(n.slice, "summoned"))
}

fn is_coordinated_second_object_np_at(
    tokens: &[SpannedToken<'_>],
    conj_idx: usize,
    mod_start: usize,
    frame_end: usize,
) -> bool {
    if conj_idx <= mod_start || conj_idx + 1 >= frame_end {
        return false;
    }
    let ct = &tokens[conj_idx];
    if ct.in_paren || !matches!(ct.tok, Token::And | Token::Or | Token::AndOr) {
        return false;
    }
    let prev = &tokens[conj_idx - 1];
    if matches!(prev.tok, Token::Number(_))
        || prev.is_any_word(&["more", "less", "fewer", "equal", "between", "battle"])
    {
        return false;
    }
    let Some(n1) = tokens.get(conj_idx + 1).filter(|nt| !nt.in_paren) else {
        return false;
    };
    let starts_quantified_np = if matches!(n1.tok, Token::Number(_) | Token::UpToKw | Token::AllKw)
    {
        !tokens.get(conj_idx + 2).is_some_and(|n2| {
            n2.is_word("or")
                && tokens
                    .get(conj_idx + 3)
                    .is_some_and(|n3| n3.is_any_word(&["more", "less", "fewer"]))
        })
    } else if n1.is_any_word(&["a", "an", "another"]) {
        !tokens
            .get(conj_idx + 2)
            .is_some_and(|n2| n2.is_any_word(&["card", "monster", "spell", "trap"]))
            || !tokens
                .get(conj_idx + 3)
                .is_some_and(|n3| n3.is_any_word(&["effect", "effects", "activation"]))
    } else {
        false
    };
    if !starts_quantified_np {
        return false;
    }
    object_slice_has_head_noun(tokens, conj_idx + 1, frame_end.min(conj_idx + 7))
}

#[allow(clippy::too_many_arguments)]
fn resolve_modifier_controller_signals(
    tokens: &[SpannedToken<'_>],
    start: usize,
    end: usize,
    kind: ModifierKind,
    effective_actor: ClauseActor,
    clause_mentions_opponent: bool,
    allow_generic_field: bool,
) -> Option<TargetController> {
    if start >= end || start >= tokens.len() {
        return None;
    }
    if tokens[start].is_word("whose") {
        return None;
    }
    let mut scan_end = end.min(tokens.len());
    if matches!(
        kind,
        ModifierKind::RelativeClause | ModifierKind::ParticipialPassive
    ) {
        for k in (start + 1)..scan_end {
            let tk = &tokens[k];
            if tk.in_paren {
                continue;
            }
            if tk.is_any_word(&["by", "with", "against", "than", "as"])
                && !tokens[k - 1].is_any_word(&["controlled", "owned"])
            {
                scan_end = k;
                break;
            }
            if k == start + 1
                && tokens[start].tok == Token::That
                && tk.is_any_word(&[
                    "battled",
                    "battles",
                    "attacked",
                    "attacks",
                    "destroyed",
                    "destroys",
                    "inflicted",
                    "inflicts",
                ])
            {
                scan_end = k;
                break;
            }
        }
    }
    if start >= scan_end {
        return None;
    }
    let mut sig = scan_phrase_controller_signals(
        tokens,
        start,
        scan_end,
        &[],
        effective_actor,
        clause_mentions_opponent,
        false,
    );
    // Rescue explicit GY / banishment location phrases trailing a stopped `"by ..."` modifier
    // (e.g., `"that was destroyed by battle and sent to your GY this turn"`).
    if scan_end < end.min(tokens.len()) {
        let bound = end.min(tokens.len());
        let mut loc_start: Option<usize> = None;
        for k in scan_end..bound {
            if tokens[k].in_paren {
                continue;
            }
            if tokens[k].is_word("sent")
                && tokens
                    .get(k + 1)
                    .is_some_and(|n| !n.in_paren && n.is_word("to"))
                && tokens[k + 2..bound.min(k + 6)].iter().any(|zt| {
                    !zt.in_paren && matches!(zt.tok, Token::Zone(DuelZone::GY | DuelZone::Banished))
                })
            {
                loc_start = Some(k + 2);
                break;
            }
            if tokens[k].is_word("in")
                && tokens[k + 1..bound.min(k + 5)].iter().any(|zt| {
                    !zt.in_paren && matches!(zt.tok, Token::Zone(DuelZone::GY | DuelZone::Banished))
                })
            {
                loc_start = Some(k + 1);
                break;
            }
        }
        if let Some(ls) = loc_start {
            let loc_sig = scan_phrase_controller_signals(
                tokens,
                ls,
                bound,
                &[],
                effective_actor,
                clause_mentions_opponent,
                false,
            );
            sig.merge(loc_sig);
        }
    }
    let c = sig.resolve(allow_generic_field);
    c.is_specified().then_some(c)
}

fn is_subordinate_relative_clause_modifier(tokens: &[SpannedToken<'_>], m: &ModifierChunk) -> bool {
    if m.kind != ModifierKind::RelativeClause {
        return false;
    }
    let s = m.span.start as usize;
    s < tokens.len()
        && (tokens[s].tok == Token::That
            || tokens[s].is_any_word(&["whose", "where", "which", "who"]))
}

/// Returns `true` when `m` is a comparative property filter (e.g., `"with the same name as that card"`,
/// `"with that same original name"`, `"with lower ATK than that monster"`, `"whose name is the same as that card's"`)
/// modifying a head NP rather than making the head NP itself anaphoric.
fn is_comparative_property_modifier(tokens: &[SpannedToken<'_>], m: &ModifierChunk) -> bool {
    let s = m.span.start as usize;
    let e = (m.span.end as usize).min(tokens.len());
    if s >= e {
        return false;
    }
    let slice = &tokens[s..e];
    let has_comparative_word = slice.iter().any(|t| {
        !t.in_paren
            && t.is_any_word(&[
                "same",
                "different",
                "equal",
                "equals",
                "lower",
                "higher",
                "less",
                "greater",
            ])
    });
    if !has_comparative_word {
        return false;
    }
    match m.kind {
        ModifierKind::Prepositional => slice[0].tok == Token::With || slice[0].is_word("of"),
        ModifierKind::RelativeClause => is_subordinate_relative_clause_modifier(tokens, m),
        _ => false,
    }
}

fn match_post_nominal_object_modifier_at(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    obj_start: Option<usize>,
    frame_end: usize,
    effective_actor: ClauseActor,
    clause_mentions_opponent: bool,
) -> Option<ModifierChunk> {
    if idx >= frame_end || tokens[idx].in_paren {
        return None;
    }

    // 1. Contact relative clause (`you control`, `your opponent currently controls`, `they control`, `this card points to`)
    if let Some((rel_end, ctrl)) = match_contact_relative_clause(
        tokens,
        idx,
        frame_end,
        effective_actor,
        clause_mentions_opponent,
    ) {
        return Some(ModifierChunk {
            span: TokenRange::new(idx, rel_end),
            kind: ModifierKind::RelativeClause,
            controller: ctrl,
            anaphora: detect_anaphora_in_range(tokens, idx, rel_end, &[]),
        });
    }

    let t = &tokens[idx];

    // 2. `except ...`
    if t.tok == Token::Except {
        let mut end = idx + 1;
        while end < frame_end {
            let ct = &tokens[end];
            if !ct.in_paren {
                if ct.tok == Token::Comma {
                    // Continue across a comma only when part of a quoted card/archetype list `except "A", "B", or "C"`
                    let next_is_quoted_or_conj = tokens.get(end + 1).is_some_and(|n1| {
                        n1.tok == Token::Quoted
                            || (matches!(n1.tok, Token::Or | Token::And)
                                && tokens
                                    .get(end + 2)
                                    .is_some_and(|n2| n2.tok == Token::Quoted))
                    });
                    if !next_is_quoted_or_conj {
                        break;
                    }
                } else if !(end == idx + 1
                    && ct.is_any_word(&["during", "in", "on", "from", "by", "until"]))
                    && (ct.is_any_word(&[
                        "from", "to", "into", "onto", "in", "on", "as", "until", "unless",
                        "during", "equal", "equals", "but",
                    ]) || ct.tok == Token::Including)
                {
                    break;
                }
            }
            end += 1;
        }
        return Some(ModifierChunk {
            span: TokenRange::new(idx, end),
            kind: ModifierKind::ExclusionExcept,
            controller: None,
            anaphora: AnaphoraKind::None,
        });
    }

    // 3. `including ...`
    if t.tok == Token::Including {
        let mut end = idx + 1;
        while end < frame_end {
            let ct = &tokens[end];
            if !ct.in_paren
                && (ct.tok == Token::Comma
                    || ct.tok == Token::Except
                    || ct.is_any_word(&[
                        "from", "to", "into", "onto", "as", "until", "unless", "during", "equal",
                        "equals", "but",
                    ]))
            {
                break;
            }
            end += 1;
        }
        let sig = scan_phrase_controller_signals(
            tokens,
            idx + 1,
            end,
            &[],
            effective_actor,
            clause_mentions_opponent,
            false,
        );
        let ctrl = {
            let c = sig.resolve(false);
            c.is_specified().then_some(c)
        };
        return Some(ModifierChunk {
            span: TokenRange::new(idx, end),
            kind: ModifierKind::IncludingClause,
            controller: ctrl,
            anaphora: detect_anaphora_in_range(tokens, idx + 1, end, &[]),
        });
    }

    // 4. Explicit relative clauses (`that is/was/has/battled/...`, `whose ...`, `where ...`, `which ...`, `who ...`)
    //    and post-nominal `ModifierKind::ParticipialPassive` (`Special Summoned from the Extra Deck`, `sent to the GY this turn`, `changed to Defense Position by this effect`)
    let is_explicit_rel = is_explicit_relative_that_at(tokens, idx, frame_end)
        || t.is_any_word(&["whose", "where", "which", "who"]);
    let participial_end = if !is_explicit_rel
        && obj_start.is_some_and(|o_start| object_slice_has_head_noun(tokens, o_start, idx))
    {
        match_participial_passive_head_at(tokens, idx, frame_end)
    } else {
        None
    };

    if is_explicit_rel || participial_end.is_some() {
        let kind = if is_explicit_rel {
            ModifierKind::RelativeClause
        } else {
            ModifierKind::ParticipialPassive
        };
        let is_whose = t.is_word("whose");
        let mut end = participial_end.unwrap_or(idx + 1);
        while end < frame_end {
            let ct = &tokens[end];
            if !ct.in_paren {
                let is_rel_internal_during = ct.is_word("during")
                    && tokens[idx..end].iter().any(|rt| {
                        !rt.in_paren
                            && (rt.is_any_word(&[
                                "was",
                                "were",
                                "had",
                                "has",
                                "have",
                                "destroyed",
                                "sent",
                                "banished",
                                "summoned",
                                "discarded",
                                "tributed",
                                "inflicted",
                                "activated",
                            ]) || is_participle_before_prep(rt))
                    });
                let is_rel_internal_comparison = is_explicit_rel
                    && ((is_whose && ct.is_any_word(&["equal", "equals", "than"]))
                        || (ct.is_word("than")
                            && tokens[idx..end].iter().any(|rt| {
                                !rt.in_paren
                                    && rt.is_any_word(&[
                                        "lower", "higher", "less", "greater", "more", "fewer",
                                    ])
                            })));
                let is_rel_zone_list_comma = ct.tok == Token::Comma
                    && is_explicit_rel
                    && tokens[idx..end]
                        .iter()
                        .any(|rt| !rt.in_paren && matches!(rt.tok, Token::Zone(_)))
                    && {
                        let mut saw_zone = false;
                        for nt in &tokens[(end + 1).min(frame_end)..frame_end.min(end + 5)] {
                            if nt.in_paren {
                                continue;
                            }
                            if matches!(
                                nt.tok,
                                Token::Zone(_) | Token::SubType(SubTypeToken::Field)
                            ) || nt.is_any_word(&[
                                "field",
                                "fields",
                                "gys",
                                "graveyards",
                                "hands",
                                "decks",
                                "banished",
                                "banishment",
                                "zone",
                                "zones",
                            ]) {
                                saw_zone = true;
                                break;
                            }
                            if matches!(nt.tok, Token::Or | Token::And | Token::AndOr)
                                || nt.is_any_word(&[
                                    "your",
                                    "their",
                                    "the",
                                    "either",
                                    "both",
                                    "each",
                                    "opponent's",
                                    "face-up",
                                    "face-down",
                                    "in",
                                    "on",
                                    "from",
                                ])
                            {
                                continue;
                            }
                            break;
                        }
                        saw_zone
                    };
                if (ct.tok == Token::Comma && !is_rel_zone_list_comma)
                    || ct.tok == Token::Period
                    || matches!(ct.tok, Token::Except | Token::Including | Token::Using)
                    || (ct.is_word("instead")
                        && tokens.get(end + 1).is_some_and(|n| n.is_word("of")))
                    || is_infinitive_purpose_start_at(tokens, end, frame_end)
                    || (!is_rel_internal_during
                        && is_duration_or_timing_start_at(tokens, end, frame_end))
                    || (!is_rel_internal_comparison
                        && is_scalar_or_comparison_start_at(tokens, end, idx, frame_end))
                    || (match_recipient_oblique_at(tokens, end, frame_end).is_some()
                        && !is_prep_governed_by_participle_in_span(tokens, idx, end))
                    || is_coordinated_second_object_np_at(tokens, end, idx, frame_end)
                {
                    break;
                }
                if kind == ModifierKind::ParticipialPassive
                    && (match_contact_relative_clause(
                        tokens,
                        end,
                        frame_end,
                        effective_actor,
                        clause_mentions_opponent,
                    )
                    .is_some()
                        || is_explicit_relative_that_at(tokens, end, frame_end)
                        || ct.is_any_word(&["whose", "where", "which", "who"]))
                {
                    break;
                }
                let next_has_zone_or_pos = tokens[(end + 1).min(frame_end)..frame_end.min(end + 5)]
                    .iter()
                    .any(|zt| {
                        matches!(zt.tok, Token::Zone(_) | Token::SubType(SubTypeToken::Field))
                            || zt.is_any_word(&[
                                "position",
                                "positions",
                                "field",
                                "fields",
                                "gys",
                                "graveyards",
                                "hands",
                                "decks",
                            ])
                    });
                if ct.is_any_word(&["from", "to", "into", "onto"]) && next_has_zone_or_pos {
                    if !is_prep_governed_by_participle_in_span(tokens, idx, end) {
                        break;
                    }
                } else if ct.is_any_word(&["in", "on"]) && next_has_zone_or_pos {
                    let keep_in_on = tokens.get(end.wrapping_sub(1)).is_some_and(|pt| {
                        is_participle_before_prep(pt)
                            || pt.is_any_word(&["is", "are", "was", "were", "be", "been"])
                    }) || (is_explicit_rel
                        && (is_whose
                            || tokens[idx..end].iter().any(|rt| {
                                !rt.in_paren
                                    && rt.is_any_word(&["same", "as", "than", "equal", "equals"])
                            })));
                    if !keep_in_on {
                        break;
                    }
                }
            }
            end += 1;
        }
        let ctrl = resolve_modifier_controller_signals(
            tokens,
            idx,
            end,
            kind,
            effective_actor,
            clause_mentions_opponent,
            false,
        );
        return Some(ModifierChunk {
            span: TokenRange::new(idx, end),
            kind,
            controller: ctrl,
            anaphora: detect_anaphora_in_range(tokens, idx, end, &[]),
        });
    }

    None
}

#[allow(clippy::too_many_arguments)]
fn scan_duration_or_timing_end(
    tokens: &[SpannedToken<'_>],
    start: usize,
    verb_end: usize,
    frame_end: usize,
    has_place_verb: bool,
    has_place_or_summon_verb: bool,
    effective_actor: ClauseActor,
    clause_mentions_opponent: bool,
) -> usize {
    let first = &tokens[start];
    let is_clause_level = first.is_any_word(&["but", "unless", "so"]);
    let mut cur = if first.is_any_word(&["for", "at"]) {
        (start + 4).min(frame_end)
    } else {
        (start + 1).min(frame_end)
    };
    while cur < frame_end {
        let t = &tokens[cur];
        if t.in_paren {
            cur += 1;
            continue;
        }
        if t.tok == Token::Period
            || is_scalar_or_comparison_start_at(tokens, cur, verb_end, frame_end)
            || (t.tok == Token::Comma
                && tokens
                    .get(cur + 1)
                    .is_some_and(|n| matches!(n.tok, Token::And | Token::Conjunction(_))))
        {
            break;
        }
        if !is_clause_level {
            if t.tok == Token::Comma
                || matches!(t.tok, Token::Except | Token::Including | Token::Using)
                || (t.is_word("instead") && tokens.get(cur + 1).is_some_and(|n| n.is_word("of")))
                || match_recipient_oblique_at(tokens, cur, frame_end).is_some()
                || match_role_or_state_oblique_at(tokens, cur, frame_end).is_some()
                || is_infinitive_purpose_start_at(tokens, cur, frame_end)
                || match_destination_oblique_at(
                    tokens,
                    cur,
                    frame_end,
                    has_place_verb,
                    has_place_or_summon_verb,
                    effective_actor,
                    clause_mentions_opponent,
                )
                .is_some()
            {
                break;
            }
            let next_has_zone = tokens[cur + 1..frame_end.min(cur + 5)].iter().any(|zt| {
                matches!(zt.tok, Token::Zone(_))
                    || zt.is_any_word(&["field", "fields", "gys", "graveyards", "hands", "decks"])
            });
            if (t.is_word("from")
                || (t.is_word("directly")
                    && tokens.get(cur + 1).is_some_and(|n| n.is_word("from"))))
                && next_has_zone
            {
                break;
            }
        }
        cur += 1;
    }
    cur
}

fn parse_frame_object_and_obliques(
    tokens: &[SpannedToken<'_>],
    frame_start: usize,
    verb_end: usize,
    frame_end: usize,
    effective_actor: ClauseActor,
    clause_mentions_opponent: bool,
) -> (Option<ObjectChunk>, Vec<ObliqueChunk>) {
    if verb_end >= frame_end {
        return (None, Vec::new());
    }

    let (has_place_verb, has_place_or_summon_verb) =
        frame_has_place_or_summon_verb(tokens, frame_start, verb_end);

    let mut obliques: Vec<ObliqueChunk> = Vec::new();
    let mut extraposed_modifiers: Vec<ModifierChunk> = Vec::new();

    // 1. Scan for parenthetical `(from ...)` source obliques and parenthetical duration obliques
    //    (`(until ...)`, `(for the rest of ...)`, `(these effects last until ...)`) anywhere in `frame_start..frame_end`.
    let mut p_idx = frame_start;
    while p_idx < frame_end {
        if tokens[p_idx].in_paren && tokens[p_idx].is_word("from") {
            let p_start = p_idx;
            let mut p_end = p_idx + 1;
            while p_end < frame_end && tokens[p_end].in_paren {
                p_end += 1;
            }
            obliques.push(build_source_oblique(
                tokens,
                p_start,
                p_end,
                effective_actor,
                clause_mentions_opponent,
            ));
            p_idx = p_end;
        } else if tokens[p_idx].in_paren
            && (tokens[p_idx].is_word("until")
                || (tokens[p_idx].is_word("for")
                    && tokens
                        .get(p_idx + 1)
                        .is_some_and(|n1| n1.in_paren && n1.is_word("the"))
                    && tokens
                        .get(p_idx + 2)
                        .is_some_and(|n2| n2.in_paren && n2.is_word("rest")))
                || (tokens[p_idx].is_any_word(&["this", "these"])
                    && tokens
                        .get(p_idx + 1)
                        .is_some_and(|n1| n1.in_paren && n1.is_any_word(&["effect", "effects"]))
                    && tokens
                        .get(p_idx + 2)
                        .is_some_and(|n2| n2.in_paren && n2.is_any_word(&["last", "lasts"]))))
        {
            let p_start = p_idx;
            let mut p_end = p_idx + 1;
            while p_end < frame_end && tokens[p_end].in_paren {
                p_end += 1;
            }
            obliques.push(ObliqueChunk {
                span: TokenRange::new(p_start, p_end),
                role: ObliqueRole::DurationOrTiming,
            });
            p_idx = p_end;
        } else {
            p_idx += 1;
        }
    }

    // 2. Scan top-level constituents in `verb_end..frame_end`
    let mut obj_start: Option<usize> = None;
    let mut obj_end: usize = verb_end;
    let mut seen_oblique = false;
    let mut cur = verb_end;

    while cur < frame_end {
        let t = &tokens[cur];
        if t.in_paren
            || matches!(
                t.tok,
                Token::LParen | Token::RParen | Token::Comma | Token::Period
            )
        {
            cur += 1;
            continue;
        }

        // Stop at subordinate replacement clauses (`"instead of sending it to the GY"`)
        // or skip standalone replacement adverb `"instead"` (`"is banished instead"`).
        if t.is_word("instead") {
            if tokens
                .get(cur + 1)
                .is_some_and(|n| !n.in_paren && n.is_word("of"))
            {
                break;
            }
            cur += 1;
            continue;
        }

        // Stop before trailing subordinate conditional guards (`"... if your opponent controls ..."`,
        // `"... while you control ..."`, `"... even if ..."`) so condition zones/controllers
        // do not leak into the main predicate's object or source obliques (`Infernal Punisher`).
        if cur > verb_end && is_trailing_condition_guard_at(tokens, cur, frame_end) {
            break;
        }

        // Check ScalarOrComparison
        if is_scalar_or_comparison_start_at(tokens, cur, verb_end, frame_end) {
            let end = scan_scalar_or_comparison_end(
                tokens,
                cur,
                frame_end,
                has_place_verb,
                has_place_or_summon_verb,
                effective_actor,
                clause_mentions_opponent,
            );
            obliques.push(ObliqueChunk {
                span: TokenRange::new(cur, end),
                role: ObliqueRole::ScalarOrComparison,
            });
            seen_oblique = true;
            cur = end;
            continue;
        }

        // Check DurationOrTiming
        if is_duration_or_timing_start_at(tokens, cur, frame_end) {
            let end = scan_duration_or_timing_end(
                tokens,
                cur,
                verb_end,
                frame_end,
                has_place_verb,
                has_place_or_summon_verb,
                effective_actor,
                clause_mentions_opponent,
            );
            obliques.push(ObliqueChunk {
                span: TokenRange::new(cur, end),
                role: ObliqueRole::DurationOrTiming,
            });
            seen_oblique = true;
            cur = end;
            continue;
        }

        // Check Post-Nominal Object Modifiers (`except ...`, `including ...`, `you control`, `your opponent currently controls`, `whose ...`, `that was ...`, `<ParticipialPassive> ...`)
        if obj_start.is_some()
            || matches!(t.tok, Token::Except | Token::Including)
            || t.is_word("where")
        {
            if let Some(mod_chunk) = match_post_nominal_object_modifier_at(
                tokens,
                cur,
                obj_start,
                frame_end,
                effective_actor,
                clause_mentions_opponent,
            ) {
                let m_end = mod_chunk.span.end as usize;
                if obj_start.is_some() && !seen_oblique {
                    obj_end = m_end;
                }
                extraposed_modifiers.push(mod_chunk);
                cur = m_end;
                continue;
            }
        }

        // Check Recipient (`to your opponent`, `to each player`, `to both players`, `to either player`)
        if let Some((rec_end, ctrl)) = match_recipient_oblique_at(tokens, cur, frame_end) {
            obliques.push(ObliqueChunk {
                span: TokenRange::new(cur, rec_end),
                role: ObliqueRole::Recipient { controller: ctrl },
            });
            seen_oblique = true;
            cur = rec_end;
            continue;
        }

        // Check RoleOrState (`as a Continuous Spell`, `as material`, `in Defense Position`, standalone `face-up`/`face-down`)
        if let Some(role_end) = match_role_or_state_oblique_at(tokens, cur, frame_end) {
            obliques.push(ObliqueChunk {
                span: TokenRange::new(cur, role_end),
                role: ObliqueRole::RoleOrState,
            });
            seen_oblique = true;
            cur = role_end;
            continue;
        }

        // Check Destination (`to/into/onto <Zone>`, `on top/bottom of <Zone>`, placement `in/on <Field/STZone>`)
        if let Some(dest_chunk) = match_destination_oblique_at(
            tokens,
            cur,
            frame_end,
            has_place_verb,
            has_place_or_summon_verb,
            effective_actor,
            clause_mentions_opponent,
        ) {
            let d_end = dest_chunk.span.end as usize;
            obliques.push(dest_chunk);
            seen_oblique = true;
            cur = d_end;
            continue;
        }

        // Check Source (`[directly] from <Zone>`, source `in/on <Zone>`, partitive `of <Zone>`)
        if let Some(src_chunk) = match_source_oblique_at(
            tokens,
            cur,
            frame_end,
            effective_actor,
            clause_mentions_opponent,
        ) {
            let s_end = src_chunk.span.end as usize;
            obliques.push(src_chunk);
            seen_oblique = true;
            cur = s_end;
            continue;
        }

        // Otherwise, if we haven't started an object yet (even after an early oblique like `"add to your hand 1 ..."`),
        // or if we haven't transitioned into obliques after starting the object, this token belongs to the Direct Object NP!
        if obj_start.is_none() {
            obj_start = Some(cur);
            obj_end = cur + 1;
            seen_oblique = false;
        } else if !seen_oblique {
            obj_end = cur + 1;
        }
        cur += 1;
    }

    let object = if let Some(o_start) = obj_start {
        Some(build_object_chunk(
            tokens,
            o_start,
            obj_end,
            extraposed_modifiers,
            effective_actor,
            clause_mentions_opponent,
        ))
    } else if !extraposed_modifiers.is_empty() {
        Some(ObjectChunk {
            span: TokenRange::new(verb_end, verb_end),
            anaphora: AnaphoraKind::None,
            relative_controller: None,
            modifiers: extraposed_modifiers,
        })
    } else {
        None
    };

    (object, obliques)
}

fn build_object_chunk(
    tokens: &[SpannedToken<'_>],
    start: usize,
    end: usize,
    mut modifiers: Vec<ModifierChunk>,
    effective_actor: ClauseActor,
    clause_mentions_opponent: bool,
) -> ObjectChunk {
    // Also check if `with ...` (non-comparison prepositional modifier like `"with 2000 or more ATK"`)
    // is inside `start..end` and record it in `modifiers`
    for idx in (start + 1)..end {
        if !tokens[idx].in_paren
            && tokens[idx].tok == Token::With
            && !modifiers.iter().any(|m| m.span.contains(idx))
        {
            let mut m_end = idx + 1;
            while m_end < end
                && !modifiers.iter().any(|m| m.span.start as usize == m_end)
                && (tokens[m_end].in_paren || tokens[m_end].tok != Token::Comma)
            {
                m_end += 1;
            }
            modifiers.push(ModifierChunk {
                span: TokenRange::new(idx, m_end),
                kind: ModifierKind::Prepositional,
                controller: None,
                anaphora: detect_anaphora_in_range(tokens, idx, m_end, &[]),
            });
            break;
        }
    }

    modifiers.sort_by_key(|m| m.span.start);

    let excluded_for_ctrl: Vec<TokenRange> = modifiers
        .iter()
        .filter(|m| {
            matches!(
                m.kind,
                ModifierKind::ExclusionExcept
                    | ModifierKind::IncludingClause
                    | ModifierKind::ParticipialPassive
            ) || is_subordinate_relative_clause_modifier(tokens, m)
        })
        .map(|m| m.span)
        .collect();

    // Resolve `relative_controller`:
    // 1. Primary contact relative clauses (`you control`, `your opponent controls`) + core head NP
    // 2. Fallback to subordinate `RelativeClause` / `ParticipialPassive` controller if no primary controller exists
    let mut primary_sig = scan_phrase_controller_signals(
        tokens,
        start,
        end,
        &excluded_for_ctrl,
        effective_actor,
        clause_mentions_opponent,
        false,
    );
    for m in &modifiers {
        if !matches!(
            m.kind,
            ModifierKind::ExclusionExcept
                | ModifierKind::IncludingClause
                | ModifierKind::ParticipialPassive
        ) && !is_subordinate_relative_clause_modifier(tokens, m)
        {
            if let Some(ctrl) = m.controller {
                primary_sig.apply_controller(ctrl);
            }
        }
    }
    let primary_ctrl = primary_sig.resolve(false);
    let relative_controller = if primary_ctrl.is_specified() {
        Some(primary_ctrl)
    } else {
        modifiers
            .iter()
            .filter(|m| {
                !matches!(
                    m.kind,
                    ModifierKind::ExclusionExcept | ModifierKind::IncludingClause
                )
            })
            .find_map(|m| m.controller)
    };

    let excluded_for_anaph: Vec<TokenRange> = modifiers
        .iter()
        .filter(|m| {
            matches!(
                m.kind,
                ModifierKind::ExclusionExcept | ModifierKind::IncludingClause
            ) || is_comparative_property_modifier(tokens, m)
        })
        .map(|m| m.span)
        .collect();
    let head_anaphora = detect_anaphora_in_range(tokens, start, end, &excluded_for_anaph);
    let anaphora = if head_anaphora.is_anaphoric() {
        head_anaphora
    } else {
        modifiers
            .iter()
            .filter(|m| {
                !matches!(
                    m.kind,
                    ModifierKind::ExclusionExcept | ModifierKind::IncludingClause
                ) && !is_comparative_property_modifier(tokens, m)
            })
            .find_map(|m| m.anaphora.is_anaphoric().then_some(m.anaphora))
            .unwrap_or(AnaphoraKind::None)
    };

    ObjectChunk {
        span: TokenRange::new(start, end),
        anaphora,
        relative_controller,
        modifiers,
    }
}

// =============================================================================
// Anaphora, Controller, and Source-Zone Signal Helpers
// =============================================================================

fn is_prenominal_demonstrative_modifier(t: &SpannedToken<'_>) -> bool {
    matches!(
        t.tok,
        Token::SubType(_)
            | Token::NonSubType(_)
            | Token::Attribute(_)
            | Token::NonAttribute(_)
            | Token::Race(_)
            | Token::NonRace(_)
            | Token::Zone(DuelZone::Banished)
    ) || t.is_any_word(&[
        "face-up",
        "face-down",
        "attack",
        "defense",
        "battle",
        "position",
        "positions",
        "special",
        "normal",
        "flip",
        "tribute",
        "ritual",
        "fusion",
        "synchro",
        "xyz",
        "link",
        "pendulum",
        "summoned",
        "set",
        "targeted",
        "chosen",
        "destroyed",
        "banished",
        "equipped",
        "revealed",
        "excavated",
        "declared",
        "negated",
        "activated",
        "other",
    ]) || (matches!(
        t.tok,
        Token::ActionVerb(
            ActionVerbToken::SpecialSummon
                | ActionVerbToken::NormalSummon
                | ActionVerbToken::ExtraSummon
                | ActionVerbToken::Set
                | ActionVerbToken::Target
                | ActionVerbToken::Destroy
                | ActionVerbToken::Banish
                | ActionVerbToken::Negate
                | ActionVerbToken::Reveal
                | ActionVerbToken::Excavate
                | ActionVerbToken::Declare
        )
    ) && (t.slice.ends_with("ed") || t.slice.eq_ignore_ascii_case("set")))
}

fn is_demonstrative_head_noun(t: &SpannedToken<'_>) -> bool {
    matches!(t.tok, Token::HeadCategory(_))
        || t.is_any_word(&[
            "target",
            "targets",
            "targeted",
            "monster",
            "monsters",
            "card",
            "cards",
            "spell",
            "spells",
            "trap",
            "traps",
            "spell/trap",
            "token",
            "tokens",
            "chosen",
            "destroyed",
        ])
}

fn matches_demonstrative_np_at(tokens: &[SpannedToken<'_>], idx: usize, end: usize) -> bool {
    let t = &tokens[idx];
    if t.tok != Token::That && !t.is_any_word(&["those", "these"]) {
        return false;
    }
    let mut cur = idx + 1;
    while cur < end && cur < idx + 6 {
        let nt = &tokens[cur];
        if nt.in_paren {
            cur += 1;
            continue;
        }
        // Possessive `"that monster's"` / `"that target's"` is `PossessiveItsTheir`, not `DemonstrativeThatThose`
        if nt.slice.ends_with("'s") || nt.slice.ends_with("s'") {
            return false;
        }
        // Reject relative-clause verb `"that target(s) <object>"` (e.g. `"Spell/Trap effects
        // that target 1 Machine monster"`): when `"target"`/`"targets"` immediately follows `that`
        // and precedes an object-NP starter (number/determiner/card-category/quoted name), it is a
        // transitive verb rather than the demonstrative noun `"that target"`.
        if cur == idx + 1 && nt.is_any_word(&["target", "targets"]) {
            let next_non_paren = tokens[cur + 1..end].iter().find(|t| !t.in_paren);
            let is_verb_taking_object = next_non_paren.is_some_and(|after| {
                matches!(
                    after.tok,
                    Token::Number(_)
                        | Token::HeadCategory(_)
                        | Token::SubType(_)
                        | Token::Attribute(_)
                        | Token::Race(_)
                        | Token::Quoted
                ) || after.is_any_word(&[
                    "a",
                    "an",
                    "this",
                    "your",
                    "the",
                    "any",
                    "all",
                    "both",
                    "up",
                    "only",
                    "face-up",
                    "face-down",
                    "other",
                    "another",
                    "its",
                    "their",
                ])
            });
            if is_verb_taking_object {
                return false;
            }
        }
        if is_demonstrative_head_noun(nt) {
            return true;
        }
        if (t.is_any_word(&["those", "these"]) && matches!(nt.tok, Token::Number(_)))
            || is_prenominal_demonstrative_modifier(nt)
        {
            cur += 1;
            continue;
        }
        break;
    }
    false
}

fn matches_possessive_demonstrative_np_at(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    end: usize,
) -> bool {
    let t = &tokens[idx];
    if t.tok != Token::That && !t.is_word("those") {
        return false;
    }
    let mut cur = idx + 1;
    while cur < end && cur < idx + 6 {
        let nt = &tokens[cur];
        if nt.in_paren {
            cur += 1;
            continue;
        }
        if nt.is_any_word(&[
            "monster's",
            "monsters'",
            "target's",
            "targets'",
            "card's",
            "cards'",
            "spell's",
            "trap's",
        ]) {
            return true;
        }
        if (t.is_word("those") && matches!(nt.tok, Token::Number(_)))
            || is_prenominal_demonstrative_modifier(nt)
        {
            cur += 1;
            continue;
        }
        break;
    }
    false
}

fn is_comparative_benchmark_start_at(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    start: usize,
    bound: usize,
) -> bool {
    let t = &tokens[idx];
    if t.in_paren {
        return false;
    }
    if idx > start && t.is_word("than") && !tokens[idx - 1].is_word("other") {
        return true;
    }
    if t.is_word("in")
        && tokens.get(idx + 1).is_some_and(|n1| n1.is_word("the"))
        && tokens.get(idx + 2).is_some_and(|n2| n2.is_word("same"))
        && tokens
            .get(idx + 3)
            .is_some_and(|n3| n3.is_any_word(&["column", "columns", "zone", "zones"]))
    {
        return true;
    }
    if t.is_word("same")
        && tokens[idx + 1..bound.min(idx + 5)]
            .iter()
            .any(|nt| !nt.in_paren && nt.is_word("as"))
    {
        return true;
    }
    if idx > start && t.is_word("had") && tokens.get(idx + 1).is_some_and(|n1| n1.is_word("on")) {
        return true;
    }
    if t.is_word("based") && tokens.get(idx + 1).is_some_and(|n| n.is_word("on")) {
        return true;
    }
    if idx > start && is_comparative_with_phrase_at(tokens, idx, bound) {
        return true;
    }
    false
}

fn detect_anaphora_in_range(
    tokens: &[SpannedToken<'_>],
    start: usize,
    end: usize,
    excluded: &[TokenRange],
) -> AnaphoraKind {
    let bound = end.min(tokens.len());
    let mut found_possessive = false;

    let starts_with_indefinite_count = start < bound && {
        let first = &tokens[start];
        !first.in_paren
            && (first.tok == Token::UpToKw
                || first.is_any_word(&["a", "an"])
                || (matches!(first.tok, Token::Number(_))
                    && !tokens
                        .get(start + 1)
                        .is_some_and(|n1| !n1.in_paren && n1.is_word("of"))))
    };

    for idx in start..bound {
        if excluded.iter().any(|r| r.contains(idx)) {
            continue;
        }
        let t = &tokens[idx];
        if t.in_paren {
            continue;
        }
        if is_comparative_benchmark_start_at(tokens, idx, start, bound) {
            break;
        }

        // 1. `"by this effect"`
        if t.is_word("by")
            && tokens.get(idx + 1).is_some_and(|n1| n1.is_word("this"))
            && tokens.get(idx + 2).is_some_and(|n2| n2.is_word("effect"))
        {
            return AnaphoraKind::ByThisEffect;
        }

        let preceded_by_mod_prep = idx > start
            && (tokens[idx - 1].tok == Token::MentionsMarker
                || tokens[idx - 1].is_any_word(&[
                    "as",
                    "than",
                    "on",
                    "from",
                    "with",
                    "except",
                    "including",
                    "to",
                    "in",
                    "by",
                ]));
        if starts_with_indefinite_count || preceded_by_mod_prep {
            continue;
        }

        // 2. Pronoun (`it`, `them`, `both`, `1 of them/those`, `all of them`, `the rest/remaining/other`)
        if t.is_any_word(&["it", "them"])
            || (t.is_word("both")
                && !tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.is_any_word(&["players", "players'", "this"])))
            || (matches!(t.tok, Token::Number(1) | Token::AllKw)
                && tokens.get(idx + 1).is_some_and(|n1| n1.is_word("of"))
                && tokens
                    .get(idx + 2)
                    .is_some_and(|n2| n2.is_any_word(&["them", "those"])))
            || (t.is_word("the")
                && tokens.get(idx + 1).is_some_and(|n| {
                    if n.is_word("rest") {
                        let preceded_by_for = idx > 0 && tokens[idx - 1].is_word("for");
                        let is_temporal_rest = preceded_by_for
                            || (tokens.get(idx + 2).is_some_and(|n2| n2.is_word("of"))
                                && tokens
                                    .get(idx + 3..(idx + 6).min(tokens.len()))
                                    .is_some_and(|tail| {
                                        tail.iter().any(|nt| {
                                            !nt.in_paren
                                                && nt.is_any_word(&["turn", "duel", "phase"])
                                        })
                                    }));
                        !is_temporal_rest
                    } else {
                        n.is_any_word(&["remaining", "other"])
                    }
                }))
        {
            return AnaphoraKind::PronounItThem;
        }

        // 3. Demonstrative (`that [adj*] monster/target/card`, `those [adj*] monsters/targets/cards`, `the targeted/chosen`, `your/opponent's/their targeted`, `revealed`, `excavated`)
        if matches_demonstrative_np_at(tokens, idx, bound)
            || (t.is_word("the")
                && tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.is_any_word(&["targeted", "chosen", "destroyed"])))
            || (t.is_any_word(&["your", "opponent's", "their", "its"])
                && tokens
                    .get(idx + 1)
                    .is_some_and(|n| !n.in_paren && n.is_word("targeted")))
            || t.is_any_word(&["revealed", "excavated"])
        {
            return AnaphoraKind::DemonstrativeThatThose;
        }

        // 4. Possessive (`its`, `their`, `that [adj*] monster's/target's/card's`, `those [adj*] monsters'`)
        if t.is_any_word(&["its", "their"])
            || matches_possessive_demonstrative_np_at(tokens, idx, bound)
        {
            found_possessive = true;
        }
    }

    if found_possessive {
        AnaphoraKind::PossessiveItsTheir
    } else {
        AnaphoraKind::None
    }
}

fn is_opponent_non_card_noun(tokens: &[SpannedToken<'_>], opp_idx: usize) -> bool {
    let Some(next) = tokens.get(opp_idx + 1) else {
        return false;
    };
    if next.is_word("attack")
        && tokens
            .get(opp_idx + 2)
            .is_some_and(|n2| n2.is_any_word(&["position", "positions"]))
    {
        return false;
    }
    if next.is_any_word(&[
        "turn",
        "turns",
        "phase",
        "phases",
        "lp",
        "life",
        "effect",
        "effects",
        "activation",
        "activations",
        "attack",
        "attacks",
        "direct",
    ]) {
        return true;
    }
    if next.is_any_word(&["next", "main", "battle", "end", "standby", "draw"])
        && tokens
            .get(opp_idx + 2)
            .is_some_and(|n2| n2.is_any_word(&["turn", "turns", "phase", "phases"]))
    {
        return true;
    }
    if next.is_any_word(&["card", "monster", "spell", "trap", "spell/trap"])
        && tokens
            .get(opp_idx + 2)
            .is_some_and(|n2| n2.is_any_word(&["effect", "effects", "activation"]))
    {
        return true;
    }
    false
}

fn clause_mentions_opponent_card_or_zone(full_tokens: &[SpannedToken<'_>]) -> bool {
    for (idx, t) in full_tokens.iter().enumerate() {
        if t.in_paren {
            continue;
        }
        if t.is_word("opponent") {
            let prev_is_non_zone = idx > 0
                && full_tokens[idx - 1].is_any_word(&["damage", "inflict", "attack", "attacks"])
                || (idx >= 2
                    && full_tokens[idx - 1].is_any_word(&["your", "the"])
                    && full_tokens[idx - 2].is_word("to")
                    && !full_tokens
                        .get(idx + 1)
                        .is_some_and(|n| n.is_any_word(&["controls", "controlled"])));
            if !prev_is_non_zone {
                return true;
            }
        } else if t.is_word("opponent's") && !is_opponent_non_card_noun(full_tokens, idx) {
            return true;
        }
    }
    false
}

fn scan_phrase_controller_signals(
    tokens: &[SpannedToken<'_>],
    start: usize,
    end: usize,
    excluded: &[TokenRange],
    actor: ClauseActor,
    clause_mentions_opponent: bool,
    in_dest_prep: bool,
) -> PhraseControllerSignals {
    let mut sig = PhraseControllerSignals::default();
    let bound = end.min(tokens.len());

    for idx in start..bound {
        if excluded.iter().any(|r| r.contains(idx)) {
            continue;
        }
        let t = &tokens[idx];

        // Handle parenthetical `(from ...)` source signals
        if t.in_paren {
            if !in_dest_prep {
                if t.is_word("either") {
                    sig.either = true;
                } else if t.is_any_word(&["opponent", "opponent's"]) {
                    sig.opp = true;
                } else if t.is_word("your")
                    && !tokens
                        .get(idx + 1)
                        .is_some_and(|n| n.is_any_word(&["opponent", "opponent's"]))
                {
                    sig.player = true;
                }
            }
            continue;
        }

        if !in_dest_prep && is_comparative_benchmark_start_at(tokens, idx, start, bound) {
            break;
        }

        // `Either` / `Both` signals
        if (t.is_word("either")
            && !(idx > 0 && tokens[idx - 1].is_word("during"))
            && tokens.get(idx + 1).is_some_and(|n| {
                matches!(n.tok, Token::Zone(_))
                    || n.is_any_word(&[
                        "field",
                        "side",
                        "gy",
                        "graveyard",
                        "hand",
                        "deck",
                        "extra",
                        "player's",
                        "player",
                        "banished",
                        "monster",
                        "spell",
                    ])
            }))
            || (t.is_word("both")
                && tokens.get(idx + 1).is_some_and(|n| {
                    n.is_any_word(&[
                        "players'",
                        "players",
                        "fields",
                        "gys",
                        "graveyards",
                        "hands",
                        "decks",
                        "sides",
                    ])
                }))
            || (t.is_word("each")
                && !(idx > 0 && tokens[idx - 1].is_word("for"))
                && tokens.get(idx + 1).is_some_and(|n| {
                    n.is_any_word(&["player's", "player", "gy", "graveyard", "field", "side"])
                }))
            || (t.is_word("any")
                && tokens.get(idx + 1).is_some_and(|n| {
                    matches!(
                        n.tok,
                        Token::Zone(DuelZone::GY | DuelZone::Field | DuelZone::Banished)
                    ) || n.is_any_word(&[
                        "gy",
                        "gys",
                        "graveyard",
                        "graveyards",
                        "field",
                        "fields",
                        "banishment",
                    ])
                }))
            || (t.is_word("the")
                && tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.is_any_word(&["gys", "graveyards", "fields"])))
        {
            sig.either = true;
        }

        // `Opponent` signals
        if (t.is_word("opponent")
            && (tokens.get(idx + 1).is_some_and(|n| n.is_word("controls"))
                || (tokens.get(idx + 1).is_some_and(|n| n.is_word("currently"))
                    && tokens.get(idx + 2).is_some_and(|n| n.is_word("controls")))))
            || (t.is_word("opponent's") && !is_opponent_non_card_noun(tokens, idx))
            || (t.is_word("activating")
                && tokens.get(idx + 1).is_some_and(|n| n.is_word("player's")))
            || (t.is_word("attacking")
                && tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.is_any_word(&["monster", "monsters"]))
                && !(idx > 0 && tokens[idx - 1].is_word("your"))
                && !(idx > 0
                    && matches!(tokens[idx - 1].tok, Token::Number(_))
                    && !clause_mentions_opponent))
        {
            sig.opp = true;
        } else if t.is_word("they")
            && (tokens
                .get(idx + 1)
                .is_some_and(|n| n.is_any_word(&["control", "controlled"]))
                || (tokens.get(idx + 1).is_some_and(|n| n.is_word("currently"))
                    && tokens
                        .get(idx + 2)
                        .is_some_and(|n| n.is_any_word(&["control", "controlled"]))))
        {
            if actor == ClauseActor::Both {
                sig.either = true;
            } else if actor == ClauseActor::Opponent || clause_mentions_opponent {
                sig.opp = true;
            }
        } else if t.is_word("their")
            && (1..=3).any(|offset| {
                let Some(cand) = tokens.get(idx + offset) else {
                    return false;
                };
                if cand.in_paren {
                    return false;
                }
                let intervening_ok = (1..offset).all(|k| {
                    let m = &tokens[idx + k];
                    !m.in_paren
                        && !matches!(
                            m.tok,
                            Token::Comma
                                | Token::Semicolon
                                | Token::Colon
                                | Token::ActionVerb(_)
                                | Token::And
                                | Token::Or
                                | Token::AndOr
                        )
                        && !m.is_any_word(&[
                            "effect",
                            "effects",
                            "activation",
                            "turn",
                            "turns",
                            "phase",
                            "lp",
                            "life",
                            "atk",
                            "def",
                            "level",
                            "rank",
                            "damage",
                            "battle",
                            "to",
                            "from",
                            "in",
                            "on",
                            "of",
                            "by",
                            "with",
                            "is",
                            "are",
                            "was",
                            "were",
                        ])
                });
                intervening_ok
                    && (matches!(cand.tok, Token::Zone(_) | Token::HeadCategory(_))
                        || cand.is_any_word(&[
                            "hand",
                            "deck",
                            "extra",
                            "gy",
                            "graveyard",
                            "field",
                            "monster",
                            "monsters",
                            "card",
                            "cards",
                            "spell",
                            "trap",
                            "banished",
                            "side",
                            "possession",
                        ]))
            })
        {
            if actor == ClauseActor::Both {
                sig.either = true;
            } else if actor == ClauseActor::Opponent
                || (clause_mentions_opponent && !sig.player && !in_dest_prep)
                || (clause_mentions_opponent && in_dest_prep)
            {
                sig.opp = true;
            }
        }

        // `Player` signals
        if t.is_word("you")
            && (tokens
                .get(idx + 1)
                .is_some_and(|n| n.is_any_word(&["control", "controlled", "drew"]))
                || (tokens.get(idx + 1).is_some_and(|n| n.is_word("currently"))
                    && tokens.get(idx + 2).is_some_and(|n| n.is_word("control"))))
        {
            sig.player = true;
        } else if t.is_word("your") {
            let next_opt = tokens.get(idx + 1);
            let is_opp = next_opt.is_some_and(|n| n.is_any_word(&["opponent", "opponent's"]));
            let is_non_zone = next_opt.is_some_and(|n| {
                n.is_any_word(&[
                    "turn",
                    "lp",
                    "life",
                    "effect",
                    "effects",
                    "activation",
                    "phase",
                    "normal",
                ])
            }) || tokens
                .get(idx + 2)
                .is_some_and(|n2| n2.is_any_word(&["phase", "phases"]));
            if !is_opp && !is_non_zone {
                sig.player = true;
            }
        } else if t.is_word("this")
            && (tokens.get(idx + 1).is_some_and(|n| {
                n.is_any_word(&[
                    "card", "monster", "spell", "trap", "card's", "synchro", "xyz", "fusion",
                    "link", "ritual", "pendulum", "tuner",
                ])
            }) || (tokens.get(idx + 1).is_some_and(|n| {
                n.is_any_word(&["face-up", "face-down", "attack", "defense", "set"])
            }) && tokens[(idx + 2).min(bound)..bound.min(idx + 5)]
                .iter()
                .any(|nt| {
                    !nt.in_paren && nt.is_any_word(&["card", "card's", "monster", "monster's"])
                })))
        {
            let preceded_by_modifier =
                idx > 0 && tokens[idx - 1].is_any_word(&["except", "other", "than", "in", "by"]);
            let followed_by_points_to = tokens
                .get(idx + 2)
                .is_some_and(|n2| n2.is_any_word(&["points", "pointed"]));
            if !preceded_by_modifier && !followed_by_points_to {
                if in_dest_prep {
                    sig.player = true;
                } else {
                    sig.self_card = true;
                    if tokens.get(idx + 2).is_some_and(|n2| n2.tok == Token::And)
                        || (idx > 0 && tokens[idx - 1].is_word("both"))
                    {
                        sig.player = true;
                    }
                }
            }
        }

        // Unqualified `"on the field"` / `"from the field"` in source phrase
        if !in_dest_prep
            && t.is_any_word(&["on", "from"])
            && tokens.get(idx + 1).is_some_and(|n| n.is_word("the"))
            && tokens.get(idx + 2).is_some_and(|n| n.is_word("field"))
        {
            let is_self_on_field = idx >= 2
                && (tokens[idx - 1].is_word("card's")
                    || (tokens[idx - 1].is_word("is")
                        && tokens[idx - 2].is_any_word(&["card", "monster"])));
            if !is_self_on_field {
                sig.generic_field = true;
            }
        }

        // Destination owner-inheriting definite articles (`"to the hand/Deck/Extra Deck/GY"`, `"to its owner's ..."`)
        if in_dest_prep
            && (t.is_any_word(&["owner's", "owners'"])
                || (t.is_word("the")
                    && tokens.get(idx + 1).is_some_and(|n| {
                        matches!(
                            n.tok,
                            Token::Zone(
                                DuelZone::Hand
                                    | DuelZone::Deck
                                    | DuelZone::ExtraDeck
                                    | DuelZone::GY
                            )
                        ) || n.is_any_word(&["hand", "deck", "extra", "gy", "graveyard"])
                    })))
        {
            sig.inherits_owner = true;
        }
    }

    sig
}

fn is_whose_or_comparison_modifier(tokens: &[SpannedToken<'_>], span: TokenRange) -> bool {
    let start = span.start as usize;
    let end = (span.end as usize).min(tokens.len());
    if start >= end {
        return false;
    }
    let first = &tokens[start];
    if first.is_word("whose") {
        return true;
    }
    tokens[start..end].iter().enumerate().any(|(rel, t)| {
        let idx = start + rel;
        t.is_word("same")
            && tokens[idx + 1..end.min(idx + 5)]
                .iter()
                .any(|nt| !nt.in_paren && nt.is_word("as"))
    })
}

#[inline]
fn is_excluded_object_modifier_idx(
    tokens: &[SpannedToken<'_>],
    modifiers: &[ModifierChunk],
    idx: usize,
) -> bool {
    modifiers.iter().any(|m| {
        m.span.contains(idx)
            && (matches!(
                m.kind,
                ModifierKind::ExclusionExcept
                    | ModifierKind::IncludingClause
                    | ModifierKind::RelativeClause
                    | ModifierKind::ParticipialPassive
                    | ModifierKind::Prepositional
            ) || is_whose_or_comparison_modifier(tokens, m.span))
    })
}

#[allow(clippy::too_many_arguments)]
fn scan_object_internal_source_zones(
    tokens: &[SpannedToken<'_>],
    frame_start: usize,
    start: usize,
    end: usize,
    is_excluded: impl Fn(usize) -> bool,
    in_participial_or_rel_modifier: bool,
    allow_sent_to_as_source: bool,
    apply_zone: &mut impl FnMut(DuelZone),
) {
    let bound = end.min(tokens.len());
    let mut in_source_prep = false;
    let mut in_dest_prep = false;

    for idx in start..bound {
        if is_excluded(idx) {
            continue;
        }
        let tok = &tokens[idx];
        if tok.in_paren {
            continue;
        }
        if is_comparative_benchmark_start_at(tokens, idx, start, bound) {
            break;
        }
        if tok.is_any_word(&["from", "at", "in", "on", "of"]) {
            if tok.is_word("from") {
                let is_normal_summon_eligibility_mod = tokens[start..idx].windows(3).any(|w| {
                    w[0].is_any_word(&["can", "cannot"])
                        && w[1].is_word("be")
                        && w[2].is_word("normal")
                });
                let directly_after_summoned = !is_normal_summon_eligibility_mod
                    && tokens[idx.saturating_sub(3)..idx].iter().any(|pt| {
                        !pt.in_paren
                            && (pt.is_any_word(&["summoned", "summoned/set"])
                                || (matches!(
                                    pt.tok,
                                    Token::ActionVerb(
                                        ActionVerbToken::SpecialSummon
                                            | ActionVerbToken::NormalSummon
                                            | ActionVerbToken::ExtraSummon
                                    )
                                ) && crate::query::contains_ignore_ascii_case(
                                    pt.slice, "summoned",
                                )))
                    });
                let governed_by_summon_or_past_move = directly_after_summoned
                    || (in_participial_or_rel_modifier
                        && !is_normal_summon_eligibility_mod
                        && tokens[start..idx].iter().any(|pt| {
                            !pt.in_paren
                                && (pt.is_any_word(&[
                                    "summoned",
                                    "summoned/set",
                                    "sent",
                                    "banished",
                                ]) || (!allow_sent_to_as_source && pt.is_word("chosen"))
                                    || (matches!(
                                        pt.tok,
                                        Token::ActionVerb(
                                            ActionVerbToken::SpecialSummon
                                                | ActionVerbToken::NormalSummon
                                                | ActionVerbToken::ExtraSummon
                                        )
                                    ) && crate::query::contains_ignore_ascii_case(
                                        pt.slice, "summoned",
                                    )))
                        }));
                if governed_by_summon_or_past_move {
                    in_source_prep = false;
                    in_dest_prep = true;
                    continue;
                }
            }
            if tok.is_any_word(&["in", "on"])
                && tokens[start..idx].iter().any(|pt| {
                    !pt.in_paren && pt.is_any_word(&["equal", "than", "between", "scales"])
                })
            {
                in_source_prep = false;
                in_dest_prep = true;
                continue;
            }
            in_source_prep = true;
            in_dest_prep = false;
            continue;
        }
        if crate::query::is_destination_to_transition(tokens, idx) {
            if allow_sent_to_as_source
                && tokens[start..idx]
                    .iter()
                    .any(|pt| !pt.in_paren && pt.is_word("sent"))
            {
                in_source_prep = true;
                in_dest_prep = false;
                continue;
            }
            in_dest_prep = true;
            in_source_prep = false;
            continue;
        }

        match tok.tok {
            Token::Zone(DuelZone::Hand)
                if !in_dest_prep
                    && (in_source_prep
                        || (idx > 0
                            && tokens[idx - 1].is_any_word(&[
                                "your", "their", "his", "her", "entire", "both",
                            ]))) =>
            {
                apply_zone(DuelZone::Hand);
            }
            Token::Zone(DuelZone::Deck) if in_source_prep && !in_dest_prep => {
                apply_zone(DuelZone::Deck);
            }
            Token::Zone(DuelZone::ExtraDeck)
                if !in_dest_prep
                    && (in_source_prep
                        || (idx > 0
                            && tokens[idx - 1].is_any_word(&[
                                "your", "their", "his", "her", "entire", "both",
                            ]))
                        || (idx >= 2
                            && matches!(
                                tokens[idx - 1].tok,
                                Token::And | Token::Or | Token::AndOr
                            )
                            && matches!(
                                tokens[idx - 2].tok,
                                Token::Zone(DuelZone::Hand | DuelZone::Deck)
                            ))) =>
            {
                apply_zone(DuelZone::ExtraDeck);
            }
            Token::Zone(DuelZone::GY) if in_source_prep && !in_dest_prep => {
                apply_zone(DuelZone::GY);
            }
            Token::Zone(DuelZone::Banished)
                if !in_dest_prep
                    && (idx > frame_start
                        || tokens
                            .get(idx + 1)
                            .is_some_and(|n| matches!(n.tok, Token::HeadCategory(_))))
                    && ((idx > 0 && tokens[idx - 1].is_any_word(&["are", "is"]))
                        || !tokens[idx.saturating_sub(5)..idx]
                            .iter()
                            .any(|pt| pt.is_any_word(&["different", "same", "if", "when"]))) =>
            {
                apply_zone(DuelZone::Banished);
            }
            Token::ActionVerb(ActionVerbToken::Banish)
                if !in_dest_prep
                    && idx > frame_start
                    && (tok
                        .slice
                        .get(..7)
                        .is_some_and(|p| p.eq_ignore_ascii_case("removed"))
                        || (in_participial_or_rel_modifier
                            && tok.is_word("banished")
                            && idx > start
                            && tokens[start..idx].iter().any(|pt| {
                                !pt.in_paren
                                    && pt.is_any_word(&[
                                        "you",
                                        "opponent",
                                        "opponent's",
                                        "player",
                                        "they",
                                        "was",
                                        "were",
                                        "is",
                                        "are",
                                    ])
                            }))) =>
            {
                apply_zone(DuelZone::Banished);
            }
            Token::Zone(DuelZone::SpellTrapZone) if !in_dest_prep => {
                apply_zone(DuelZone::SpellTrapZone);
            }
            Token::Zone(DuelZone::MonsterZone) if !in_dest_prep => {
                apply_zone(DuelZone::MonsterZone);
            }
            Token::SubType(SubTypeToken::Field) if !in_dest_prep => {
                let is_field_spell = tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.tok == Token::HeadCategory(HeadCategory::Spell))
                    || (tokens.get(idx + 1).is_some_and(|n| {
                        !n.in_paren && matches!(n.tok, Token::Or | Token::AndOr | Token::Comma)
                    }) && tokens[idx + 2..].iter().take(4).any(|nt| {
                        !nt.in_paren && nt.tok == Token::HeadCategory(HeadCategory::Spell)
                    }));
                if !is_field_spell {
                    let preceded_by_st = tokens[frame_start..idx]
                        .iter()
                        .any(|p| p.tok == Token::HeadCategory(HeadCategory::SpellOrTrap));
                    if preceded_by_st {
                        apply_zone(DuelZone::SpellTrapZone);
                    } else {
                        apply_zone(DuelZone::Field);
                    }
                }
            }
            _ => {
                if in_source_prep && !in_dest_prep {
                    if tok.is_any_word(&["gys", "graveyards"]) {
                        apply_zone(DuelZone::GY);
                    } else if tok.is_any_word(&["hands"]) {
                        apply_zone(DuelZone::Hand);
                    } else if tok.is_any_word(&["decks"]) {
                        apply_zone(DuelZone::Deck);
                    } else if tok.is_any_word(&["fields"]) {
                        apply_zone(DuelZone::Field);
                    }
                }
            }
        }

        if !in_dest_prep
            && (tok.slice.eq_ignore_ascii_case("control")
                || tok.slice.eq_ignore_ascii_case("controls"))
            && !(in_participial_or_rel_modifier
                && tokens[start..idx].iter().any(|pt| {
                    !pt.in_paren
                        && pt.is_any_word(&[
                            "battled",
                            "battles",
                            "attacked",
                            "attacks",
                            "destroyed",
                            "destroys",
                            "inflicted",
                            "inflicts",
                        ])
                }))
        {
            let has_monster_head = tokens[frame_start..idx]
                .iter()
                .any(|p| p.tok == Token::HeadCategory(HeadCategory::Monster));
            let has_st_head = tokens[frame_start..idx].iter().any(|p| {
                matches!(
                    p.tok,
                    Token::HeadCategory(HeadCategory::Spell | HeadCategory::Trap)
                )
            });
            if has_st_head && !has_monster_head {
                apply_zone(DuelZone::SpellTrapZone);
            } else if has_monster_head {
                apply_zone(DuelZone::MonsterZone);
            } else {
                apply_zone(DuelZone::Field);
            }
        }

        if tok.slice.eq_ignore_ascii_case("targeted")
            && !(idx > 0
                && tokens[idx - 1].is_any_word(&[
                    "each",
                    "of",
                    "that",
                    "those",
                    "the",
                    "your",
                    "opponent's",
                    "their",
                    "its",
                ]))
        {
            if let Some(next) = tokens.get(idx + 1) {
                if next.tok == Token::HeadCategory(HeadCategory::Monster) {
                    apply_zone(DuelZone::MonsterZone);
                } else if next.tok == Token::HeadCategory(HeadCategory::Card) {
                    apply_zone(DuelZone::Field);
                }
            }
        }
    }
}

pub(crate) fn is_subordinate_modifier_start(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    let tok = &tokens[idx];
    if tok.in_paren {
        return false;
    }
    if tok.tok == Token::Except || tok.is_any_word(&["where", "whose"]) {
        return true;
    }
    if tok.is_word("but") {
        // Coordinate NP modifiers (`"with the same Attribute, but a different name, from your Deck"`)
        // are NOT subordinate timing/restriction clauses and must not swallow following source obliques.
        if tokens.get(idx + 1).is_some_and(|n| {
            !n.in_paren && n.is_any_word(&["a", "an", "different", "with", "whose", "not"])
        }) {
            return false;
        }
        let mut tail_end = tokens.len();
        for (rel, t) in tokens[idx + 1..].iter().enumerate() {
            if !t.in_paren && (t.is_word("but") || t.is_word("from")) {
                tail_end = idx + 1 + rel;
                break;
            }
        }
        let tail_view = ClauseTokenView::from_tokens(&tokens[idx + 1..tail_end]);
        if tail_view.has_any_seq(&[
            &["when", "it", "leaves", "the", "field"],
            &["when", "they", "leave", "the", "field"],
            &["when", "this", "card", "leaves", "the", "field"],
            &["end", "phase"],
            &["for", "the", "rest", "of", "this", "turn"],
            &["you", "cannot"],
            &["you", "can", "only"],
            &["unless", "you"],
        ]) {
            return true;
        }
    }
    if tok.tok == Token::That && !matches_demonstrative_np_at(tokens, idx, tokens.len()) {
        if let Some(next) = tokens.get(idx + 1) {
            if next.is_any_word(&[
                "was",
                "were",
                "has",
                "had",
                "have",
                "can",
                "cannot",
                "can't",
                "battled",
                "battles",
                "attacked",
                "attacks",
                "destroyed",
                "destroys",
                "inflicted",
                "inflicts",
                "activated",
                "activates",
                "sent",
                "sends",
                "banished",
                "banishes",
                "summoned",
                "summons",
            ]) || (matches!(
                next.tok,
                Token::ActionVerb(
                    ActionVerbToken::SpecialSummon
                        | ActionVerbToken::NormalSummon
                        | ActionVerbToken::ExtraSummon
                )
            ) && crate::query::contains_ignore_ascii_case(next.slice, "summoned"))
            {
                return true;
            }
            if next.is_any_word(&["is", "are"]) {
                let specifies_zone = tokens[idx + 2..tokens.len().min(idx + 6)]
                    .iter()
                    .any(|zt| matches!(zt.tok, Token::Zone(DuelZone::Banished | DuelZone::GY)));
                if !specifies_zone {
                    return true;
                }
            }
        }
    }
    false
}

/// One conjunct extracted from a conjunctive multi-controller target clause such as
/// `"Target 1 Zombie monster in your GY and 1 monster in your opponent's GY"`.
#[derive(Debug, Clone)]
pub struct MultiTargetConjunct<'a> {
    pub verb_tok: SpannedToken<'a>,
    pub seg_tokens: &'a [SpannedToken<'a>],
    pub controller: TargetController,
    pub zones: Vec<DuelZone>,
    pub is_disjunctive: bool,
    pub is_branch_start: bool,
    pub is_inclusive_subset: bool,
}

/// Splits a conjunctive multi-target clause (`"Target <NP1> and <NP2>"`) into individual
/// conjuncts ONLY when the conjuncts resolve to at least two distinct canonical controller
/// buckets (`SelfControl` vs `OpponentControl` vs `Either`/`AllOnField`).
pub fn split_conjunctive_multi_controller_target_slices<'a>(
    target_tokens: &'a [SpannedToken<'a>],
) -> Option<Vec<MultiTargetConjunct<'a>>> {
    split_conjunctive_target_slices_inner(target_tokens, true)
}

/// Splits a conjunctive multi-target clause into per-group conjunct slots whenever the
/// conjuncts have distinct controllers OR distinct target zones (e.g.,
/// `"Target 2 WIND monsters in your GY and 1 card on the field"`,
/// `"Target 1 monster in your GY and 1 monster you control"`).
pub fn split_conjunctive_target_groups<'a>(
    target_tokens: &'a [SpannedToken<'a>],
) -> Option<Vec<MultiTargetConjunct<'a>>> {
    split_conjunctive_target_slices_inner(target_tokens, false)
}

fn split_conjunctive_target_slices_inner<'a>(
    target_tokens: &'a [SpannedToken<'a>],
    require_multi_controller: bool,
) -> Option<Vec<MultiTargetConjunct<'a>>> {
    let is_target_verb = |t: &SpannedToken<'_>| {
        !t.in_paren
            && (t.tok == Token::ActionVerb(ActionVerbToken::Target)
                || t.is_any_word(&["target", "targets", "targeting"]))
    };
    let t_verb_idx = target_tokens.iter().position(is_target_verb)?;
    let first_verb_tok = target_tokens[t_verb_idx];
    let after_first = &target_tokens[t_verb_idx + 1..];
    if after_first.len() < 5 {
        return None;
    }

    // Split disjunctive `", or target ..."` / `"or target ..."` branches so each branch's
    // conjunctive target list is analyzed independently (e.g. `Goblin Biker Grand Crisis`).
    let mut branches: Vec<(SpannedToken<'a>, &'a [SpannedToken<'a>])> = Vec::new();
    let mut b_verb = first_verb_tok;
    let mut b_start = 0usize;
    let mut scan = 0usize;
    while scan < after_first.len() {
        let t = &after_first[scan];
        if !t.in_paren
            && t.tok == Token::Or
            && after_first.get(scan + 1).is_some_and(is_target_verb)
        {
            let mut b_end = scan;
            while b_end > b_start && after_first[b_end - 1].tok == Token::Comma {
                b_end -= 1;
            }
            if b_end > b_start {
                branches.push((b_verb, &after_first[b_start..b_end]));
            }
            b_verb = after_first[scan + 1];
            b_start = scan + 2;
            scan += 2;
            continue;
        }
        scan += 1;
    }
    if b_start < after_first.len() {
        branches.push((b_verb, &after_first[b_start..]));
    }
    if branches.is_empty() {
        return None;
    }

    let mut out: Vec<MultiTargetConjunct<'a>> = Vec::new();
    let mut bucket_mask: u8 = 0;

    for (branch_idx, (verb_tok, after_raw)) in branches.iter().copied().enumerate() {
        // Stop before any post-target cost/action verb (`... and discard 1 card`,
        // `... and declare ...`, `..., then declare ...`) or scalar qualifier
        // (`... up to the number`, `... equal to`, `... for each`, `... if you control`).
        let mut bound = after_raw.len();
        for (idx, t) in after_raw.iter().enumerate() {
            if t.in_paren {
                continue;
            }
            let is_post_cost = !t.slice.eq_ignore_ascii_case("discarded")
                && (matches!(
                    t.tok,
                    Token::ActionVerb(
                        ActionVerbToken::Detach
                            | ActionVerbToken::Pay
                            | ActionVerbToken::Discard
                            | ActionVerbToken::Send
                            | ActionVerbToken::Banish
                            | ActionVerbToken::Return
                            | ActionVerbToken::Shuffle
                            | ActionVerbToken::Tribute
                            | ActionVerbToken::Declare
                    )
                ) || t.is_any_word(&["remove", "removes", "removing"]))
                && idx > 0
                && matches!(after_raw[idx - 1].tok, Token::And | Token::Conjunction(_));
            if is_post_cost {
                bound = idx.saturating_sub(1);
                while bound > 0 && after_raw[bound - 1].tok == Token::Comma {
                    bound -= 1;
                }
                break;
            }
            if (t.tok == Token::UpToKw
                && after_raw.get(idx + 1).is_some_and(|n| n.is_word("the"))
                && after_raw.get(idx + 2).is_some_and(|n| n.is_word("number")))
                || (t.is_word("equal") && after_raw.get(idx + 1).is_some_and(|n| n.is_word("to")))
                || (t.is_word("for") && after_raw.get(idx + 1).is_some_and(|n| n.is_word("each")))
                || (t.is_word("if")
                    && after_raw.get(idx + 1).is_some_and(|n| n.is_word("you"))
                    && after_raw.get(idx + 2).is_some_and(|n| n.is_word("control")))
            {
                bound = idx;
                break;
            }
        }
        let after_target = &after_raw[..bound];
        if after_target.is_empty() {
            continue;
        }

        let mut raw_segments: Vec<&'a [SpannedToken<'a>]> = Vec::new();
        let mut seg_start = 0usize;
        for (idx, t) in after_target.iter().enumerate() {
            if t.in_paren || t.tok != Token::And {
                continue;
            }
            if idx == seg_start || idx + 1 >= after_target.len() {
                continue;
            }
            let next = &after_target[idx + 1];
            if next.in_paren {
                continue;
            }
            let next2 = after_target.get(idx + 2);
            let next3 = after_target.get(idx + 3);
            let is_stat_num = next2.is_some_and(|n2| {
                n2.is_any_word(&["atk", "def", "lp", "less", "more", "higher", "lower"])
                    || (n2.tok == Token::Or
                        && next3.is_some_and(|n3| {
                            n3.is_any_word(&["less", "more", "higher", "lower", "atk", "def"])
                        }))
            });
            let prev_ends_with_ctrl = after_target[seg_start..idx]
                .iter()
                .rev()
                .find(|pt| !pt.in_paren && pt.tok != Token::Comma)
                .is_some_and(|pt| pt.is_any_word(&["control", "controls", "controlled"]));
            let starts_bare_nominal_after_ctrl = prev_ends_with_ctrl
                && (matches!(
                    next.tok,
                    Token::HeadCategory(_)
                        | Token::Quoted
                        | Token::SubType(_)
                        | Token::Attribute(_)
                        | Token::Race(_)
                ) || next.is_any_word(&[
                    "face-up",
                    "face-down",
                    "other",
                    "set",
                    "your",
                    "opponent's",
                    "card",
                    "cards",
                    "monster",
                    "monsters",
                    "spell",
                    "spells",
                    "trap",
                    "traps",
                ]));
            let starts_quantified_np =
                (matches!(next.tok, Token::Number(_) | Token::UpToKw | Token::AllKw)
                    && !is_stat_num)
                    || next.is_any_word(&["each", "another", "this", "that", "those", "these"])
                    || (next.is_word("as") && next2.is_some_and(|n2| n2.is_word("many")))
                    || starts_bare_nominal_after_ctrl;
            if !starts_quantified_np {
                continue;
            }

            let mut prev_end = idx;
            while prev_end > seg_start && after_target[prev_end - 1].tok == Token::Comma {
                prev_end -= 1;
            }
            let prev_seg = &after_target[seg_start..prev_end];
            let prev_has_head = prev_seg.iter().any(|pt| {
                !pt.in_paren
                    && (matches!(
                        pt.tok,
                        Token::HeadCategory(_) | Token::Zone(_) | Token::Quoted
                    ) || pt.is_any_word(&[
                        "control",
                        "controls",
                        "controlled",
                        "this",
                        "that",
                        "it",
                        "them",
                        "card",
                        "cards",
                        "monster",
                        "monsters",
                        "spell",
                        "trap",
                    ]))
            });
            if !prev_has_head {
                continue;
            }
            raw_segments.push(prev_seg);
            seg_start = idx + 1;
        }

        let last_seg = &after_target[seg_start..];
        if !last_seg.is_empty() {
            raw_segments.push(last_seg);
        }
        let mut is_including_split = false;
        if raw_segments.len() == 1 {
            if let Some(incl_idx) = after_target.iter().enumerate().position(|(idx, t)| {
                !t.in_paren
                    && t.is_word("including")
                    && idx >= 2
                    && idx + 2 < after_target.len()
                    && after_target[idx - 1].tok == Token::Comma
            }) {
                let mut base_end = incl_idx;
                while base_end > 0 && after_target[base_end - 1].tok == Token::Comma {
                    base_end -= 1;
                }
                let incl_tail = &after_target[incl_idx + 1..];
                if base_end > 0 && !incl_tail.is_empty() {
                    raw_segments.clear();
                    raw_segments.push(&after_target[..base_end]);
                    raw_segments.push(incl_tail);
                    is_including_split = true;
                }
            }
        }
        if raw_segments.len() < 2 && branches.len() < 2 {
            return None;
        }

        struct PendingConjunct<'a> {
            seg: &'a [SpannedToken<'a>],
            zones: Vec<DuelZone>,
            controller: TargetController,
            is_bare: bool,
            has_field_only_state: bool,
            has_explicit_zone: bool,
            has_explicit_ctrl: bool,
        }

        let mut pending: Vec<PendingConjunct<'a>> = Vec::with_capacity(raw_segments.len());
        for seg in raw_segments {
            let mut with_verb: Vec<SpannedToken<'a>> = Vec::with_capacity(seg.len() + 1);
            with_verb.push(verb_tok);
            with_verb.extend_from_slice(seg);

            let seg_chunk = chunk_sub_clause_in_context(&with_verb, &with_verb);
            let explicit_zone_mask = seg_chunk.infer_source_zones_mask(&with_verb);
            let zones = seg_chunk.infer_source_zones(&with_verb, &[DuelZone::Field]);
            let sem = seg_chunk.resolve_location_semantics(&with_verb, &with_verb, true);
            let has_explicit_zone = explicit_zone_mask != 0
                || seg
                    .iter()
                    .any(|t| !t.in_paren && matches!(t.tok, Token::Zone(_)));
            let has_explicit_ctrl = sem.explicit_from_controller != TargetController::Any;
            let has_demonstrative_anaphora = seg
                .first()
                .is_some_and(|t| t.is_any_word(&["that", "those", "these"]))
                || seg.windows(2).any(|w| {
                    !w[0].in_paren
                        && w[0].is_word("of")
                        && w[1].is_any_word(&["that", "those", "these"])
                });
            let has_field_only_state = seg.iter().any(|t| {
                !t.in_paren && (t.is_any_word(&["face-up", "face-down"]) || t.slice == "Set")
            }) || seg.windows(2).any(|w| {
                !w[0].in_paren
                    && w[0].is_any_word(&["attack", "defense"])
                    && w[1].is_word("position")
            });
            let has_relational_predicate = seg.windows(2).any(|w| {
                !w[0].in_paren
                    && !w[1].in_paren
                    && ((w[0].is_any_word(&["point", "points", "linked", "equipped"])
                        && w[1].is_word("to"))
                        || (w[0].is_word("same") && w[1].is_word("column")))
            });
            let is_bare = !has_explicit_zone
                && !has_explicit_ctrl
                && !has_demonstrative_anaphora
                && !has_relational_predicate;
            let controller = match sem.explicit_from_controller {
                TargetController::SelfCard => TargetController::SelfControl,
                TargetController::Any => {
                    if zones.iter().all(|z| {
                        matches!(
                            z,
                            DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
                        )
                    }) {
                        TargetController::AllOnField
                    } else if zones.contains(&DuelZone::Banished) {
                        TargetController::Either
                    } else {
                        TargetController::Any
                    }
                }
                other => other,
            };

            pending.push(PendingConjunct {
                seg,
                zones,
                controller,
                is_bare,
                has_field_only_state,
                has_explicit_zone,
                has_explicit_ctrl,
            });
        }

        // Contrastive Link-pointer target (`Underclock Taker`:
        // `"1 face-up monster this card points to and 1 face-up monster your opponent controls"`):
        // when a `"this card points to"` conjunct has no explicit controller and is paired with
        // an explicit `OpponentControl` conjunct, resolve the self-pointed conjunct as `SelfControl`.
        if pending.len() == 2
            && !pending[0].has_explicit_ctrl
            && pending[1].controller == TargetController::OpponentControl
            && pending[0].seg.windows(4).any(|w| {
                !w[0].in_paren
                    && !w[1].in_paren
                    && !w[2].in_paren
                    && !w[3].in_paren
                    && w[0].is_word("this")
                    && w[1].is_any_word(&["card", "monster"])
                    && w[2].is_word("points")
                    && w[3].is_word("to")
            })
        {
            pending[0].controller = TargetController::SelfControl;
        }

        if !is_including_split {
            // Right-node-raising propagation: a bare preceding conjunct with no explicit zone and
            // no explicit controller (e.g. `"1 'Vendread' monster"` in `"1 'Vendread' monster and
            // 1 Ritual Spell in your GY"`, or `"1 Spell"` in `"1 Spell and 1 Trap your opponent
            // controls"`) inherits the shared trailing zone/controller modifier from the following
            // conjunct instead of defaulting to `[Field]`/`AllOnField` and causing a bogus split.
            for i in (0..pending.len().saturating_sub(1)).rev() {
                if pending[i].is_bare && !pending[i + 1].is_bare {
                    let next_is_field = pending[i + 1].zones.iter().any(|z| {
                        matches!(
                            z,
                            DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
                        )
                    });
                    if pending[i].has_field_only_state && !next_is_field {
                        // A `"face-up"` / `"Set"` / battle-position conjunct cannot share a trailing
                        // non-field zone (`"in your GY"`): it is genuinely on the field.
                        pending[i].is_bare = false;
                    } else {
                        pending[i].zones = pending[i + 1].zones.clone();
                        pending[i].controller = pending[i + 1].controller;
                        pending[i].is_bare = false;
                    }
                }
            }
        } else if !pending.is_empty() {
            pending[0].is_bare = false;
            // `, including <NP>` names a subset of the preceding target pool: inherit the base
            // conjunct's zones and controller whenever the subset NP omits them explicitly.
            let base_zones = pending[0].zones.clone();
            let base_ctrl = pending[0].controller;
            for entry in pending.iter_mut().skip(1) {
                if !entry.has_explicit_zone {
                    entry.zones = base_zones.clone();
                }
                if !entry.has_explicit_ctrl
                    || (matches!(
                        base_ctrl,
                        TargetController::SelfControl | TargetController::OpponentControl
                    ) && !matches!(
                        entry.controller,
                        TargetController::SelfControl | TargetController::OpponentControl
                    ))
                {
                    entry.controller = base_ctrl;
                }
            }
        }

        for (entry_idx, entry) in pending.into_iter().enumerate() {
            if !entry.is_bare {
                match entry.controller {
                    TargetController::SelfControl => bucket_mask |= 1,
                    TargetController::OpponentControl => bucket_mask |= 2,
                    TargetController::Either | TargetController::AllOnField => bucket_mask |= 4,
                    TargetController::Any | TargetController::SelfCard => {}
                }
            }
            out.push(MultiTargetConjunct {
                verb_tok,
                seg_tokens: entry.seg,
                controller: entry.controller,
                zones: entry.zones,
                is_disjunctive: branch_idx > 0,
                is_branch_start: entry_idx == 0,
                is_inclusive_subset: is_including_split && entry_idx > 0,
            });
        }
    }

    if out.len() >= 2
        && (bucket_mask.count_ones() >= 2
            || (!require_multi_controller && out.windows(2).any(|w| w[0].zones != w[1].zones)))
    {
        Some(out)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::tokenize_psct;
    use crate::query::{
        bound_verb_arg_end, resolve_clause_actor, resolve_clause_location_semantics,
    };

    fn slice_text<'a>(tokens: &'a [SpannedToken<'a>], range: TokenRange) -> String {
        tokens[range.start as usize..range.end as usize]
            .iter()
            .map(|t| t.slice)
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn subject_np_and_post_nominal_modifier_chunking() {
        // 1. "Each player with a hand shuffles their entire hand into the Deck"
        let text1 = "Each player with a hand shuffles their entire hand into the Deck.";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);

        assert_eq!(chunk1.subject.actor, ClauseActor::Both);
        assert!(chunk1.subject.is_explicit_player);
        assert_eq!(chunk1.subject.modifiers.len(), 1);
        assert_eq!(
            chunk1.subject.modifiers[0].kind,
            ModifierKind::Prepositional
        );
        assert_eq!(
            slice_text(&tokens1, chunk1.subject.modifiers[0].span),
            "with a hand"
        );
        assert_eq!(
            resolve_clause_actor(&tokens1, &tokens1),
            (ClauseActor::Both, false)
        );
        assert_eq!(chunk1.predicates.len(), 1);
        assert_eq!(
            slice_text(&tokens1, chunk1.predicates[0].verb.span),
            "shuffles"
        );
        let loc1 = resolve_clause_location_semantics(&tokens1, &tokens1, false);
        assert_eq!(loc1.explicit_from_controller, TargetController::Either);
        assert!(loc1.dest_inherits_source_owner);

        // 2. "Your opponent randomly discards 1 card"
        let text2 = "Your opponent randomly discards 1 card.";
        let tokens2 = tokenize_psct(text2);
        let chunk2 = chunk_sub_clause(&tokens2);

        assert_eq!(chunk2.subject.actor, ClauseActor::Opponent);
        assert!(chunk2.subject.is_explicit_player);
        assert_eq!(
            resolve_clause_actor(&tokens2, &tokens2),
            (ClauseActor::Opponent, false)
        );
        assert_eq!(chunk2.predicates.len(), 1);
        assert_eq!(
            slice_text(&tokens2, chunk2.predicates[0].verb.span),
            "discards"
        );
        let obj2 = chunk2.predicates[0].object.as_ref().expect("object chunk");
        assert_eq!(slice_text(&tokens2, obj2.span), "1 card");

        // 3. "Monsters changed to face-down Defense Position by this effect cannot change their battle positions"
        let text3 = "Monsters changed to face-down Defense Position by this effect cannot change their battle positions.";
        let tokens3 = tokenize_psct(text3);
        let chunk3 = chunk_sub_clause(&tokens3);

        assert!(chunk3.subject.is_passive_or_nominal_subject);
        assert_eq!(chunk3.subject.modifiers.len(), 1);
        assert_eq!(
            chunk3.subject.modifiers[0].kind,
            ModifierKind::ParticipialPassive
        );
        assert_eq!(
            chunk3.subject.modifiers[0].anaphora,
            AnaphoraKind::ByThisEffect
        );
        assert_eq!(
            slice_text(&tokens3, chunk3.subject.modifiers[0].span),
            "changed to face-down Defense Position by this effect"
        );
        // Key invariant: tokens inside `subject.modifiers` are never treated as main-clause predicates
        assert_eq!(chunk3.predicates.len(), 1);
        assert_eq!(
            chunk3.predicates[0].verb.polarity,
            ClausePolarity::ProhibitionCannot
        );
        assert_eq!(
            slice_text(&tokens3, chunk3.predicates[0].verb.span),
            "cannot change"
        );
        let top_tokens3 = top_level_action_tokens(&tokens3);
        assert!(
            !top_tokens3.iter().any(|t| t.is_word("changed")),
            "Participial passive subject modifier must be excised from top_level_action_tokens"
        );
    }

    #[test]
    fn object_np_relative_clause_and_prenominal_modifier_chunking() {
        // 1. "1 face-up monster your opponent currently controls"
        let text1 = "target 1 face-up monster your opponent currently controls";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);
        let obj1 = chunk1.predicates[0].object.as_ref().expect("object chunk");

        assert_eq!(obj1.anaphora, AnaphoraKind::None);
        assert_eq!(
            obj1.relative_controller,
            Some(TargetController::OpponentControl)
        );
        assert!(obj1.modifiers.iter().any(|m| {
            m.kind == ModifierKind::RelativeClause
                && m.controller == Some(TargetController::OpponentControl)
                && slice_text(&tokens1, m.span) == "your opponent currently controls"
        }));
        let loc1 = resolve_clause_location_semantics(&tokens1, &tokens1, true);
        assert_eq!(
            loc1.explicit_from_controller,
            TargetController::OpponentControl
        );

        // 2. "that face-up monster" (pre-nominal adjective inside DemonstrativeThatThose)
        let text2 = "destroy that face-up monster";
        let tokens2 = tokenize_psct(text2);
        let chunk2 = chunk_sub_clause(&tokens2);
        let obj2 = chunk2.predicates[0].object.as_ref().expect("object chunk");

        assert_eq!(obj2.anaphora, AnaphoraKind::DemonstrativeThatThose);
        let loc2 = resolve_clause_location_semantics(&tokens2, &tokens2, true);
        assert!(loc2.is_anaphoric_object);

        // 3. "2 face-up monsters on the field, including a monster you control"
        let text3 = "destroy 2 face-up monsters on the field, including a monster you control";
        let tokens3 = tokenize_psct(text3);
        let chunk3 = chunk_sub_clause(&tokens3);
        let obj3 = chunk3.predicates[0].object.as_ref().expect("object chunk");

        assert_eq!(obj3.relative_controller, None);
        assert!(obj3.modifiers.iter().any(|m| {
            m.kind == ModifierKind::IncludingClause
                && m.controller == Some(TargetController::SelfControl)
        }));
        let loc3 = resolve_clause_location_semantics(&tokens3, &tokens3, true);
        assert_eq!(loc3.explicit_from_controller, TargetController::AllOnField);
    }

    #[test]
    fn oblique_role_disambiguation_source_dest_recipient_scalar_duration() {
        // 1. "Place 1 monster from your opponent's GY face-up in your Spell & Trap Zone as a Continuous Spell"
        let text1 = "Place 1 monster from your opponent's GY face-up in your Spell & Trap Zone as a Continuous Spell.";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);
        let frame1 = &chunk1.predicates[0];

        assert!(frame1.obliques.iter().any(|obl| matches!(
            &obl.role,
            ObliqueRole::Source {
                zones,
                controller: Some(TargetController::OpponentControl),
                ..
            } if zones.as_slice() == [DuelZone::GY]
        )));
        assert!(frame1.obliques.iter().any(|obl| matches!(
            &obl.role,
            ObliqueRole::Destination {
                zone: Some(DuelZone::SpellTrapZone),
                controller: Some(TargetController::SelfControl),
                ..
            }
        )));
        assert!(frame1
            .obliques
            .iter()
            .any(|obl| obl.role == ObliqueRole::RoleOrState
                && slice_text(&tokens1, obl.span) == "as a Continuous Spell"));
        assert_eq!(
            chunk1.infer_source_zones(&tokens1, &[DuelZone::Hand]),
            vec![DuelZone::GY]
        );
        let loc1 = resolve_clause_location_semantics(&tokens1, &tokens1, false);
        assert_eq!(
            loc1.explicit_from_controller,
            TargetController::OpponentControl
        );
        assert_eq!(loc1.explicit_to_controller, TargetController::SelfControl);

        // 2. "Inflict damage to your opponent equal to half the original ATK of that monster in your GY"
        let text2 = "Inflict damage to your opponent equal to half the original ATK of that monster in your GY.";
        let tokens2 = tokenize_psct(text2);
        let chunk2 = chunk_sub_clause(&tokens2);
        let frame2 = &chunk2.predicates[0];

        assert!(frame2.obliques.iter().any(|obl| matches!(
            obl.role,
            ObliqueRole::Recipient {
                controller: TargetController::OpponentControl
            }
        )));
        assert!(frame2.obliques.iter().any(|obl| {
            obl.role == ObliqueRole::ScalarOrComparison
                && slice_text(&tokens2, obl.span)
                    == "equal to half the original ATK of that monster in your GY"
        }));
        // Key invariant: "in your GY" inside ScalarOrComparison never pollutes source zones
        assert_eq!(
            chunk2.infer_source_zones(&tokens2, &[DuelZone::Field]),
            vec![DuelZone::Field]
        );
        let top_tokens2 = top_level_action_tokens(&tokens2);
        assert!(
            !top_tokens2.iter().any(|t| t.is_word("half")),
            "ScalarOrComparison 'half' must be excised from top_level_action_tokens"
        );

        // 3. "Inflict 300 damage to each player"
        let text3 = "Inflict 300 damage to each player.";
        let tokens3 = tokenize_psct(text3);
        let chunk3 = chunk_sub_clause(&tokens3);
        let frame3 = &chunk3.predicates[0];

        assert!(frame3.obliques.iter().any(|obl| matches!(
            obl.role,
            ObliqueRole::Recipient {
                controller: TargetController::Both
            }
        )));
    }

    #[test]
    fn multi_predicate_and_inline_condition_isolation() {
        let text = "Set 1 Normal Spell/Trap directly from your Deck, except \"Triple Tactics Thrust\", or if your opponent controls a monster, you can add it to your hand instead.";
        let tokens = tokenize_psct(text);
        let chunk = chunk_sub_clause(&tokens);

        assert_eq!(chunk.predicates.len(), 2);

        let f0 = &chunk.predicates[0];
        assert_eq!(slice_text(&tokens, f0.verb.span), "Set");
        assert_eq!(
            bound_verb_arg_end(&tokens, 0, tokens.len()),
            f0.frame_span.end as usize
        );
        assert!(f0.obliques.iter().any(|obl| matches!(
            &obl.role,
            ObliqueRole::Source {
                zones,
                controller: Some(TargetController::SelfControl),
                ..
            } if zones.as_slice() == [DuelZone::Deck]
        )));

        let f1 = &chunk.predicates[1];
        assert!(f1.is_disjunctive);
        let inline_cond = f1.inline_condition.as_ref().expect("inline condition");
        assert!(inline_cond.mentions_opponent);
        assert_eq!(
            slice_text(&tokens, inline_cond.span),
            "if your opponent controls a monster"
        );
        assert_eq!(f1.actor_override, Some(ClauseActor::You));
        assert_eq!(slice_text(&tokens, f1.verb.span), "can add");
        assert_eq!(
            f1.object.as_ref().map(|o| o.anaphora),
            Some(AnaphoraKind::PronounItThem)
        );
        assert!(f1.obliques.iter().any(|obl| matches!(
            &obl.role,
            ObliqueRole::Destination {
                zone: Some(DuelZone::Hand),
                controller: Some(TargetController::SelfControl),
                ..
            }
        )));

        // Key invariant: "your opponent controls a monster" inside inline_condition must never leak into Source obliques
        assert_eq!(chunk.infer_source_zones(&tokens, &[]), vec![DuelZone::Deck]);
    }

    #[test]
    fn passive_participle_verbs_and_subject_source_zones() {
        // 1. Chaos Distill (#6500778): "any card sent to your GY is banished instead"
        let text1 = "any card sent to your GY is banished instead";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);

        assert_eq!(
            slice_text(&tokens1, chunk1.subject.head_span.expect("subject head")),
            "any card"
        );
        assert!(chunk1.subject.modifiers.iter().any(|m| {
            m.kind == ModifierKind::ParticipialPassive
                && slice_text(&tokens1, m.span) == "sent to your GY"
        }));
        assert_eq!(chunk1.predicates.len(), 1);
        assert_eq!(
            slice_text(&tokens1, chunk1.predicates[0].verb.span),
            "is banished"
        );
        assert!(chunk1.predicates[0].object.is_none());
        // Neither "to your GY" (destination inside participial modifier) nor "banished" (passive verb) is a source zone
        assert_eq!(
            chunk1.infer_source_zones(&tokens1, &[DuelZone::Field]),
            vec![DuelZone::Field]
        );
        let top1 = chunk1.top_level_action_tokens(&tokens1);
        assert!(
            !top1.iter().any(|t| t.is_word("sent")),
            "Participial modifier on subject must be excised from top_level_action_tokens"
        );

        // 2. Subject prepositional source zones + passive participles
        let text2 = "Cards in your opponent's GY cannot be banished.";
        let tokens2 = tokenize_psct(text2);
        let chunk2 = chunk_sub_clause(&tokens2);
        assert_eq!(
            slice_text(&tokens2, chunk2.predicates[0].verb.span),
            "cannot be banished"
        );
        assert_eq!(
            chunk2.infer_source_zones(&tokens2, &[DuelZone::Field]),
            vec![DuelZone::GY]
        );

        let text3 = "cards in your Pendulum Zones cannot be destroyed";
        let tokens3 = tokenize_psct(text3);
        let chunk3 = chunk_sub_clause(&tokens3);
        assert_eq!(
            slice_text(&tokens3, chunk3.predicates[0].verb.span),
            "cannot be destroyed"
        );
        assert_eq!(
            chunk3.infer_source_zones(&tokens3, &[DuelZone::Field]),
            vec![DuelZone::SpellTrapZone]
        );
    }

    #[test]
    fn pre_source_scalar_comparison_and_trailing_recipient_or_state() {
        // 1. Pre-source comparative modifiers on ObjectChunk must not leak into Source zones or controllers
        let text1 =
            "Add 1 monster with the same Type as a monster your opponent controls from your Deck to your hand.";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);
        assert_eq!(
            chunk1.infer_source_zones(&tokens1, &[]),
            vec![DuelZone::Deck]
        );
        let loc1 = chunk1.resolve_location_semantics(&tokens1, &tokens1, false);
        assert_eq!(loc1.explicit_from_controller, TargetController::SelfControl);

        let text2 =
            "Add 1 monster with lower ATK than a monster in your opponent's GY from your Deck to your hand.";
        let tokens2 = tokenize_psct(text2);
        let chunk2 = chunk_sub_clause(&tokens2);
        assert_eq!(
            chunk2.infer_source_zones(&tokens2, &[]),
            vec![DuelZone::Deck]
        );
        let loc2 = chunk2.resolve_location_semantics(&tokens2, &tokens2, false);
        assert_eq!(loc2.explicit_from_controller, TargetController::SelfControl);

        // 2. ScalarOrComparison before trailing Recipient ("to your opponent") or RoleOrState ("in Defense Position")
        let text3 =
            "Inflict damage equal to the original ATK of that monster in your GY to your opponent.";
        let tokens3 = tokenize_psct(text3);
        let chunk3 = chunk_sub_clause(&tokens3);
        let f3 = &chunk3.predicates[0];
        assert!(f3.obliques.iter().any(|o| matches!(
            o.role,
            ObliqueRole::Recipient {
                controller: TargetController::OpponentControl
            }
        )));
        assert_eq!(
            chunk3.infer_source_zones(&tokens3, &[DuelZone::Field]),
            vec![DuelZone::Field]
        );
        let top3 = chunk3.top_level_action_tokens(&tokens3);
        assert!(
            top3.iter().any(|t| t.is_word("opponent")),
            "Trailing recipient 'to your opponent' must not be excised with ScalarOrComparison"
        );

        let text4 =
            "Special Summon monsters from your GY, up to the number of monsters your opponent controls, in Defense Position.";
        let tokens4 = tokenize_psct(text4);
        let chunk4 = chunk_sub_clause(&tokens4);
        let f4 = &chunk4.predicates[0];
        assert!(f4
            .obliques
            .iter()
            .any(|o| o.role == ObliqueRole::ScalarOrComparison));
        assert!(f4
            .obliques
            .iter()
            .any(|o| o.role == ObliqueRole::RoleOrState
                && slice_text(&tokens4, o.span) == "in Defense Position"));
        assert_eq!(chunk4.infer_source_zones(&tokens4, &[]), vec![DuelZone::GY]);
    }

    #[test]
    fn relative_clause_internal_during_and_bounded_duration_timing() {
        // 1. "that was destroyed during this turn" inside relative clause must not swallow trailing "from your opponent's GY"
        let text1 =
            "Special Summon 1 monster that was destroyed during this turn from your opponent's GY.";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);
        let f1 = &chunk1.predicates[0];
        let obj1 = f1.object.as_ref().expect("object chunk");
        assert!(obj1.modifiers.iter().any(|m| {
            m.kind == ModifierKind::RelativeClause
                && slice_text(&tokens1, m.span) == "that was destroyed during this turn"
        }));
        assert!(f1.obliques.iter().any(|o| matches!(
            &o.role,
            ObliqueRole::Source {
                zones,
                controller: Some(TargetController::OpponentControl),
                ..
            } if zones.as_slice() == [DuelZone::GY]
        )));

        // 2. Swap Frog (#9126351): DurationOrTiming stops at comma before ExclusionExcept
        let text2 =
            "Normal Summon 1 monster during your Main Phase this turn, except \"Swap Frog\", in addition to your Normal Summon/Set.";
        let tokens2 = tokenize_psct(text2);
        let chunk2 = chunk_sub_clause(&tokens2);
        let top2 = chunk2.top_level_action_tokens(&tokens2);
        assert!(
            !top2.iter().any(|t| t.tok == Token::Except),
            "Exclusion 'except \"Swap Frog\"' after DurationOrTiming must be excised"
        );
    }

    #[test]
    fn tribute_imperative_verb_set_subjects_and_unclosed_subject_relative_clauses() {
        // 1. Imperative "Tribute" with relative clause and infinitive purpose clause
        let text1 = "Tribute 1 monster you control whose original Level is 5 or higher";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);
        assert!(chunk1.subject.head_span.is_none());
        assert_eq!(
            slice_text(&tokens1, chunk1.predicates[0].verb.span),
            "Tribute"
        );
        let loc1 = chunk1.resolve_location_semantics(&tokens1, &tokens1, true);
        assert_eq!(loc1.explicit_from_controller, TargetController::SelfControl);

        let text2 = "Tribute 1 monster to target 1 monster your opponent controls";
        let tokens2 = tokenize_psct(text2);
        let chunk2 = chunk_sub_clause(&tokens2);
        assert_eq!(chunk2.predicates.len(), 2);
        assert_eq!(
            slice_text(&tokens2, chunk2.predicates[0].verb.span),
            "Tribute"
        );
        assert!(chunk2.predicates[1].verb.is_infinitive_purpose);
        assert_eq!(
            slice_text(&tokens2, chunk2.predicates[1].verb.span),
            "to target"
        );

        // 2. Pre-nominal "Set" and "Normal Summoned/Set" subjects
        let text3 = "Set cards on the field cannot be destroyed by card effects.";
        let tokens3 = tokenize_psct(text3);
        let chunk3 = chunk_sub_clause(&tokens3);
        assert_eq!(
            slice_text(&tokens3, chunk3.subject.head_span.expect("subject head")),
            "Set cards"
        );
        assert_eq!(
            slice_text(&tokens3, chunk3.predicates[0].verb.span),
            "cannot be destroyed"
        );

        let text4 = "Normal Summoned/Set monsters your opponent controls lose 500 ATK.";
        let tokens4 = tokenize_psct(text4);
        let chunk4 = chunk_sub_clause(&tokens4);
        assert_eq!(
            slice_text(&tokens4, chunk4.subject.head_span.expect("subject head")),
            "Normal Summoned/Set monsters"
        );
        assert_eq!(slice_text(&tokens4, chunk4.predicates[0].verb.span), "lose");

        // 3. Unclosed relative clauses in nominal subjects (Zoodiac Ramram #4145852, Maiden in Love #8445808)
        let text5 =
            "An Xyz Monster whose original Type is Beast-Warrior and has this card as material gains this effect.";
        let tokens5 = tokenize_psct(text5);
        let chunk5 = chunk_sub_clause(&tokens5);
        assert_eq!(
            slice_text(&tokens5, chunk5.subject.head_span.expect("subject head")),
            "An Xyz Monster"
        );
        assert_eq!(
            slice_text(&tokens5, chunk5.predicates[0].verb.span),
            "gains"
        );

        let text6 = "Monsters your opponent controls that can attack must attack this card.";
        let tokens6 = tokenize_psct(text6);
        let chunk6 = chunk_sub_clause(&tokens6);
        assert_eq!(
            slice_text(&tokens6, chunk6.subject.head_span.expect("subject head")),
            "Monsters"
        );
        assert_eq!(
            slice_text(&tokens6, chunk6.predicates[0].verb.span),
            "must attack"
        );

        let text7 = "Monsters this card points to gain 500 ATK.";
        let tokens7 = tokenize_psct(text7);
        let chunk7 = chunk_sub_clause(&tokens7);
        assert_eq!(slice_text(&tokens7, chunk7.predicates[0].verb.span), "gain");
        assert!(!chunk7.predicates[0].verb.is_infinitive_purpose);
    }

    #[test]
    fn oblique_source_dest_guards_from_it_anaphora_and_comparative_benchmarks() {
        // 1. "at least" is an ObjectChunk quantifier, not an ObliqueRole::Source
        let text1 = "Destroy at least 1 monster your opponent controls.";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);
        assert!(chunk1.predicates[0].object.is_some());
        let loc1 = chunk1.resolve_location_semantics(&tokens1, &tokens1, true);
        assert_eq!(
            loc1.explicit_from_controller,
            TargetController::OpponentControl
        );

        // 2. "Place 1 card in your opponent's Spell & Trap Zone on the bottom of the Deck"
        let text2 = "Place 1 card in your opponent's Spell & Trap Zone on the bottom of the Deck.";
        let tokens2 = tokenize_psct(text2);
        let chunk2 = chunk_sub_clause(&tokens2);
        assert_eq!(
            chunk2.infer_source_zones(&tokens2, &[DuelZone::Hand, DuelZone::Deck, DuelZone::GY]),
            vec![DuelZone::SpellTrapZone]
        );
        let loc2 = chunk2.resolve_location_semantics(&tokens2, &tokens2, false);
        assert_eq!(
            loc2.explicit_from_controller,
            TargetController::OpponentControl
        );
        assert_eq!(loc2.explicit_to_controller, TargetController::Any);

        // 3. "instead of sending it to the GY" must not attach "to the GY" as a destination
        let text3 =
            "you can place it face-up in your Spell & Trap Zone as a Continuous Spell, instead of sending it to the GY.";
        let tokens3 = tokenize_psct(text3);
        let chunk3 = chunk_sub_clause(&tokens3);
        assert!(!chunk3.has_destination_zone(DuelZone::GY));
        let loc3 = chunk3.resolve_location_semantics(&tokens3, &tokens3, false);
        assert_eq!(loc3.explicit_to_controller, TargetController::SelfControl);
        assert!(!loc3.dest_inherits_source_owner);

        // 4. "from it" inside ObliqueRole::Source sets `is_anaphoric_object = true`
        let text4 = "choose 1 card from it to shuffle into the Deck";
        let tokens4 = tokenize_psct(text4);
        let chunk4 = chunk_sub_clause(&tokens4);
        let loc4 = chunk4.resolve_location_semantics(&tokens4, &tokens4, false);
        assert!(loc4.is_anaphoric_object);
        assert_eq!(chunk4.predicates.len(), 2);
        assert!(chunk4.predicates[1].verb.is_infinitive_purpose);

        // 5. Vanquish Soul Trinity Burst (#53330789): comparative benchmark inside relative clause must not bleed controller or anaphora
        let text5 = "return to the hand all cards your opponent controls that are in the same columns as the targeted monster you control and the monster(s) Special Summoned by this effect.";
        let tokens5 = tokenize_psct(text5);
        let chunk5 = chunk_sub_clause(&tokens5);
        let loc5 = chunk5.resolve_location_semantics(&tokens5, &tokens5, true);
        assert_eq!(
            loc5.explicit_from_controller,
            TargetController::OpponentControl
        );
        assert!(!loc5.is_anaphoric_object);
    }

    #[test]
    fn post_nominal_object_participial_passive_and_past_summon_origin_zones() {
        // 1. Dual Avatar Feet - Armored Un-Gyo (#7631534), Xyz Bento (#19272658), Hollow Giants (#15462014):
        //    "Special Summoned from the Extra Deck" is a post-nominal ParticipialPassive modifier on ObjectChunk,
        //    not a main-clause ObliqueRole::Source, and past-summon "from the Extra Deck" does not leak into infer_source_zones.
        let text1 = "target 1 face-up monster Special Summoned from the Extra Deck";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);
        let obj1 = chunk1.predicates[0].object.as_ref().expect("object chunk");
        assert!(obj1.modifiers.iter().any(|m| {
            m.kind == ModifierKind::ParticipialPassive
                && slice_text(&tokens1, m.span) == "Special Summoned from the Extra Deck"
        }));
        assert!(chunk1.predicates[0].obliques.is_empty());
        assert_eq!(
            chunk1.infer_source_zones(&tokens1, &[DuelZone::Field]),
            vec![DuelZone::Field]
        );

        let text2 = "target 1 monster on the field Special Summoned from the Extra Deck";
        let tokens2 = tokenize_psct(text2);
        let chunk2 = chunk_sub_clause(&tokens2);
        assert_eq!(
            chunk2.infer_source_zones(&tokens2, &[DuelZone::Field]),
            vec![DuelZone::Field]
        );

        let text3 = "Negate the effects of face-up monsters Special Summoned from the Extra Deck.";
        let doc3 = crate::compile_card_text(text3, None, None);
        let steps3 = doc3.all_visual_steps();
        assert_eq!(steps3.len(), 1);
        assert_eq!(steps3[0].from_zones, vec![DuelZone::Field]);
        assert!(!steps3[0].negates_summon);

        // 2. RelativeClause / Subject past-summon "from the Extra Deck" (#9000988, #21293424)
        let text4 = "Target 1 monster you control that was Special Summoned from the Extra Deck";
        let tokens4 = tokenize_psct(text4);
        let chunk4 = chunk_sub_clause(&tokens4);
        assert_eq!(
            chunk4.infer_source_zones(&tokens4, &[DuelZone::Field]),
            vec![DuelZone::MonsterZone]
        );

        let text5 = "Monsters Special Summoned from the Extra Deck cannot activate their effects.";
        let tokens5 = tokenize_psct(text5);
        let chunk5 = chunk_sub_clause(&tokens5);
        assert_eq!(
            chunk5.infer_source_zones(&tokens5, &[DuelZone::Field]),
            vec![DuelZone::Field]
        );

        // 3. "sent to the GY this turn" / "sent to your opponent's GY this turn" inside ParticipialPassive
        let text6 = "Add 1 monster sent to the GY this turn to your hand.";
        let tokens6 = tokenize_psct(text6);
        let chunk6 = chunk_sub_clause(&tokens6);
        let obj6 = chunk6.predicates[0].object.as_ref().expect("object chunk");
        assert!(obj6.modifiers.iter().any(|m| {
            m.kind == ModifierKind::ParticipialPassive
                && slice_text(&tokens6, m.span) == "sent to the GY this turn"
        }));
        assert_eq!(chunk6.infer_source_zones(&tokens6, &[]), vec![DuelZone::GY]);
        let loc6 = chunk6.resolve_location_semantics(&tokens6, &tokens6, false);
        assert_eq!(loc6.explicit_to_controller, TargetController::SelfControl);
        assert!(!loc6.dest_inherits_source_owner);

        let text7 = "Special Summon 1 monster sent to your opponent's GY this turn.";
        let tokens7 = tokenize_psct(text7);
        let chunk7 = chunk_sub_clause(&tokens7);
        assert!(chunk7.predicates[0].obliques.is_empty());
        assert_eq!(
            chunk7.infer_source_zones(&tokens7, &[DuelZone::Hand]),
            vec![DuelZone::GY]
        );
        let loc7 = chunk7.resolve_location_semantics(&tokens7, &tokens7, false);
        assert_eq!(
            loc7.explicit_from_controller,
            TargetController::OpponentControl
        );
        assert_eq!(loc7.explicit_to_controller, TargetController::Any);

        // 4. "changed to Defense Position by this effect" inside ParticipialPassive preserves ByThisEffect anaphora
        let text8 = "Destroy all monsters changed to Defense Position by this effect.";
        let tokens8 = tokenize_psct(text8);
        let chunk8 = chunk_sub_clause(&tokens8);
        let obj8 = chunk8.predicates[0].object.as_ref().expect("object chunk");
        assert_eq!(obj8.anaphora, AnaphoraKind::ByThisEffect);
        let loc8 = chunk8.resolve_location_semantics(&tokens8, &tokens8, true);
        assert!(loc8.is_anaphoric_object);
    }

    #[test]
    fn whose_excision_relative_clause_boundaries_and_coordinated_second_np() {
        // 1. "whose ..." relative clauses are excised by top_level_action_tokens so Pass 3B does not emit false steps
        for text in [
            "Destroy all monsters your opponent controls whose effects are negated.",
            "Destroy all monsters your opponent controls whose ATK is halved.",
            "Destroy all monsters your opponent controls whose Level is increased.",
        ] {
            let doc = crate::compile_card_text(text, None, None);
            let steps = doc.all_visual_steps();
            assert_eq!(steps.len(), 1, "Expected only Destroy step for: {text}");
            assert_eq!(
                steps[0].move_reason,
                Some(crate::visualizer::MoveReason::Destroy)
            );
        }

        // 2. Explicit relative clauses keep internal comparisons, participle-governed PPs, and benchmark PPs
        let text1 = "Target 1 monster that was sent from the hand to your GY";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);
        assert!(chunk1.predicates[0].obliques.is_empty());
        assert_eq!(
            chunk1.infer_source_zones(&tokens1, &[DuelZone::Field]),
            vec![DuelZone::GY]
        );
        let loc1 = chunk1.resolve_location_semantics(&tokens1, &tokens1, true);
        assert_eq!(loc1.explicit_from_controller, TargetController::SelfControl);

        let text2 = "Target 1 monster that was Special Summoned this turn from the Extra Deck";
        let tokens2 = tokenize_psct(text2);
        let chunk2 = chunk_sub_clause(&tokens2);
        assert!(chunk2.predicates[0].obliques.is_empty());
        assert_eq!(
            chunk2.infer_source_zones(&tokens2, &[DuelZone::Field]),
            vec![DuelZone::Field]
        );

        let text3 =
            "Target 1 monster you control whose original Type is the same as a monster in your opponent's GY";
        let tokens3 = tokenize_psct(text3);
        let chunk3 = chunk_sub_clause(&tokens3);
        assert!(chunk3.predicates[0].obliques.is_empty());
        assert_eq!(
            chunk3.infer_source_zones(&tokens3, &[DuelZone::Field]),
            vec![DuelZone::MonsterZone]
        );
        let loc3 = chunk3.resolve_location_semantics(&tokens3, &tokens3, true);
        assert_eq!(loc3.explicit_from_controller, TargetController::SelfControl);

        // 3. Branded Loss (#10065487): relative clause stops before coordinated second object NP "and 1 Fusion Monster you control"
        let text4 =
            "Target 1 monster your opponent controls that was Special Summoned from the Extra Deck and 1 Fusion Monster you control";
        let tokens4 = tokenize_psct(text4);
        let chunk4 = chunk_sub_clause(&tokens4);
        let top4 = chunk4.top_level_action_tokens(&tokens4);
        assert!(
            top4.iter().any(|t| t.is_word("fusion")),
            "Coordinated second object NP must not be swallowed or excised by preceding relative clause"
        );
        let loc4 = chunk4.resolve_location_semantics(&tokens4, &tokens4, true);
        assert_eq!(loc4.explicit_from_controller, TargetController::Either);
    }

    #[test]
    fn scalar_comparison_participle_recipients_and_multi_pp_spans() {
        // 1. "Gain LP equal to the battle damage inflicted to your opponent."
        let text1 = "Gain LP equal to the battle damage inflicted to your opponent.";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);
        assert!(
            !chunk1.predicates[0]
                .obliques
                .iter()
                .any(|o| o.role.is_recipient()),
            "'to your opponent' governed by 'inflicted' must remain inside ScalarOrComparison"
        );
        let loc1 = chunk1.resolve_location_semantics(&tokens1, &tokens1, false);
        assert_eq!(loc1.explicit_to_controller, TargetController::Any);

        // 2. "Inflict 300 damage to your opponent for each card shuffled into the Deck by this effect."
        let text2 =
            "Inflict 300 damage to your opponent for each card shuffled into the Deck by this effect.";
        let tokens2 = tokenize_psct(text2);
        let chunk2 = chunk_sub_clause(&tokens2);
        assert!(
            !chunk2.predicates[0]
                .obliques
                .iter()
                .any(|o| o.role.is_destination()),
            "'into the Deck' governed by 'shuffled' must remain inside ScalarOrComparison"
        );

        // 3. "sent from <Zone> to <Zone>" inside ScalarOrComparison
        let text3 =
            "Inflict damage to your opponent equal to the original ATK of the monster sent from the field to the GY.";
        let tokens3 = tokenize_psct(text3);
        let chunk3 = chunk_sub_clause(&tokens3);
        assert!(!chunk3.predicates[0]
            .obliques
            .iter()
            .any(|o| o.role.is_destination()));
        let loc3 = chunk3.resolve_location_semantics(&tokens3, &tokens3, false);
        assert!(!loc3.dest_inherits_source_owner);

        let text4 = "Draw 1 card for each card sent from your hand to the GY this turn.";
        let tokens4 = tokenize_psct(text4);
        let chunk4 = chunk_sub_clause(&tokens4);
        assert!(!chunk4.predicates[0]
            .obliques
            .iter()
            .any(|o| o.role.is_destination()));
    }

    #[test]
    fn leading_until_and_before_framing_clauses_and_opponent_next_turn() {
        // 1. "Until the end of this turn, your opponent cannot activate cards or effects."
        let text1 = "Until the end of this turn, your opponent cannot activate cards or effects.";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);
        assert_eq!(chunk1.leading_conditions.len(), 1);
        assert_eq!(
            chunk1.leading_conditions[0].kind,
            ConditionChunkKind::Framing
        );
        assert_eq!(chunk1.resolve_actor(), (ClauseActor::Opponent, false));
        assert!(chunk1.has_main_prohibition());

        // 2. Bujin Regalia - The Mirror (#35183853): "Until the end of your opponent's next turn, your opponent cannot..."
        let text2 =
            "Until the end of your opponent's next turn, your opponent cannot activate Spell/Trap Cards, or their effects.";
        let tokens2 = tokenize_psct(text2);
        let chunk2 = chunk_sub_clause(&tokens2);
        assert_eq!(chunk2.resolve_actor(), (ClauseActor::Opponent, false));
        assert!(chunk2.has_main_prohibition());
        assert!(!clause_mentions_opponent_card_or_zone(&tokens2[..9]));

        let doc2 = crate::compile_card_text(text2, None, None);
        let sent2 = doc2.all_sentences().next().expect("sentence");
        assert_eq!(
            sent2.resolution.sub_clauses[0].polarity,
            crate::types::ClausePolarity::Prohibition
        );
    }

    #[test]
    fn inline_subject_on_coordinated_frames_and_subordinate_relative_controller_isolation() {
        // 1. Coordinated second frame with nominal subject (`inline_subject`)
        let text1 =
            "Destroy 1 card you control, also monsters Special Summoned by this effect cannot attack.";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);
        assert_eq!(chunk1.predicates.len(), 2);
        let inline_subj1 = chunk1.predicates[1]
            .inline_subject
            .as_ref()
            .expect("inline_subject on coordinated second frame");
        assert!(inline_subj1
            .modifiers
            .iter()
            .any(|m| m.kind == ModifierKind::ParticipialPassive));
        let top1 = chunk1.top_level_action_tokens(&tokens1);
        assert!(
            !top1.iter().any(|t| t.is_word("summoned")),
            "Participial modifier on inline_subject must be excised from top_level_action_tokens"
        );

        let text2 =
            "Special Summon this card, also cards in your Pendulum Zones cannot be destroyed.";
        let tokens2 = tokenize_psct(text2);
        let chunk2 = chunk_sub_clause(&tokens2);
        assert_eq!(chunk2.predicates.len(), 2);
        assert!(chunk2.predicates[1].inline_subject.is_some());
        assert_eq!(
            chunk2.predicates[1].verb.polarity,
            VerbPolarity::ProhibitionCannot
        );
        assert!(
            chunk2.infer_source_zones(&tokens2, &[]).is_empty(),
            "Prohibition inline subject must not leak into affirmative infer_source_zones"
        );

        // 2. Subordinate `that ...` relative clauses do not override or merge into contact relative clause controllers
        let text3 =
            "Target 1 monster you control that was destroyed by battle with an opponent's monster";
        let tokens3 = tokenize_psct(text3);
        let chunk3 = chunk_sub_clause(&tokens3);
        let loc3 = chunk3.resolve_location_semantics(&tokens3, &tokens3, true);
        assert_eq!(loc3.explicit_from_controller, TargetController::SelfControl);

        let text4 = "Target 1 monster your opponent controls that battled a monster you control";
        let tokens4 = tokenize_psct(text4);
        let chunk4 = chunk_sub_clause(&tokens4);
        let loc4 = chunk4.resolve_location_semantics(&tokens4, &tokens4, true);
        assert_eq!(
            loc4.explicit_from_controller,
            TargetController::OpponentControl
        );

        // 3. Leading-condition opponent context is preserved in Pass 3B after skip_leading_condition_clause
        let text5 = "If your opponent controls a monster, banish 1 card from their GY.";
        let doc5 = crate::compile_card_text(text5, None, None);
        let steps5 = doc5.all_visual_steps();
        assert_eq!(steps5.len(), 1);
        assert_eq!(steps5[0].from_controller, TargetController::OpponentControl);
    }

    #[test]
    fn the_rest_of_zone_and_temporal_anaphora_bounds_safety() {
        // 1. `"the rest of your Deck"` where head NP ends at `"the rest"` before `"of"` must never panic
        let text1 = "Send the rest of your Deck to the GY.";
        let tokens1 = tokenize_psct(text1);
        let chunk1 = chunk_sub_clause(&tokens1);
        let obj1 = chunk1.predicates[0].object.as_ref().expect("object chunk");
        assert_eq!(obj1.anaphora, AnaphoraKind::PronounItThem);
        let doc1 = crate::compile_card_text(text1, None, None);
        assert!(!doc1.all_visual_steps().is_empty());

        // 2. Multi-clause `"Target 1 monster; destroy it, then send the rest of your hand to the GY."`
        let text2 = "Target 1 monster; destroy it, then send the rest of your hand to the GY.";
        let doc2 = crate::compile_card_text(text2, None, None);
        let steps2 = doc2.all_visual_steps();
        assert!(steps2.len() >= 3);

        // 3. Temporal `"for the rest of this turn"` must NOT be classified as card anaphora
        let text3 = "You cannot Special Summon monsters for the rest of this turn.";
        let tokens3 = tokenize_psct(text3);
        let chunk3 = chunk_sub_clause(&tokens3);
        let obj3 = chunk3.predicates[0].object.as_ref().expect("object chunk");
        assert_eq!(obj3.anaphora, AnaphoraKind::None);
        assert_eq!(
            detect_anaphora_in_range(&tokens3, 0, tokens3.len(), &[]),
            AnaphoraKind::None
        );

        let text4 = "Apply this effect for the rest of this Duel.";
        let tokens4 = tokenize_psct(text4);
        assert_eq!(
            detect_anaphora_in_range(&tokens4, 0, tokens4.len(), &[]),
            AnaphoraKind::None
        );
    }

    #[test]
    fn source_zones_mask_delegation_and_prohibition_exclusions() {
        // 1. Explicit Extra Deck prohibition with "except" keeps ExtraDeck only.
        let t1 = tokenize_psct(
            "You cannot Special Summon monsters from the Extra Deck, except Fusion Monsters.",
        );
        let c1 = chunk_sub_clause(&t1);
        assert_eq!(
            c1.infer_prohibition_zones_mask(&t1),
            duel_zone_mask_bit(DuelZone::ExtraDeck)
        );
        assert_eq!(c1.infer_source_zones(&t1, &[]), vec![DuelZone::ExtraDeck]);

        // 2. "except from <Zone>" and trailing "while ... in your hand" produce empty prohibition mask.
        for text in [
            "Cannot attack while you have any cards in your hand.",
            "You cannot Special Summon for the rest of this turn, except from your hand.",
            "You cannot Pendulum Summon, except from the Extra Deck.",
        ] {
            let toks = tokenize_psct(text);
            let chunk = chunk_sub_clause(&toks);
            assert_eq!(
                chunk.infer_prohibition_zones_mask(&toks),
                0,
                "Expected empty prohibition mask for `{text}`"
            );
        }

        // 3. Affirmative sibling frame before "but it cannot attack directly" does not leak into
        //    prohibition mask, while infer_source_zones preserves SpellTrapZone / MonsterZone / Field precedence
        //    and empty-mask default_zones fallback.
        let t3 = tokenize_psct(
            "Fusion Summon 1 Fusion Monster from your Extra Deck, by banishing Fusion Materials from your hand or GY, but it cannot attack directly this turn.",
        );
        let c3 = chunk_sub_clause(&t3);
        assert_eq!(c3.infer_prohibition_zones_mask(&t3), 0);

        let t_fallback = tokenize_psct("Destroy 1 card.");
        let c_fallback = chunk_sub_clause(&t_fallback);
        assert_eq!(
            c_fallback.infer_source_zones(&t_fallback, &[DuelZone::Field]),
            vec![DuelZone::Field]
        );

        let t_attached = tokenize_psct("Send 1 card attached to an Xyz Monster to the GY.");
        let c_attached = chunk_sub_clause(&t_attached);
        assert_eq!(
            c_attached.infer_source_zones(&t_attached, &[]),
            vec![DuelZone::XyzMaterial]
        );
    }

    #[test]
    fn neither_player_subject_propagates_prohibition_polarity_and_zones() {
        let cases: [(&str, u16); 4] = [
            (
                "Neither player can Special Summon monsters from the Extra Deck, except \"Amorphage\" monsters.",
                duel_zone_mask_bit(DuelZone::ExtraDeck),
            ),
            (
                "Neither player can return \"Stardust Dragon\", or a Synchro Monster that lists \"Stardust Dragon\" in its text, from the field to the Extra Deck.",
                duel_zone_mask_bit(DuelZone::Field) | duel_zone_mask_bit(DuelZone::ExtraDeck),
            ),
            (
                "Neither player can activate card effects in the GY.",
                duel_zone_mask_bit(DuelZone::GY),
            ),
            (
                "Neither player can banish cards from the GY.",
                duel_zone_mask_bit(DuelZone::GY),
            ),
        ];

        for (text, expected_mask) in cases {
            let toks = tokenize_psct(text);
            let chunk = chunk_sub_clause(&toks);
            assert!(
                chunk.has_main_prohibition(),
                "Expected has_main_prohibition() for `{text}`"
            );
            assert_eq!(
                chunk.infer_prohibition_zones_mask(&toks),
                expected_mask,
                "Unexpected prohibition mask for `{text}`"
            );
        }

        // Single-target possessive-anaphoric prohibitions (`"that Effect Monster's effects on the field"`,
        // `"that face-up monster's effects on the field"`) restrict a specific prior card rather than
        // declaring a zone-wide floodgate, so their prohibition zone mask remains 0.
        for text in [
            "neither player can activate that Effect Monster's effects on the field this turn.",
            "neither player can activate that face-up monster's effects on the field for the rest of this turn.",
        ] {
            let toks = tokenize_psct(text);
            let chunk = chunk_sub_clause(&toks);
            assert!(chunk.has_main_prohibition());
            assert_eq!(
                chunk.predicates[0].object.as_ref().map(|o| o.anaphora),
                Some(AnaphoraKind::PossessiveItsTheir),
                "Expected PossessiveItsTheir anaphora for `{text}`"
            );
            assert_eq!(
                chunk.infer_prohibition_zones_mask(&toks),
                0,
                "Possessive-anaphoric single-target prohibition must not emit zone mask for `{text}`"
            );
        }
    }
}
