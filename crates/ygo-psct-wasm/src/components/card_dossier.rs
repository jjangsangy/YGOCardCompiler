use crate::app::{Route, WorkspaceTab};
use crate::components::duel_board::{
    apply_effect_entry_stop_to_signals, bump_selection_version, format_visible_step_count_pill,
    resolve_effect_entry_selection, resolve_or_compute_board_meta_cached,
    visible_step_count_in_range, BoardMetaCacheEntry, CachedBoardMeta, PassiveBulletSelection,
};
use crate::components::master_duel_badges::render_master_duel_format_badges;
use crate::components::psct_inspector::is_step_range_active;
use crate::components::requirement_drawer::ResolvedArchetypeSection;
use crate::components::ActiveRequirementQuery;
use dioxus::prelude::*;
use std::borrow::Cow;
use std::rc::Rc;
use ygo_psct_core::db::{BanlistStatus, CardIndex};
use ygo_psct_core::gist::{CardGist, RulingCallout, TacticalCategory};
use ygo_psct_core::query::CardQuery;
use ygo_psct_core::svg_card::ocg_circled_number;
use ygo_psct_core::types::{
    classify_release_era, format_release_date_iso, CardData, CardDocument, CardType, LinkMarkers,
    PsctCohort, Span,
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
            format!("Scale {left_scale} • Summons Lv 1–{}", eff_scale - 1)
        } else {
            format!("Scale {left_scale}")
        }
    } else if eff_scale > 1 {
        format!(
            "Scale {left_scale}/{right_scale} • Summons Lv 1–{}",
            eff_scale - 1
        )
    } else {
        format!("Scale {left_scale}/{right_scale}")
    }
}

/// Shared state transition invoked when clicking a `.dossier-recipe-row` button in `CardDossierView`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_recipe_row_selection(
    visual_steps: &[VisualStep],
    board_meta: &CachedBoardMeta,
    card_id: u32,
    r_span: Span,
    r_start: usize,
    r_count: usize,
    mut active_effect_span: Signal<Option<Span>>,
    active_step_idx: Signal<Option<usize>>,
    active_step_range: Signal<(usize, usize)>,
    branch_step_filter: Option<Signal<Option<Rc<[usize]>>>>,
    active_passive_bullet: Option<Signal<Option<PassiveBulletSelection>>>,
    selection_version: Option<Signal<u32>>,
) {
    let before = (
        *active_effect_span.peek(),
        *active_step_idx.peek(),
        *active_step_range.peek(),
        branch_step_filter.as_ref().and_then(|s| s.peek().clone()),
        active_passive_bullet.as_ref().and_then(|s| *s.peek()),
    );
    active_effect_span.set(Some(r_span));
    let entry = resolve_effect_entry_selection(
        visual_steps,
        &board_meta.modal_groups,
        Some(r_span),
        r_start,
        r_count,
    );
    apply_effect_entry_stop_to_signals(
        entry,
        card_id,
        board_meta.actionable_tabs.len() >= 2,
        branch_step_filter,
        active_passive_bullet,
        active_step_idx,
        active_step_range,
    );
    let after = (
        *active_effect_span.peek(),
        *active_step_idx.peek(),
        *active_step_range.peek(),
        branch_step_filter.as_ref().and_then(|s| s.peek().clone()),
        active_passive_bullet.as_ref().and_then(|s| *s.peek()),
    );
    if after != before {
        bump_selection_version(selection_version);
    }
}

/// Left-column Card Dossier & Tactical Gist Summary Board rendered directly beneath `CardSvgView`.
/// Emits zero artwork network requests, preserving 100% of `rate_limiter.rs` budgets for the right-hand workspace panes.
/// Display-layer role-tag visibility filter: hides redundant `MonsterNegate` / `SpellTrapNegate`
/// badges when `OmniNegate` is already present on the card, without mutating `gist.role_mask`.
#[inline]
pub(crate) fn is_role_tag_visible_in_ui(
    role_mask: ygo_psct_core::gist::RoleTagMask,
    tag: ygo_psct_core::gist::TacticalRoleTag,
) -> bool {
    !(role_mask.contains(ygo_psct_core::gist::TacticalRoleTag::OmniNegate)
        && matches!(
            tag,
            ygo_psct_core::gist::TacticalRoleTag::MonsterNegate
                | ygo_psct_core::gist::TacticalRoleTag::SpellTrapNegate
        ))
}

/// Display-layer ruling-callout visibility filter: hides alias callout badges already displayed
/// in the Identity note row without mutating `gist.callouts`.
#[inline]
pub(crate) fn is_callout_visible_in_ui(
    callout: RulingCallout,
    has_always_alias_note: bool,
    has_cond_alias_note: bool,
) -> bool {
    !matches!(
        callout,
        RulingCallout::AlwaysTreatedAs { target_id } if target_id != 0 && has_always_alias_note
    ) && !matches!(
        callout,
        RulingCallout::ConditionalAlias { target_id } if target_id != 0 && has_cond_alias_note
    )
}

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
    #[props(default)] selection_version: Option<Signal<u32>>,
    search_query: String,
    #[props(default)] document: Option<Rc<CardDocument>>,
    #[props(default)] board_meta: Option<Rc<CachedBoardMeta>>,
    #[props(default)] branch_step_filter: Option<Signal<Option<Rc<[usize]>>>>,
    #[props(default)] active_passive_bullet: Option<Signal<Option<PassiveBulletSelection>>>,
) -> Element {
    let local_board_meta_cache =
        use_hook(|| Rc::new(std::cell::RefCell::new(None::<BoardMetaCacheEntry>)));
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
    let has_always_alias_note = alias_target_name.is_some();
    let has_cond_alias_note = cond_alias_target_name.is_some();
    let visible_callouts: Vec<RulingCallout> = gist
        .callouts
        .iter()
        .copied()
        .filter(|&c| is_callout_visible_in_ui(c, has_always_alias_note, has_cond_alias_note))
        .collect();
    let has_identity_notes =
        has_always_alias_note || has_cond_alias_note || pendulum_note.is_some();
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
                                            "Alias: \"{alias_name}\" (Always)"
                                        }
                                    }
                                    if let Some(cond_name) = cond_alias_target_name {
                                        span {
                                            class: "dossier-identity-note identity-cond-alias",
                                            "Alias: \"{cond_name}\" (Field/GY)"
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
            if has_role_tags || !visible_callouts.is_empty() {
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
                                                    for tag in cat_iter.filter(|&t| {
                                                        is_role_tag_visible_in_ui(gist.role_mask, t)
                                                    }) {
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

                    if !visible_callouts.is_empty() {
                        div {
                            class: "dossier-ruling-row dossier-ruling-badges",
                            id: "dossier-ruling-badges",
                            span { class: "dossier-ruling-label", "RULINGS" }
                            div {
                                class: "dossier-ruling-list",
                                for (c_idx, callout) in visible_callouts.iter().copied().enumerate() {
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
                {
                    let resolved_board_meta = match board_meta.as_ref() {
                        Some(meta) => Rc::clone(meta),
                        None => {
                            let link_markers = card
                                .card_type
                                .contains(CardType::LINK)
                                .then_some(LinkMarkers::from_bits_truncate(card.def as u32));
                            resolve_or_compute_board_meta_cached(
                                &local_board_meta_cache,
                                document.as_ref(),
                                Some(&gist),
                                &visual_steps,
                                Some(card.card_type),
                                link_markers,
                            )
                        }
                    };
                    let card_id_for_recipes = card.id;
                    rsx! {
                div {
                    class: "dossier-effect-recipes",
                    id: "dossier-effect-recipes",
                    div {
                        class: "dossier-recipes-header",
                        span { class: "recipes-header-title", "EFFECT RECIPES" }
                        span { class: "recipes-header-hint", "Click to select" }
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
                            let meta_for_click = Rc::clone(&resolved_board_meta);
                            let filter_sig = branch_step_filter;
                            let summary_text = recipe.summary.as_str();
                            let split_formula = summary_text.split_once(" -> ");
                            let r_visible_count =
                                visible_step_count_in_range(&visual_steps, r_start, r_count);
                            let step_meta_label = format_visible_step_count_pill(r_visible_count);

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
                                        apply_recipe_row_selection(
                                            &steps_for_click,
                                            &meta_for_click,
                                            card_id_for_recipes,
                                            r_span,
                                            r_start,
                                            r_count,
                                            active_effect_span,
                                            active_step_idx,
                                            active_step_range,
                                            filter_sig,
                                            active_passive_bullet,
                                            selection_version,
                                        );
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
        assert_eq!(format_pendulum_scale_note(8, 8), "Scale 8 • Summons Lv 1–7");
        assert_eq!(
            format_pendulum_scale_note(1, 8),
            "Scale 1/8 • Summons Lv 1–7"
        );
        assert_eq!(format_pendulum_scale_note(1, 1), "Scale 1");
        assert_eq!(format_pendulum_scale_note(0, 1), "Scale 0/1");
    }

    #[test]
    fn effect_recipes_always_render_without_hover_board_mutation_and_sync_with_board_tabs() {
        use crate::components::card_hover_preview::tests::TestDom;
        use crate::components::duel_board::derive_actionable_effect_tabs_with_auras;
        use crate::components::duel_board_aura::extract_modal_branch_groups;
        use dioxus::dioxus_core::VirtualDom;
        use std::cell::RefCell;
        use ygo_psct_core::gist::extract_card_gist;

        #[derive(Clone, Debug, Default, PartialEq, Eq)]
        struct ClickStateSnapshot {
            active_step_idx: Option<usize>,
            active_step_range: (usize, usize),
            active_effect_span: Option<Span>,
            is_playing: bool,
            selection_version: u32,
            branch_step_filter: Option<Vec<usize>>,
            active_passive_bullet: Option<PassiveBulletSelection>,
        }

        type RecipeClicker = Rc<RefCell<Option<Box<dyn FnMut(usize)>>>>;

        #[derive(Props, Clone)]
        struct DossierHarnessProps {
            card: CardData,
            gist: Rc<CardGist>,
            visual_steps: Rc<[VisualStep]>,
            document: Rc<CardDocument>,
            board_meta: Rc<CachedBoardMeta>,
            card_index: Rc<CardIndex>,
            initial_passive_bullet: Option<PassiveBulletSelection>,
            snapshot: Rc<RefCell<ClickStateSnapshot>>,
            clicker: RecipeClicker,
        }
        impl PartialEq for DossierHarnessProps {
            fn eq(&self, other: &Self) -> bool {
                self.card.id == other.card.id
                    && self.initial_passive_bullet == other.initial_passive_bullet
            }
        }

        #[component]
        fn DossierHarness(props: DossierHarnessProps) -> Element {
            let card_index = use_signal(|| Rc::clone(&props.card_index));
            let active_step_idx = use_signal(|| Some(0usize));
            let active_step_range = use_signal(|| (0usize, 1usize));
            let active_effect_span = use_signal(|| None::<Span>);
            let active_query = use_signal(|| None::<ActiveRequirementQuery>);
            let is_playing = use_signal(|| true);
            let selection_version = use_signal(|| 0u32);
            let branch_step_filter = use_signal(|| None::<Rc<[usize]>>);
            let active_passive_bullet = use_signal(|| props.initial_passive_bullet);

            *props.snapshot.borrow_mut() = ClickStateSnapshot {
                active_step_idx: active_step_idx(),
                active_step_range: active_step_range(),
                active_effect_span: active_effect_span(),
                is_playing: is_playing(),
                selection_version: selection_version(),
                branch_step_filter: branch_step_filter().map(|f| f.to_vec()),
                active_passive_bullet: active_passive_bullet(),
            };

            let steps_cb = Rc::clone(&props.visual_steps);
            let gist_cb = Rc::clone(&props.gist);
            let meta_cb = Rc::clone(&props.board_meta);
            let card_id_cb = props.card.id;
            *props.clicker.borrow_mut() = Some(Box::new(move |recipe_idx: usize| {
                let recipe = &gist_cb.recipes[recipe_idx];
                apply_recipe_row_selection(
                    &steps_cb,
                    &meta_cb,
                    card_id_cb,
                    recipe.block_span,
                    recipe.step_start,
                    recipe.step_count,
                    active_effect_span,
                    active_step_idx,
                    active_step_range,
                    Some(branch_step_filter),
                    Some(active_passive_bullet),
                    Some(selection_version),
                );
            }));

            rsx! {
                CardDossierView {
                    card: props.card,
                    gist: props.gist,
                    visual_steps: props.visual_steps,
                    card_index,
                    archetype_sections: Rc::from(Vec::new()),
                    active_step_idx,
                    active_step_range,
                    active_effect_span,
                    active_query,
                    selection_version: Some(selection_version),
                    search_query: String::new(),
                    document: Some(props.document),
                    board_meta: Some(props.board_meta),
                    branch_step_filter: Some(branch_step_filter),
                    active_passive_bullet: Some(active_passive_bullet),
                }
            }
        }

        let build_meta = |card: &CardData,
                          doc: &Rc<CardDocument>,
                          gist: &Rc<CardGist>,
                          steps: &Rc<[VisualStep]>| {
            let cache = RefCell::new(None::<BoardMetaCacheEntry>);
            resolve_or_compute_board_meta_cached(
                &cache,
                Some(doc),
                Some(gist),
                steps,
                Some(card.card_type),
                None,
            )
        };

        let trigger_recipe_click =
            |vdom: &mut VirtualDom, dom: &mut TestDom, clicker: &RecipeClicker, idx: usize| {
                vdom.in_scope(dioxus::dioxus_core::ScopeId::ROOT, || {
                    if let Some(cb) = clicker.borrow_mut().as_mut() {
                        cb(idx);
                    }
                });
                vdom.render_immediate(dom);
            };

        let assert_no_hover_listeners = |dom: &TestDom, rows: &[usize], label: &str| {
            for &row_id in rows {
                let listeners = dom.listeners(row_id);
                assert!(
                    listeners.contains(&"click"),
                    "{label}: .dossier-recipe-row must register click listener (got {listeners:?})"
                );
                for forbidden in ["mouseenter", "mouseover", "pointerenter", "mouseleave"] {
                    assert!(
                        !listeners.contains(&forbidden),
                        "{label}: .dossier-recipe-row must NOT register hover listener '{forbidden}' (got {listeners:?})"
                    );
                }
            }
        };

        // Scenario 1: Multi-effect card with passive protection + active effects (Red-Eyes Dark Dragoon)
        let dragoon = sample_card(
            37818794,
            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK. You can use this effect a number of times per turn up to the number of Normal Monsters used as Fusion Material for this card. Once per turn, when a card or effect is activated (Quick Effect): You can discard 1 card; negate the activation, and if you do, destroy that card, and if you do, this card gains 1000 ATK.",
            PsctCohort::ModernPsct,
        );
        let doc = Rc::new(ygo_psct_core::compile_card_text(
            &dragoon.desc,
            Some(dragoon.card_type),
            None,
        ));
        let steps_vec: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
        let gist = Rc::new(extract_card_gist(&dragoon, &doc, &steps_vec));
        let steps: Rc<[VisualStep]> = Rc::from(steps_vec);
        let meta = build_meta(&dragoon, &doc, &gist, &steps);
        let mini_index = Rc::new(CardIndex::from_cards_and_archetypes(
            vec![dragoon.clone()],
            Vec::new(),
        ));
        let snap = Rc::new(RefCell::new(ClickStateSnapshot::default()));
        let clicker: RecipeClicker = Rc::new(RefCell::new(None));
        let mut vdom = VirtualDom::new_with_props(
            DossierHarness,
            DossierHarnessProps {
                card: dragoon.clone(),
                gist: Rc::clone(&gist),
                visual_steps: Rc::clone(&steps),
                document: Rc::clone(&doc),
                board_meta: Rc::clone(&meta),
                card_index: mini_index,
                initial_passive_bullet: None,
                snapshot: Rc::clone(&snap),
                clicker: Rc::clone(&clicker),
            },
        );
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);

        let recipes_id = *dom
            .find_by_attr(0, "id", Some("dossier-effect-recipes"))
            .first()
            .expect("#dossier-effect-recipes must always render in CardDossierView");
        let rows = dom.find_by_class(recipes_id, "dossier-recipe-row");
        assert_eq!(
            rows.len(),
            gist.recipes.len(),
            "Every EffectRecipe must render as a .dossier-recipe-row button"
        );
        assert_no_hover_listeners(&dom, &rows, "Red-Eyes Dark Dragoon");

        // Click active effect -> passive effect -> second active effect and verify full state sync + DOM active class
        let passive_idx = gist
            .recipes
            .iter()
            .position(|r| r.step_count == 0)
            .expect("Dragoon must have a passive protection recipe");
        let active_indices: Vec<usize> = gist
            .recipes
            .iter()
            .enumerate()
            .filter_map(|(i, r)| (r.step_count > 0).then_some(i))
            .collect();
        assert!(
            active_indices.len() >= 2,
            "Dragoon must have at least 2 active recipes"
        );

        let first_active = active_indices[0];
        let second_active = active_indices[1];
        trigger_recipe_click(&mut vdom, &mut dom, &clicker, first_active);
        {
            let st = snap.borrow();
            assert!(
                st.is_playing,
                "Clicking a recipe row while playing must keep autoplay running (only Play/Pause toggles)"
            );
            assert!(
                st.selection_version >= 1,
                "Clicking a recipe row must bump selection_version so playback re-resolves stops"
            );
            assert_eq!(
                st.active_effect_span,
                Some(gist.recipes[first_active].block_span)
            );
            assert_eq!(
                st.active_step_idx,
                Some(gist.recipes[first_active].step_start)
            );
            assert!(
                st.branch_step_filter.is_some(),
                "Multi-effect card must scope branch_step_filter to clicked active effect"
            );
            let updated_rows = dom.find_by_class(recipes_id, "dossier-recipe-row");
            assert!(
                dom.attr(updated_rows[first_active], "class")
                    .unwrap_or("")
                    .split_whitespace()
                    .any(|c| c == "active"),
                "Clicked active recipe row must gain .active class"
            );
        }

        // Transition Active -> Passive
        trigger_recipe_click(&mut vdom, &mut dom, &clicker, passive_idx);
        {
            let st = snap.borrow();
            assert_eq!(
                st.active_effect_span,
                Some(gist.recipes[passive_idx].block_span)
            );
            assert_eq!(st.active_step_idx, None);
            assert_eq!(st.active_step_range, (0, 0));
            assert_eq!(st.branch_step_filter, None);
            let updated_rows = dom.find_by_class(recipes_id, "dossier-recipe-row");
            assert!(
                dom.attr(updated_rows[passive_idx], "class")
                    .unwrap_or("")
                    .split_whitespace()
                    .any(|c| c == "active"),
                "Clicked passive recipe row must gain .active class"
            );
        }

        // Transition Passive -> Second Active
        trigger_recipe_click(&mut vdom, &mut dom, &clicker, second_active);
        {
            let st = snap.borrow();
            assert_eq!(
                st.active_effect_span,
                Some(gist.recipes[second_active].block_span)
            );
            assert_eq!(
                st.active_step_idx,
                Some(gist.recipes[second_active].step_start)
            );
            let expected_indices: Vec<usize> = (gist.recipes[second_active].step_start
                ..gist.recipes[second_active].step_start + gist.recipes[second_active].step_count)
                .collect();
            assert_eq!(st.branch_step_filter, Some(expected_indices));
        }

        // Verify recipe entry frames stay 100% synchronized with DuelBoardView effect tabs
        let modals = extract_modal_branch_groups(Some(&doc), &steps);
        let tabs = derive_actionable_effect_tabs_with_auras(
            Some(&doc),
            Some(&gist),
            &steps,
            Some(dragoon.card_type),
            None,
            &modals,
        );
        for tab in &tabs {
            let recipe = &gist.recipes[tab.recipe_index];
            let recipe_sel = resolve_effect_entry_selection(
                &steps,
                &modals,
                Some(recipe.block_span),
                recipe.step_start,
                recipe.step_count,
            );
            let tab_sel = resolve_effect_entry_selection(
                &steps,
                &modals,
                Some(tab.block_span),
                tab.step_start,
                tab.step_count,
            );
            assert_eq!(
                recipe_sel, tab_sel,
                "Effect Recipe row and Board Playthrough tab must resolve identical entry stop & indices"
            );
        }

        // Scenario 2: Clicking a modal effect row must scope to the ENTIRE effect range (never
        // hiding sibling branches) and clear any previously clicked 0-step passive bullet selection.
        let modal_card = sample_card(
            99000111,
            CardType::MONSTER | CardType::EFFECT,
            "During your Main Phase: You can activate 1 of these effects.\n● Destroy 1 monster your opponent controls.\n● This card cannot be destroyed by battle this turn.\nIf this card is sent to the GY: You can draw 1 card.",
            PsctCohort::ModernPsct,
        );
        let modal_doc = Rc::new(ygo_psct_core::compile_card_text(
            &modal_card.desc,
            Some(modal_card.card_type),
            None,
        ));
        let modal_steps_vec: Vec<VisualStep> =
            modal_doc.all_visual_steps().into_iter().cloned().collect();
        let modal_gist = Rc::new(extract_card_gist(&modal_card, &modal_doc, &modal_steps_vec));
        let modal_steps: Rc<[VisualStep]> = Rc::from(modal_steps_vec);
        let modal_meta = build_meta(&modal_card, &modal_doc, &modal_gist, &modal_steps);
        let modal_group = modal_meta
            .modal_groups
            .first()
            .expect("modal_card must extract a ModalBranchGroup");
        let passive_bullet_idx = modal_group
            .branches
            .iter()
            .find_map(|b| {
                b.step_indices
                    .is_empty()
                    .then_some(b.bullet_index)
                    .flatten()
            })
            .expect("modal_card must have a 0-step passive branch");
        let modal_recipe_idx = modal_gist
            .recipes
            .iter()
            .position(|r| modal_group.intersects_range(r.step_start, r.step_count))
            .expect("modal_card must have a recipe intersecting the modal group");

        let modal_snap = Rc::new(RefCell::new(ClickStateSnapshot::default()));
        let modal_clicker: RecipeClicker = Rc::new(RefCell::new(None));
        let modal_idx = Rc::new(CardIndex::from_cards_and_archetypes(
            vec![modal_card.clone()],
            Vec::new(),
        ));
        let initial_passive = Some((
            modal_card.id,
            modal_gist.recipes[modal_recipe_idx].block_span,
            passive_bullet_idx,
        ));
        let mut modal_vdom = VirtualDom::new_with_props(
            DossierHarness,
            DossierHarnessProps {
                card: modal_card.clone(),
                gist: Rc::clone(&modal_gist),
                visual_steps: Rc::clone(&modal_steps),
                document: Rc::clone(&modal_doc),
                board_meta: Rc::clone(&modal_meta),
                card_index: modal_idx,
                initial_passive_bullet: initial_passive,
                snapshot: Rc::clone(&modal_snap),
                clicker: Rc::clone(&modal_clicker),
            },
        );
        let mut modal_dom = TestDom::new();
        modal_vdom.rebuild(&mut modal_dom);
        let modal_rows = modal_dom.find_by_class(0, "dossier-recipe-row");
        assert_no_hover_listeners(&modal_dom, &modal_rows, "Modal passive-branch card");
        trigger_recipe_click(
            &mut modal_vdom,
            &mut modal_dom,
            &modal_clicker,
            modal_recipe_idx,
        );
        {
            let st = modal_snap.borrow();
            let modal_recipe = &modal_gist.recipes[modal_recipe_idx];
            assert_eq!(st.active_effect_span, Some(modal_recipe.block_span));
            assert_eq!(
                st.active_step_idx,
                Some(modal_recipe.step_start),
                "Selecting the modal effect row must activate its full effect range entry step"
            );
            assert_eq!(
                st.branch_step_filter,
                Some((modal_recipe.step_start..modal_recipe.step_start + modal_recipe.step_count).collect()),
                "Multi-effect modal recipe must scope branch_step_filter to the full effect range without hiding sibling branches"
            );
            assert_eq!(
                st.active_passive_bullet, None,
                "Selecting the modal effect row clears isolated passive-bullet selection"
            );
        }

        // Scenario 3: Single actionable effect + non-aura passive recipe (True King of All Calamities:
        // gist.recipes.len() == 2, actionable_tabs.len() == 1) must write branch_step_filter = None
        let single_actionable_card = sample_card(
            88581108,
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            "2+ Level 9 monsters\nOnce per turn (Quick Effect): You can detach 1 material from this card and declare 1 Attribute; this turn, all face-up monsters on the field become that Attribute, also all monsters in your opponent's possession with that Attribute cannot activate their effects or attack. Monsters that \"True Draco\" and \"True King\" monsters in your hand would destroy with their effects can be chosen from your opponent's field.",
            PsctCohort::ModernPsct,
        );
        let single_doc = Rc::new(ygo_psct_core::compile_card_text(
            &single_actionable_card.desc,
            Some(single_actionable_card.card_type),
            None,
        ));
        let single_steps_vec: Vec<VisualStep> =
            single_doc.all_visual_steps().into_iter().cloned().collect();
        let single_gist = Rc::new(extract_card_gist(
            &single_actionable_card,
            &single_doc,
            &single_steps_vec,
        ));
        let single_steps: Rc<[VisualStep]> = Rc::from(single_steps_vec);
        let single_meta = build_meta(
            &single_actionable_card,
            &single_doc,
            &single_gist,
            &single_steps,
        );
        assert!(
            single_gist.recipes.len() >= 2,
            "Scenario 3 card must emit >= 2 recipes (got {})",
            single_gist.recipes.len()
        );
        assert_eq!(
            single_meta.actionable_tabs.len(),
            1,
            "Single-actionable-effect test card must resolve to 1 actionable tab"
        );
        let active_recipe_idx = single_meta.actionable_tabs[0].recipe_index;
        let single_snap = Rc::new(RefCell::new(ClickStateSnapshot::default()));
        let single_clicker: RecipeClicker = Rc::new(RefCell::new(None));
        let single_idx = Rc::new(CardIndex::from_cards_and_archetypes(
            vec![single_actionable_card.clone()],
            Vec::new(),
        ));
        let mut single_vdom = VirtualDom::new_with_props(
            DossierHarness,
            DossierHarnessProps {
                card: single_actionable_card.clone(),
                gist: Rc::clone(&single_gist),
                visual_steps: Rc::clone(&single_steps),
                document: Rc::clone(&single_doc),
                board_meta: Rc::clone(&single_meta),
                card_index: single_idx,
                initial_passive_bullet: None,
                snapshot: Rc::clone(&single_snap),
                clicker: Rc::clone(&single_clicker),
            },
        );
        let mut single_dom = TestDom::new();
        single_vdom.rebuild(&mut single_dom);
        let single_rows = single_dom.find_by_class(0, "dossier-recipe-row");
        assert_no_hover_listeners(&single_dom, &single_rows, "Single actionable effect card");
        trigger_recipe_click(
            &mut single_vdom,
            &mut single_dom,
            &single_clicker,
            active_recipe_idx,
        );
        let st = single_snap.borrow();
        assert_eq!(
            st.branch_step_filter, None,
            "Card with only 1 actionable tab must NOT write redundant Some(indices) to branch_step_filter"
        );

        // Scenario 4: Temp-banish cards (S:P Little Knight #29301450 & A Bao A Qu #4731783) must
        // derive .recipe-step-pill from visible (non-hidden) step counts, excluding paired
        // TemporaryBanishReturn steps so dossier pills stay 1:1 with the board step list.
        let render_recipe_pills = |card: CardData| -> Vec<String> {
            let doc = Rc::new(ygo_psct_core::compile_card_text(
                &card.desc,
                Some(card.card_type),
                None,
            ));
            let steps_vec: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let gist = Rc::new(extract_card_gist(&card, &doc, &steps_vec));
            let steps: Rc<[VisualStep]> = Rc::from(steps_vec);
            let meta = build_meta(&card, &doc, &gist, &steps);
            let idx = Rc::new(CardIndex::from_cards_and_archetypes(
                vec![card.clone()],
                Vec::new(),
            ));
            let snap = Rc::new(RefCell::new(ClickStateSnapshot::default()));
            let clicker: RecipeClicker = Rc::new(RefCell::new(None));
            let mut vdom = VirtualDom::new_with_props(
                DossierHarness,
                DossierHarnessProps {
                    card,
                    gist,
                    visual_steps: steps,
                    document: doc,
                    board_meta: meta,
                    card_index: idx,
                    initial_passive_bullet: None,
                    snapshot: snap,
                    clicker,
                },
            );
            let mut dom = TestDom::new();
            vdom.rebuild(&mut dom);
            let recipes_id = dom.find_by_attr(0, "id", Some("dossier-effect-recipes"))[0];
            dom.find_by_class(recipes_id, "recipe-step-pill")
                .into_iter()
                .map(|nid| dom.node_text(nid).trim().to_string())
                .collect()
        };

        let sp_pills = render_recipe_pills(sample_card(
            29301450,
            CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            "2 Effect Monsters\nIf this card is Link Summoned using a Fusion, Synchro, Xyz, or Link Monster as material: You can target 1 card on the field or in either GY; banish it, also your monsters cannot attack directly for the rest of this turn. When your opponent activates a card or effect (Quick Effect): You can target 2 face-up monsters on the field, including a monster you control; banish both until the End Phase. You can only use each effect of \"S:P Little Knight\" once per turn.",
            PsctCohort::ModernPsct,
        ));
        assert_eq!(
            sp_pills.get(1).map(String::as_str),
            Some("3 steps"),
            "S:P Little Knight Effect ② .recipe-step-pill must report 3 visible steps (not 4), got: {sp_pills:?}"
        );

        let abao_pills = render_recipe_pills(sample_card(
            4731783,
            CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            "2+ monsters, including a Fiend monster\nDuring the Main Phase (Quick Effect): You can discard 1 card, then activate 1 of these effects;\n● Destroy 1 card on the field.\n● Banish this card (until the End Phase), and if you do, Special Summon 1 LIGHT or DARK monster from your GY.\nDuring your Standby Phase: You can draw cards equal to the number of different Monster Types in your GY, then place cards from your hand on the bottom of the Deck in any order equal to the number of cards you drew. You can only use each effect of \"A Bao A Qu, the Lightless Shadow\" once per turn.",
            PsctCohort::ModernPsct,
        ));
        assert_eq!(
            abao_pills.first().map(String::as_str),
            Some("4 steps"),
            "A Bao A Qu Effect ① .recipe-step-pill must report 4 visible steps (not 5), got: {abao_pills:?}"
        );
    }
}
