use crate::app::{Route, WorkspaceTab};
use crate::components::master_duel_badges::render_master_duel_format_badges;
use crate::components::psct_inspector::is_step_range_active;
use crate::components::requirement_drawer::ResolvedArchetypeSection;
use crate::components::{resolve_highlighted_step_range, ActiveRequirementQuery};
use dioxus::prelude::*;
use std::borrow::Cow;
use std::rc::Rc;
use ygo_psct_core::db::{BanlistStatus, CardIndex};
use ygo_psct_core::gist::{CardGist, RulingCallout, TacticalCategory};
use ygo_psct_core::query::CardQuery;
use ygo_psct_core::svg_card::ocg_circled_number;
use ygo_psct_core::types::{
    classify_release_era, format_release_date_iso, CardData, PsctCohort, Span,
};
use ygo_psct_core::visualizer::VisualStep;

/// User-facing warning callout displayed when a card uses legacy pre-PSCT formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrePsctWarningNotice {
    pub cohort_slug: &'static str,
    pub title: &'static str,
    pub body: &'static str,
}

/// Returns a user-friendly warning callout when `card` is a corpus card in the
/// `LegacyPrePsct` cohort, or `None` for custom studio cards and `ModernPsct` / `EarlyPsct` cards.
#[inline]
pub fn pre_psct_warning_notice(card: &CardData) -> Option<PrePsctWarningNotice> {
    if card.id == 99999999 || card.psct_cohort() != PsctCohort::LegacyPrePsct {
        return None;
    }
    Some(PrePsctWarningNotice {
        cohort_slug: PsctCohort::LegacyPrePsct.css_slug(),
        title: "Older Card Text Formatting",
        body: "This card uses older text formatting and has not received a modern text update. Because of this formatting, the effect breakdown and rulings analysis may contain mistakes.",
    })
}

/// Formats Pendulum Scale summonable Level range note (`Scale L/R • Summons Lv 1–7`).
pub fn format_pendulum_scale_note(left_scale: u8, right_scale: u8) -> String {
    let eff_scale = left_scale.max(right_scale);
    if left_scale == right_scale {
        if eff_scale > 1 {
            format!(
                "Scale {left_scale} • Pendulum Summons Lv 1–{}",
                eff_scale - 1
            )
        } else {
            format!("Scale {left_scale}")
        }
    } else if eff_scale > 1 {
        format!(
            "Scale {left_scale}/{right_scale} • Pendulum Summons Lv 1–{}",
            eff_scale - 1
        )
    } else {
        format!("Scale {left_scale}/{right_scale}")
    }
}

/// Left-column Card Dossier & Tactical Gist Summary Board rendered directly beneath `CardSvgView`.
/// Emits zero artwork network requests, preserving 100% of `rate_limiter.rs` budgets for the right-hand workspace panes.
#[component]
pub fn CardDossierView(
    card: CardData,
    gist: Rc<CardGist>,
    visual_steps: Rc<[VisualStep]>,
    card_index: Signal<Rc<CardIndex>>,
    archetype_sections: Rc<[ResolvedArchetypeSection]>,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    active_effect_span: Signal<Option<Span>>,
    active_query: Signal<Option<ActiveRequirementQuery>>,
    is_playing: Signal<bool>,
    search_query: String,
) -> Element {
    let idx = card_index();
    let is_custom_card = card.id == 99999999;
    let eff_days = card.effective_release_date().unwrap_or(0);
    let release_iso = format_release_date_iso(eff_days);
    let release_era = classify_release_era(eff_days);

    let meta_flags = idx.card_meta_flags(card.id);
    let tcg_ban = meta_flags.tcg_ban();
    let ocg_ban = meta_flags.ocg_ban();
    let is_staple = meta_flags.is_staple();
    let pop_rank = idx.card_pop_rank(card.id);
    let mentions_count = idx.incoming_mentions_count(card.id);
    let canonical_id = card.canonical_id();
    let card_name_for_mentions = card.name.clone();

    let alias_target_name = if card.alias != 0 && card.alias != card.id {
        Some(
            idx.get_card(card.alias)
                .map(|c| c.name.clone())
                .unwrap_or_else(|| format!("#{:08}", card.alias)),
        )
    } else {
        None
    };

    let cond_alias_target_name = card
        .conditional_alias
        .filter(|&id| id != 0 && id != card.id)
        .map(|target_id| {
            idx.get_card(target_id)
                .map(|c| c.name.clone())
                .unwrap_or_else(|| format!("#{:08}", target_id))
        });

    let pendulum_note = if card.card_type.is_pendulum() {
        Some(format_pendulum_scale_note(
            card.left_scale(),
            card.right_scale(),
        ))
    } else {
        None
    };

    let has_role_tags = !gist.role_mask.is_empty();
    let has_identity_notes =
        alias_target_name.is_some() || cond_alias_target_name.is_some() || pendulum_note.is_some();
    let has_ledger = !archetype_sections.is_empty() || has_identity_notes;
    let pre_psct_warning = pre_psct_warning_notice(&card);
    let identity_label = if alias_target_name.is_none()
        && cond_alias_target_name.is_none()
        && pendulum_note.is_some()
    {
        "SCALES"
    } else {
        "IDENTITY"
    };

    rsx! {
        section {
            class: "card-dossier-panel",
            id: "card-dossier-panel",
            "data-card-id": "{card.id}",

            // Section 1: Card Telemetry 2x2 Key-Value Grid
            div {
                class: "dossier-meta-strip",
                id: "dossier-meta-strip",
                div {
                    class: "dossier-telemetry-grid",
                    // Cell 1: RELEASE
                    div {
                        class: "dossier-telemetry-cell",
                        span { class: "telemetry-cell-label", "RELEASE" }
                        div { class: "telemetry-cell-value",
                            if let Some(iso) = release_iso {
                                span {
                                    class: "dossier-release-date",
                                    "data-release-date": "{iso}",
                                    "{iso}"
                                }
                            } else if is_custom_card {
                                span {
                                    class: "dossier-release-date",
                                    "Sandbox"
                                }
                            } else {
                                span {
                                    class: "dossier-release-date muted",
                                    "Unreleased"
                                }
                            }
                            if is_custom_card {
                                span {
                                    class: "dossier-era-badge era-custom",
                                    "Custom Studio"
                                }
                            } else if let Some(era) = release_era {
                                span {
                                    class: "dossier-era-badge era-{era.css_slug()}",
                                    "data-era": "{era.css_slug()}",
                                    "{era.label()}"
                                }
                            }
                        }
                    }

                    // Cell 2: FORMAT STATUS
                    div {
                        class: "dossier-telemetry-cell",
                        span { class: "telemetry-cell-label", "FORMAT STATUS" }
                        div { class: "telemetry-cell-value",
                            span {
                                class: "dossier-ban-badge ban-{tcg_ban.css_slug()}",
                                "data-banlist-tcg": "{tcg_ban.css_slug()}",
                                span { class: "ban-status-dot" }
                                "{tcg_ban.tcg_badge_label()}"
                            }
                            if ocg_ban != BanlistStatus::Unlimited && ocg_ban != tcg_ban {
                                span {
                                    class: "dossier-ban-badge ban-{ocg_ban.css_slug()}",
                                    "data-banlist-ocg": "{ocg_ban.css_slug()}",
                                    "{ocg_ban.ocg_badge_label()}"
                                }
                            }
                            {render_master_duel_format_badges(card.id, meta_flags, false)}
                            if is_staple {
                                span {
                                    class: "dossier-staple-badge",
                                    "data-staple": "true",
                                    title: "Competitive format staple card",
                                    "★ Staple"
                                }
                            }
                        }
                    }

                    // Cell 3: POPULARITY
                    div {
                        class: "dossier-telemetry-cell",
                        span { class: "telemetry-cell-label", "POPULARITY" }
                        div { class: "telemetry-cell-value",
                            if let Some(rank) = pop_rank {
                                span {
                                    class: "dossier-pop-badge",
                                    "data-pop-rank": "{rank}",
                                    title: "Composite Popularity Rank #{rank}",
                                    "#{rank}"
                                }
                                span { class: "telemetry-subnote", "Global Rank" }
                            } else {
                                span {
                                    class: "dossier-pop-badge unranked",
                                    "Unranked"
                                }
                            }
                        }
                    }

                    // Cell 4: CARD MENTIONS
                    div {
                        class: "dossier-telemetry-cell",
                        span { class: "telemetry-cell-label", "CARD MENTIONS" }
                        div { class: "telemetry-cell-value",
                            if mentions_count > 0 {
                                button {
                                    r#type: "button",
                                    class: "dossier-centrality-pill clickable",
                                    id: "dossier-mentions-pill",
                                    "data-mentions-count": "{mentions_count}",
                                    title: "Click to view all {mentions_count} cards whose text mentions \"{card.name}\"",
                                    onclick: move |_| {
                                        active_query.set(Some(ActiveRequirementQuery {
                                            label: format!("Mentioned by {mentions_count} cards (\"{}\")", card_name_for_mentions),
                                            rule_note: "Cards whose text explicitly references this card's exact name.".to_string(),
                                            query: CardQuery::MentionsCard(canonical_id),
                                        }));
                                    },
                                    span { class: "centrality-count-num", "{mentions_count}" }
                                    span { "Cards Mention ↗" }
                                }
                            } else {
                                span {
                                    class: "dossier-centrality-pill muted",
                                    id: "dossier-mentions-pill",
                                    "data-mentions-count": "0",
                                    "0 Direct Mentions"
                                }
                            }
                        }
                    }
                }

                if let Some(warning) = pre_psct_warning {
                    div {
                        class: "dossier-pre-psct-warning psct-cohort-warning cohort-legacy-pre-psct",
                        id: "dossier-pre-psct-warning",
                        role: "note",
                        "data-psct-cohort": "{warning.cohort_slug}",
                        div {
                            class: "pre-psct-warning-header",
                            span {
                                class: "pre-psct-warning-icon",
                                "aria-hidden": "true",
                                "⚠"
                            }
                            span {
                                class: "pre-psct-warning-title",
                                "{warning.title}"
                            }
                        }
                        p {
                            class: "pre-psct-warning-body",
                            "{warning.body}"
                        }
                    }
                }

                // Section 2: Deckbuilding & Archetype Ledger
                if has_ledger {
                    div {
                        class: "dossier-ledger",
                        if !archetype_sections.is_empty() {
                            div {
                                class: "dossier-ledger-row",
                                span { class: "dossier-ledger-label", "ARCHETYPE" }
                                div { class: "dossier-ecosystem-row",
                                    for arch in archetype_sections.iter() {
                                        {
                                            let arch_name = arch.name.clone();
                                            let arch_count = arch.cards.len();
                                            let q_for_arch = search_query.clone();
                                            rsx! {
                                                Link {
                                                    key: "dossier-arch-{arch_name}",
                                                    to: Route::CardTab {
                                                        card_id: card.id,
                                                        tab: WorkspaceTab::Archetype,
                                                        q: q_for_arch,
                                                    },
                                                    class: "dossier-archetype-pill",
                                                    "data-archetype-pill": "{arch_name}",
                                                    title: "View {arch_count} cards in the \"{arch_name}\" archetype",
                                                    onclick: move |_| {
                                                        active_query.set(None);
                                                    },
                                                    span { class: "arch-pill-name", "{arch_name}" }
                                                    span { class: "arch-pill-count", "{arch_count}" }
                                                    span { class: "arch-pill-arrow", "↗" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        if has_identity_notes {
                            div {
                                class: "dossier-ledger-row",
                                span { class: "dossier-ledger-label", "{identity_label}" }
                                div { class: "dossier-identity-notes",
                                    if let Some(alias_name) = alias_target_name {
                                        span {
                                            class: "dossier-identity-note identity-always-alias",
                                            "Always treated as \"{alias_name}\""
                                        }
                                    }
                                    if let Some(cond_name) = cond_alias_target_name {
                                        span {
                                            class: "dossier-identity-note identity-cond-alias",
                                            "Treated as \"{cond_name}\" on field/GY"
                                        }
                                    }
                                    if let Some(p_note) = pendulum_note {
                                        span {
                                            class: "dossier-identity-note identity-pendulum-scale",
                                            "{p_note}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Section 3: Tactical Mechanics & Rulings Matrix
            if has_role_tags || !gist.callouts.is_empty() {
                div {
                    class: "dossier-tactical-board",
                    div {
                        class: "dossier-section-header",
                        span { class: "recipes-header-title", "TACTICAL PROFILE" }
                        span { class: "recipes-header-hint", "Roles & Rulings" }
                    }
                    if has_role_tags {
                        div {
                            class: "dossier-role-matrix dossier-gist-tags",
                            id: "dossier-gist-tags",
                            for cat in TacticalCategory::ALL {
                                {
                                    let mut cat_iter = gist.role_mask.iter_category(cat).peekable();
                                    if cat_iter.peek().is_some() {
                                        let cat_slug = cat.css_slug();
                                        let cat_label = cat.label();
                                        rsx! {
                                            div {
                                                key: "role-cat-row-{cat_slug}",
                                                class: "dossier-role-row",
                                                span {
                                                    class: "dossier-role-cat-label cat-{cat_slug}",
                                                    "{cat_label}"
                                                }
                                                div {
                                                    class: "dossier-role-cat-tags",
                                                    for tag in cat_iter {
                                                        {
                                                            let tag_label = tag.label();
                                                            rsx! {
                                                                span {
                                                                    key: "role-{tag:?}",
                                                                    class: "dossier-role-tag role-cat-{cat_slug}",
                                                                    "data-role-tag": "{tag:?}",
                                                                    "data-role-category": "{cat_slug}",
                                                                    title: "{cat_label}: {tag_label}",
                                                                    "{tag_label}"
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    } else {
                                        rsx! {}
                                    }
                                }
                            }
                        }
                    }

                    if !gist.callouts.is_empty() {
                        div {
                            class: "dossier-ruling-row dossier-ruling-badges",
                            id: "dossier-ruling-badges",
                            span { class: "dossier-ruling-label", "RULINGS" }
                            div {
                                class: "dossier-ruling-list",
                                for (c_idx, callout) in gist.callouts.iter().copied().enumerate() {
                                    {
                                        let slug = callout.css_slug();
                                        let tooltip = callout.ruling_tooltip();
                                        let badge_label: Cow<'static, str> = match callout {
                                            RulingCallout::AlwaysTreatedAs { target_id } if target_id != 0 => {
                                                if let Some(t_card) = idx.get_card(target_id) {
                                                    Cow::Owned(format!("Always \"{}\"", t_card.name))
                                                } else {
                                                    Cow::Borrowed(callout.badge_label())
                                                }
                                            }
                                            RulingCallout::ConditionalAlias { target_id } if target_id != 0 => {
                                                if let Some(t_card) = idx.get_card(target_id) {
                                                    Cow::Owned(format!("Field/GY \"{}\"", t_card.name))
                                                } else {
                                                    Cow::Borrowed(callout.badge_label())
                                                }
                                            }
                                            _ => Cow::Borrowed(callout.badge_label()),
                                        };
                                        rsx! {
                                            span {
                                                key: "callout-{c_idx}-{slug}",
                                                class: "dossier-ruling-badge ruling-{slug}",
                                                "data-ruling-callout": "{slug}",
                                                title: "{tooltip}",
                                                span { class: "ruling-badge-text", "{badge_label}" }
                                                span { class: "ruling-info-icon", "ⓘ" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Section 4: Interactive Effect Recipe Table
            if !gist.recipes.is_empty() {
                div {
                    class: "dossier-effect-recipes",
                    id: "dossier-effect-recipes",
                    div {
                        class: "dossier-recipes-header",
                        span { class: "recipes-header-title", "EFFECT RECIPES" }
                        span { class: "recipes-header-hint", "Click to highlight" }
                    }
                    for (r_idx, recipe) in gist.recipes.iter().enumerate() {
                        {
                            let r_span = recipe.block_span;
                            let r_start = recipe.step_start;
                            let r_count = recipe.step_count;
                            let win_slug = recipe.window.css_slug();
                            let loc_slug = recipe.location.css_slug();
                            let primary_win = recipe.primary_window_badge();
                            let loc_badge = recipe.location_badge();
                            let num_badge: Option<Cow<'static, str>> = match (recipe.is_pendulum, recipe.effect_index) {
                                (true, Some(n)) => Some(Cow::Owned(format!("P{}", ocg_circled_number(n)))),
                                (false, Some(n)) => Some(Cow::Borrowed(ocg_circled_number(n))),
                                (true, None) => Some(Cow::Borrowed("P")),
                                (false, None) => None,
                            };
                            let selected_span = active_effect_span();
                            let is_span_selected = selected_span == Some(r_span);
                            let is_single_passive_default = selected_span.is_none()
                                && visual_steps.is_empty()
                                && gist.recipes.len() == 1
                                && r_count == 0;
                            let is_step_selected = selected_span.is_none()
                                && r_count > 0
                                && is_step_range_active(
                                    &visual_steps,
                                    active_step_idx(),
                                    active_step_range(),
                                    r_start,
                                    r_count,
                                );
                            let is_row_active =
                                is_span_selected || is_single_passive_default || is_step_selected;
                            let row_cls = if is_row_active {
                                "dossier-recipe-row active"
                            } else {
                                "dossier-recipe-row"
                            };
                            let steps_for_click = Rc::clone(&visual_steps);
                            let steps_for_hover = Rc::clone(&visual_steps);
                            let summary_text = recipe.summary.as_str();
                            let split_formula = summary_text.split_once(" -> ");
                            let step_meta_label: Cow<'static, str> = match r_count {
                                0 => Cow::Borrowed("Passive"),
                                1 => Cow::Borrowed("1 step"),
                                n => Cow::Owned(format!("{n} steps")),
                            };

                            rsx! {
                                button {
                                    key: "recipe-{r_idx}-{r_span.start}",
                                    r#type: "button",
                                    class: "{row_cls}",
                                    "data-recipe-index": "{r_idx}",
                                    "data-block-span": "{r_span.start}..{r_span.end}",
                                    "data-step-start": "{r_start}",
                                    "data-step-count": "{r_count}",
                                    "data-recipe-window": "{win_slug}",
                                    "data-recipe-location": "{loc_slug}",
                                    onclick: move |_| {
                                        is_playing.set(false);
                                        active_effect_span.set(Some(r_span));
                                        if r_count > 0 && !steps_for_click.is_empty() {
                                            let range = resolve_highlighted_step_range(
                                                &steps_for_click,
                                                r_start,
                                                r_count,
                                            );
                                            active_step_idx.set(Some(range.0));
                                            active_step_range.set(range);
                                        } else {
                                            active_step_idx.set(None);
                                            active_step_range.set((0, 0));
                                        }
                                    },
                                    onmouseenter: move |_| {
                                        if !crate::bridge::is_coarse_touch_environment() && !is_playing() {
                                            active_effect_span.set(Some(r_span));
                                            if r_count > 0 && !steps_for_hover.is_empty() {
                                                let range = resolve_highlighted_step_range(
                                                    &steps_for_hover,
                                                    r_start,
                                                    r_count,
                                                );
                                                active_step_idx.set(Some(range.0));
                                                active_step_range.set(range);
                                            } else {
                                                active_step_idx.set(None);
                                                active_step_range.set((0, 0));
                                            }
                                        }
                                    },
                                    div {
                                        class: "dossier-recipe-head",
                                        div {
                                            class: "recipe-head-left",
                                            if let Some(badge) = num_badge {
                                                span { class: "recipe-num-badge", "{badge}" }
                                            }
                                            if let Some((w_lbl, w_slug)) = primary_win {
                                                span {
                                                    class: "recipe-window-badge dossier-recipe-window window-{w_slug}",
                                                    "{w_lbl}"
                                                }
                                            }
                                            if let Some((l_lbl, l_slug)) = loc_badge {
                                                span {
                                                    class: "recipe-window-badge dossier-recipe-loc loc-{l_slug}",
                                                    "{l_lbl}"
                                                }
                                            }
                                        }
                                        span {
                                            class: "recipe-step-pill",
                                            "{step_meta_label}"
                                        }
                                    }
                                    div {
                                        class: "dossier-recipe-formula recipe-summary-text",
                                        if let Some((cost_part, outcome_part)) = split_formula {
                                            span { class: "recipe-formula-cost dossier-recipe-cost", "{cost_part}" }
                                            span { class: "recipe-formula-arrow", " → " }
                                            span { class: "recipe-formula-outcome dossier-recipe-outcome", "{outcome_part}" }
                                        } else {
                                            span { class: "recipe-formula-outcome dossier-recipe-outcome", "{summary_text}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ygo_psct_core::types::{Attribute, CardType, Race};

    fn sample_card(id: u32, card_type: CardType, desc: &str, cohort: PsctCohort) -> CardData {
        let mut card = CardData {
            id,
            name: "Sample Card".to_string(),
            desc: desc.to_string(),
            card_type,
            atk: 1000,
            def: 1000,
            level: 4,
            race: Race::FIEND,
            attribute: Attribute::DARK,
            setcode: 0,
            alias: 0,
            conditional_alias: None,
            art: None,
            release_date: 1500,
        };
        card.set_psct_cohort(cohort);
        card
    }

    #[test]
    fn pre_psct_warning_notice_emits_clear_notice_only_for_legacy_pre_psct_corpus_cards() {
        let legacy_card = sample_card(
            3078576,
            CardType::MONSTER | CardType::EFFECT | CardType::SPIRIT,
            "This card cannot be Special Summoned. This card returns to the owner's hand during the End Phase of the turn that this card is Normal Summoned or flipped face-up. When this card inflicts Battle Damage to your opponent's Life Points, your opponent skips their next Draw Phase.",
            PsctCohort::LegacyPrePsct,
        );
        let notice = pre_psct_warning_notice(&legacy_card)
            .expect("LegacyPrePsct corpus card should produce a warning notice");
        assert_eq!(notice.cohort_slug, "legacy-pre-psct");
        assert_eq!(notice.title, "Older Card Text Formatting");
        assert!(
            notice.body.contains("older text formatting")
                && notice.body.contains("modern text update")
                && notice.body.contains("may contain mistakes"),
            "warning body must explain in plain language that older formatting may cause mistakes: {}",
            notice.body
        );
        for text in [notice.title, notice.body] {
            let lower = text.to_ascii_lowercase();
            for jargon in ["psct", "ast", "compiler", "lexer", "parser", "errata"] {
                assert!(
                    !lower.contains(jargon),
                    "user-facing warning copy must not contain jargon '{jargon}': {text}"
                );
            }
        }

        let early_psct_card = sample_card(
            83764718,
            CardType::SPELL,
            "Target 1 monster in either player's Graveyard; Special Summon it.",
            PsctCohort::EarlyPsct,
        );
        assert_eq!(pre_psct_warning_notice(&early_psct_card), None);

        let modern_psct_card = sample_card(
            14558127,
            CardType::MONSTER | CardType::EFFECT | CardType::TUNER,
            "When a card or effect is activated that includes any of these effects (Quick Effect): You can discard this card; negate that effect.",
            PsctCohort::ModernPsct,
        );
        assert_eq!(pre_psct_warning_notice(&modern_psct_card), None);

        let custom_studio_card = sample_card(
            99999999,
            CardType::SPELL,
            "Select 1 monster on your side of the field and remove it from play.",
            PsctCohort::LegacyPrePsct,
        );
        assert_eq!(
            pre_psct_warning_notice(&custom_studio_card),
            None,
            "Custom Studio sandbox card should not show a legacy corpus print warning"
        );
    }

    #[test]
    fn format_pendulum_scale_note_handles_symmetric_asymmetric_and_low_scales() {
        assert_eq!(
            format_pendulum_scale_note(8, 8),
            "Scale 8 • Pendulum Summons Lv 1–7"
        );
        assert_eq!(
            format_pendulum_scale_note(1, 8),
            "Scale 1/8 • Pendulum Summons Lv 1–7"
        );
        assert_eq!(format_pendulum_scale_note(1, 1), "Scale 1");
        assert_eq!(format_pendulum_scale_note(0, 1), "Scale 0/1");
    }
}
