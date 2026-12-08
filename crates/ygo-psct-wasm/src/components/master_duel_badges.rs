use dioxus::prelude::*;
use ygo_psct_core::db::{BanlistStatus, CardMetaFlags, MasterDuelRarity};

/// Custom Studio sandbox card passcode where live Master Duel format/rarity badges are omitted.
pub const CUSTOM_SANDBOX_CARD_ID: u32 = 99999999;

/// Accessible tooltip copy for cards not currently available in Yu-Gi-Oh! Master Duel.
pub const MD_UNAVAILABLE_TOOLTIP: &str = "Not currently available in Yu-Gi-Oh! Master Duel";

/// Target `.hero-overview-badges` UI surface for sizing the Master Duel rarity emblem
/// without heap allocations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MdRaritySurface {
    Hero,
    Hover,
}

#[derive(Debug, Clone, Copy)]
struct RarityGlyphSpec {
    glyph_path: &'static str,
    fill: &'static str,
    stroke: &'static str,
    shadow: &'static str,
}

/// Hand-crafted geometric squared vector letterforms faithfully matching Yu-Gi-Oh! Master Duel's
/// iconic upright Eurostile/sci-fi `UR`, `SR`, `R`, and `N` typography inside `viewBox="0 0 56 24"`.
#[inline]
const fn rarity_glyph_spec(rarity: MasterDuelRarity) -> RarityGlyphSpec {
    match rarity {
        // U (15.8..29.6) + R (33.0..47.4) with crisp chamfered corners and open counters
        MasterDuelRarity::UltraRare => RarityGlyphSpec {
            glyph_path: "M 15.8 4.4 H 19.1 V 16.0 L 19.9 16.7 H 25.5 L 26.3 16.0 V 4.4 H 29.6 V 17.1 L 27.2 19.6 H 18.2 L 15.8 17.1 Z \
                         M 33.0 4.4 H 44.8 L 47.1 6.7 V 11.1 L 45.0 13.2 H 42.2 L 47.6 19.6 H 43.5 L 38.5 13.3 H 36.3 V 19.6 H 33.0 Z \
                         M 36.3 7.1 V 10.6 H 42.9 L 43.8 9.7 V 8.0 L 42.9 7.1 Z",
            fill: "#ffffff",
            stroke: "#090f24",
            shadow: "rgba(5, 8, 22, 0.72)",
        },
        // S (15.8..29.6) + R (33.0..47.4)
        MasterDuelRarity::SuperRare => RarityGlyphSpec {
            glyph_path: "M 18.1 4.4 H 27.4 L 29.6 6.6 V 8.7 H 26.3 V 7.5 L 25.7 7.0 H 19.7 L 19.1 7.6 V 10.1 L 19.7 10.6 H 27.4 L 29.6 12.8 V 17.4 L 27.4 19.6 H 18.1 L 15.8 17.4 V 15.3 H 19.1 V 16.5 L 19.7 17.0 H 25.7 L 26.3 16.4 V 13.8 L 25.7 13.3 H 18.1 L 15.8 11.1 V 6.6 Z \
                         M 33.0 4.4 H 44.8 L 47.1 6.7 V 11.1 L 45.0 13.2 H 42.2 L 47.6 19.6 H 43.5 L 38.5 13.3 H 36.3 V 19.6 H 33.0 Z \
                         M 36.3 7.1 V 10.6 H 42.9 L 43.8 9.7 V 8.0 L 42.9 7.1 Z",
            fill: "#ffffff",
            stroke: "#260f00",
            shadow: "rgba(28, 10, 0, 0.72)",
        },
        // Standalone bold R centered in usable trapezoid space (25.6..41.2)
        MasterDuelRarity::Rare => RarityGlyphSpec {
            glyph_path: "M 25.6 4.4 H 38.2 L 40.7 6.9 V 11.1 L 38.5 13.2 H 35.6 L 41.2 19.6 H 36.9 L 31.7 13.3 H 29.1 V 19.6 H 25.6 Z \
                         M 29.1 7.1 V 10.6 H 36.2 L 37.2 9.6 V 8.1 L 36.2 7.1 Z",
            fill: "#ffffff",
            stroke: "#061538",
            shadow: "rgba(4, 14, 42, 0.72)",
        },
        // Standalone bold N centered in usable trapezoid space (25.8..41.0)
        MasterDuelRarity::Normal | MasterDuelRarity::None => RarityGlyphSpec {
            glyph_path: "M 25.8 4.4 H 30.1 L 37.6 14.2 V 4.4 H 41.0 V 19.6 H 36.7 L 29.2 9.8 V 19.6 H 25.8 Z",
            fill: "#f8fafc",
            stroke: "#111622",
            shadow: "rgba(9, 13, 22, 0.72)",
        },
    }
}

#[inline]
const fn rarity_badge_class(surface: MdRaritySurface, rarity: MasterDuelRarity) -> &'static str {
    match (surface, rarity) {
        (MdRaritySurface::Hero, MasterDuelRarity::UltraRare) => {
            "md-rarity-badge hero-md-rarity md-rarity-ur"
        }
        (MdRaritySurface::Hero, MasterDuelRarity::SuperRare) => {
            "md-rarity-badge hero-md-rarity md-rarity-sr"
        }
        (MdRaritySurface::Hero, MasterDuelRarity::Rare) => {
            "md-rarity-badge hero-md-rarity md-rarity-r"
        }
        (MdRaritySurface::Hero, MasterDuelRarity::Normal) => {
            "md-rarity-badge hero-md-rarity md-rarity-n"
        }
        (MdRaritySurface::Hover, MasterDuelRarity::UltraRare) => {
            "md-rarity-badge hover-md-rarity md-rarity-ur"
        }
        (MdRaritySurface::Hover, MasterDuelRarity::SuperRare) => {
            "md-rarity-badge hover-md-rarity md-rarity-sr"
        }
        (MdRaritySurface::Hover, MasterDuelRarity::Rare) => {
            "md-rarity-badge hover-md-rarity md-rarity-r"
        }
        (MdRaritySurface::Hover, MasterDuelRarity::Normal) => {
            "md-rarity-badge hover-md-rarity md-rarity-n"
        }
        (_, MasterDuelRarity::None) => "",
    }
}

#[inline]
const fn md_ban_badge_class(ban: BanlistStatus, is_hover: bool) -> &'static str {
    match (is_hover, ban) {
        (false, BanlistStatus::Unlimited) => "dossier-ban-badge ban-unlimited",
        (false, BanlistStatus::Forbidden) => "dossier-ban-badge ban-forbidden",
        (false, BanlistStatus::Limited) => "dossier-ban-badge ban-limited",
        (false, BanlistStatus::SemiLimited) => "dossier-ban-badge ban-semi-limited",
        (true, BanlistStatus::Unlimited) => "hover-ban-badge dossier-ban-badge ban-unlimited",
        (true, BanlistStatus::Forbidden) => "hover-ban-badge dossier-ban-badge ban-forbidden",
        (true, BanlistStatus::Limited) => "hover-ban-badge dossier-ban-badge ban-limited",
        (true, BanlistStatus::SemiLimited) => "hover-ban-badge dossier-ban-badge ban-semi-limited",
    }
}

/// Renders an authentic Yu-Gi-Oh! Master Duel slanted metallic foil `UR` / `SR` / `R` / `N`
/// rarity emblem using silky multi-stop CSS foil layers + crisp geometric SVG `<path>`
/// letterforms (zero SVG `<defs>` or `id` attributes so repeated mounts never collide).
pub fn render_md_rarity_emblem(rarity: MasterDuelRarity, surface: MdRaritySurface) -> Element {
    let (Some(short), Some(slug), Some(tooltip)) = (
        rarity.short_label(),
        rarity.css_slug(),
        rarity.tooltip_label(),
    ) else {
        return rsx! {};
    };
    let cls = rarity_badge_class(surface, rarity);
    let spec = rarity_glyph_spec(rarity);
    rsx! {
        span {
            class: "{cls}",
            "data-md-rarity": "{slug}",
            title: "{tooltip}",
            "aria-label": "{tooltip}",
            span { class: "md-rarity-sr-text", "{short}" }
            span {
                class: "md-rarity-plate",
                "aria-hidden": "true",
                span { class: "md-rarity-foil" }
                svg {
                    class: "md-rarity-glyphs",
                    view_box: "0 0 56 24",
                    width: "56",
                    height: "24",
                    role: "img",
                    "aria-hidden": "true",
                    path {
                        d: "{spec.glyph_path}",
                        fill_rule: "evenodd",
                        transform: "translate(0.7, 0.9)",
                        fill: "{spec.shadow}",
                        stroke: "{spec.shadow}",
                        stroke_width: "2.4",
                        stroke_linejoin: "round",
                        paint_order: "stroke fill",
                    }
                    path {
                        d: "{spec.glyph_path}",
                        fill_rule: "evenodd",
                        fill: "{spec.fill}",
                        stroke: "{spec.stroke}",
                        stroke_width: "2.5",
                        stroke_linejoin: "round",
                        paint_order: "stroke fill",
                    }
                }
            }
        }
    }
}

/// Renders the Master Duel overview badge inside `.hero-overview-badges` on BOTH the Card Page
/// and the Card Hover Preview:
/// - When `md_available` is `true`, renders the authentic `UR` / `SR` / `R` / `N` rarity emblem.
/// - When `md_available` is `false`, renders the compact `Not in MD` availability pill.
/// - Omitted cleanly for the Custom Studio sandbox card (`99999999`).
pub fn render_master_duel_overview_badge(
    card_id: u32,
    meta_flags: CardMetaFlags,
    surface: MdRaritySurface,
) -> Element {
    if card_id == CUSTOM_SANDBOX_CARD_ID {
        return rsx! {};
    }
    if meta_flags.is_md_available() {
        return render_md_rarity_emblem(meta_flags.md_rarity(), surface);
    }
    let unavail_cls = match surface {
        MdRaritySurface::Hero => "dossier-md-unavailable-badge hero-md-unavailable-badge",
        MdRaritySurface::Hover => "hover-md-unavailable-badge dossier-md-unavailable-badge",
    };
    rsx! {
        span {
            class: "{unavail_cls}",
            "data-md-available": "false",
            title: "{MD_UNAVAILABLE_TOOLTIP}",
            "aria-label": "{MD_UNAVAILABLE_TOOLTIP}",
            "Not in MD"
        }
    }
}

/// Renders Master Duel format status badges ONLY (MD banlist pill and/or muted `Not in MD`
/// badge) inside the Dossier `FORMAT STATUS` cell or Hover Preview `FORMAT` cell.
/// Intentionally omits the card rarity emblem (which lives inside `.hero-overview-badges`) and
/// omits all live Master Duel badges for the Custom Studio sandbox card (`99999999`).
pub fn render_master_duel_format_badges(
    card_id: u32,
    meta_flags: CardMetaFlags,
    is_hover: bool,
) -> Element {
    if card_id == CUSTOM_SANDBOX_CARD_ID {
        return rsx! {};
    }
    let md_available = meta_flags.is_md_available();
    let md_ban = meta_flags.md_ban();
    let unavail_cls = if is_hover {
        "hover-md-unavailable-badge dossier-md-unavailable-badge"
    } else {
        "dossier-md-unavailable-badge"
    };

    if md_available {
        let ban_cls = md_ban_badge_class(md_ban, is_hover);
        let ban_slug = md_ban.css_slug();
        let ban_label = md_ban.md_badge_label();
        rsx! {
            span {
                class: "{ban_cls}",
                "data-banlist-md": "{ban_slug}",
                span { class: "ban-status-dot" }
                "{ban_label}"
            }
        }
    } else if md_ban != BanlistStatus::Unlimited {
        let ban_cls = md_ban_badge_class(md_ban, is_hover);
        let ban_slug = md_ban.css_slug();
        let ban_label = md_ban.md_badge_label();
        rsx! {
            span {
                class: "dossier-md-group",
                span {
                    class: "{ban_cls}",
                    "data-banlist-md": "{ban_slug}",
                    span { class: "ban-status-dot" }
                    "{ban_label}"
                }
                span {
                    class: "{unavail_cls}",
                    "data-md-available": "false",
                    title: "{MD_UNAVAILABLE_TOOLTIP}",
                    "aria-label": "{MD_UNAVAILABLE_TOOLTIP}",
                    "Not in MD"
                }
            }
        }
    } else {
        rsx! {
            span {
                class: "{unavail_cls}",
                "data-md-available": "false",
                title: "{MD_UNAVAILABLE_TOOLTIP}",
                "aria-label": "{MD_UNAVAILABLE_TOOLTIP}",
                "Not in MD"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::card_dossier::CardDossierView;
    use crate::components::card_hover_preview::tests::{render_hover_dom, TestDom};
    use crate::components::card_tile::{CardTileVariant, CardTileView};
    use crate::components::requirement_drawer::ResolvedArchetypeSection;
    use crate::components::ActiveRequirementQuery;
    use crate::CardSummary;
    use dioxus::dioxus_core::VirtualDom;
    use std::rc::Rc;
    use ygo_psct_core::compile_card;
    use ygo_psct_core::db::CardIndex;
    use ygo_psct_core::gist::extract_card_gist;
    use ygo_psct_core::types::{Attribute, CardData, CardType, Race, Span};
    use ygo_psct_core::visualizer::VisualStep;

    fn make_test_card(id: u32, name: &str) -> CardData {
        CardData {
            id,
            alias: 0,
            conditional_alias: None,
            name: name.to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT,
            atk: 1500,
            def: 1500,
            level: 4,
            race: Race::WARRIOR,
            attribute: Attribute::LIGHT,
            setcode: 0,
            desc: "If this card is Normal Summoned: You can draw 1 card.".to_string(),
            art: None,
            release_date: 8500,
        }
    }

    #[derive(Props, Clone)]
    struct DossierHarnessProps {
        index: Rc<CardIndex>,
        card: CardData,
    }

    impl PartialEq for DossierHarnessProps {
        fn eq(&self, other: &Self) -> bool {
            Rc::ptr_eq(&self.index, &other.index) && self.card.id == other.card.id
        }
    }

    #[component]
    fn DossierHarness(props: DossierHarnessProps) -> Element {
        let idx_sig = use_signal(|| Rc::clone(&props.index));
        let active_step_idx = use_signal(|| None::<usize>);
        let active_step_range = use_signal(|| (0usize, 0usize));
        let active_effect_span = use_signal(|| None::<Span>);
        let active_query = use_signal(|| None::<ActiveRequirementQuery>);
        let is_playing = use_signal(|| false);
        let doc = compile_card(&props.card, Some(&props.index));
        let gist = Rc::new(extract_card_gist(&props.card, &doc, &[]));
        let steps: Rc<[VisualStep]> = Rc::from(&[][..]);
        let archs: Rc<[ResolvedArchetypeSection]> = Rc::from(&[][..]);
        rsx! {
            CardDossierView {
                card: props.card.clone(),
                gist,
                visual_steps: steps,
                card_index: idx_sig,
                archetype_sections: archs,
                active_step_idx,
                active_step_range,
                active_effect_span,
                active_query,
                is_playing,
                search_query: String::new(),
            }
        }
    }

    #[derive(Props, Clone)]
    struct HeroAndTilesHarnessProps {
        index: Rc<CardIndex>,
        card_ids: Vec<u32>,
    }

    impl PartialEq for HeroAndTilesHarnessProps {
        fn eq(&self, other: &Self) -> bool {
            Rc::ptr_eq(&self.index, &other.index) && self.card_ids == other.card_ids
        }
    }

    #[derive(Routable, Clone, PartialEq, Debug)]
    enum TestTileRoute {
        #[route("/")]
        TestTilesPage {},
    }

    #[component]
    fn TestTilesPage() -> Element {
        let props = use_context::<HeroAndTilesHarnessProps>();
        let primary_id = props.card_ids[0];
        let primary_flags = props.index.card_meta_flags(primary_id);
        let summaries: Vec<CardSummary> = props
            .card_ids
            .iter()
            .filter_map(|&cid| props.index.get_card(cid).map(CardSummary::from))
            .collect();

        rsx! {
            div { class: "svg-card-stage",
                div { class: "svg-card-container" }
            }
            div { class: "hero-overview-badges",
                {render_master_duel_overview_badge(primary_id, primary_flags, MdRaritySurface::Hero)}
            }
            div { class: "test-tile-grid",
                for summary in summaries {
                    CardTileView {
                        key: "tile-{summary.id}",
                        card: summary,
                        variant: CardTileVariant::CorpusList { is_selected: false },
                        load_artwork: false,
                        to: TestTileRoute::TestTilesPage {},
                    }
                }
            }
        }
    }

    #[component]
    fn HeroAndTilesHarness(props: HeroAndTilesHarnessProps) -> Element {
        let idx_sig = use_signal(|| Rc::clone(&props.index));
        use_context_provider(|| idx_sig);
        use_context_provider(|| props.clone());

        rsx! {
            Router::<TestTileRoute> {}
        }
    }

    fn render_dossier_dom(index: Rc<CardIndex>, card: CardData) -> TestDom {
        let mut vdom =
            VirtualDom::new_with_props(DossierHarness, DossierHarnessProps { index, card });
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);
        dom
    }

    fn render_hero_and_tiles_dom(index: Rc<CardIndex>, card_ids: Vec<u32>) -> TestDom {
        let mut vdom = VirtualDom::new_with_props(
            HeroAndTilesHarness,
            HeroAndTilesHarnessProps { index, card_ids },
        );
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);
        dom
    }

    fn assert_authentic_master_duel_emblem(dom: &TestDom, badge_id: usize, expected_short: &str) {
        assert_eq!(dom.node_text(badge_id), expected_short);
        assert_eq!(
            dom.find_by_class(badge_id, "md-rarity-plate").len(),
            1,
            "rarity emblem must render .md-rarity-plate outer bevel shell"
        );
        assert_eq!(
            dom.find_by_class(badge_id, "md-rarity-foil").len(),
            1,
            "rarity emblem must render .md-rarity-foil smooth gradient face"
        );
        let svgs = dom.find_by_tag(badge_id, "svg");
        assert_eq!(
            svgs.len(),
            1,
            "rarity badge must render a single crisp inline vector glyph SVG"
        );
        let svg_id = svgs[0];
        assert_eq!(
            dom.attr(svg_id, "width"),
            Some("56"),
            "rarity glyph SVG must declare explicit intrinsic width matching viewBox"
        );
        assert_eq!(
            dom.attr(svg_id, "height"),
            Some("24"),
            "rarity glyph SVG must declare explicit intrinsic height matching viewBox"
        );
        let paths = dom.find_by_tag(svg_id, "path");
        assert_eq!(
            paths.len(),
            2,
            "rarity glyph SVG must render shadow + outlined geometric letter path"
        );
        assert!(
            dom.find_by_tag(svg_id, "polygon").is_empty(),
            "rarity emblem must not use crude low-poly mosaic <polygon> shards"
        );
        assert!(
            dom.find_by_tag(svg_id, "defs").is_empty(),
            "rarity SVG must not emit <defs> (prevents duplicate-ID collisions)"
        );
        assert!(
            dom.find_by_attr(svg_id, "id", None).is_empty(),
            "rarity SVG must not emit id attributes"
        );
    }

    #[test]
    fn master_duel_badges_live_in_hero_overview_badges_never_above_card_on_tiles_or_in_format() {
        let cards = vec![
            make_test_card(1001, "UR Limited Staple"),
            make_test_card(1002, "SR Semi-Limited Card"),
            make_test_card(1003, "R Unlimited Card"),
            make_test_card(1004, "N Forbidden Craftable Card"),
            make_test_card(1005, "Pre-Banned Unobtainable Card"),
            make_test_card(1006, "Unreleased OCG Only Card"),
            make_test_card(CUSTOM_SANDBOX_CARD_ID, "Custom Studio Card"),
        ];
        let mut raw_index = CardIndex::from_cards_and_archetypes(cards, Vec::new());
        let flag_entries = [
            (
                1001,
                1u16,
                CardMetaFlags::new(BanlistStatus::Forbidden, BanlistStatus::SemiLimited, true)
                    .with_master_duel(true, BanlistStatus::Limited, MasterDuelRarity::UltraRare)
                    .0,
            ),
            (
                1002,
                2u16,
                CardMetaFlags::new(BanlistStatus::Unlimited, BanlistStatus::Unlimited, false)
                    .with_master_duel(
                        true,
                        BanlistStatus::SemiLimited,
                        MasterDuelRarity::SuperRare,
                    )
                    .0,
            ),
            (
                1003,
                3u16,
                CardMetaFlags::new(BanlistStatus::Unlimited, BanlistStatus::Unlimited, false)
                    .with_master_duel(true, BanlistStatus::Unlimited, MasterDuelRarity::Rare)
                    .0,
            ),
            (
                1004,
                4u16,
                CardMetaFlags::new(BanlistStatus::Forbidden, BanlistStatus::Forbidden, false)
                    .with_master_duel(true, BanlistStatus::Forbidden, MasterDuelRarity::Normal)
                    .0,
            ),
            (
                1005,
                5u16,
                CardMetaFlags::new(BanlistStatus::Forbidden, BanlistStatus::Forbidden, false)
                    .with_master_duel(false, BanlistStatus::Forbidden, MasterDuelRarity::None)
                    .0,
            ),
            (
                1006,
                6u16,
                CardMetaFlags::new(BanlistStatus::Unlimited, BanlistStatus::Unlimited, false)
                    .with_master_duel(false, BanlistStatus::Unlimited, MasterDuelRarity::None)
                    .0,
            ),
            (
                CUSTOM_SANDBOX_CARD_ID,
                7u16,
                CardMetaFlags::new(BanlistStatus::Unlimited, BanlistStatus::Unlimited, false)
                    .with_master_duel(true, BanlistStatus::Limited, MasterDuelRarity::UltraRare)
                    .0,
            ),
        ];
        raw_index.set_popularity_ranks_with_flags(&flag_entries);
        let index = Rc::new(raw_index);

        // 1) Available cards across all 4 rarities (UR, SR, R, N) and all 4 ban statuses
        let available_cases: &[(u32, &str, &str, &str, &str, &str)] = &[
            (
                1001,
                "ur",
                "UR",
                "Master Duel Rarity: Ultra Rare (UR)",
                "limited",
                "MD Limited 1",
            ),
            (
                1002,
                "sr",
                "SR",
                "Master Duel Rarity: Super Rare (SR)",
                "semi-limited",
                "MD Semi-Limited 2",
            ),
            (
                1003,
                "r",
                "R",
                "Master Duel Rarity: Rare (R)",
                "unlimited",
                "MD Unlimited",
            ),
            (
                1004,
                "n",
                "N",
                "Master Duel Rarity: Normal (N)",
                "forbidden",
                "MD Forbidden",
            ),
        ];
        for &(cid, slug, short_lbl, tooltip, ban_slug, ban_lbl) in available_cases {
            let card = index.get_card(cid).expect("card exists").clone();

            // A) Card Dossier: FORMAT STATUS has MD banlist only, ZERO rarity emblems anywhere
            let dossier_dom = render_dossier_dom(Rc::clone(&index), card);
            assert!(
                dossier_dom.find_by_class(0, "md-rarity-badge").is_empty(),
                "CardDossier FORMAT STATUS must NOT render .md-rarity-badge for card {cid}"
            );
            let md_ban_nodes = dossier_dom.find_by_attr(0, "data-banlist-md", Some(ban_slug));
            assert_eq!(md_ban_nodes.len(), 1);
            assert_eq!(dossier_dom.node_text(md_ban_nodes[0]), ban_lbl);
            assert!(dossier_dom
                .find_by_attr(0, "data-md-available", Some("false"))
                .is_empty());

            // B) Card Hover Preview: rarity emblem sits in .hero-overview-badges inside
            //    .hover-card-header (NOT in .hover-card-title-row, NOT in FORMAT cell,
            //    NOT covering .card-hover-svg-container artwork)
            let hover_dom = render_hover_dom(Rc::clone(&index), Some(cid));
            let hover_overview = hover_dom.find_by_class(0, "hero-overview-badges")[0];
            let hover_telemetry = hover_dom.find_by_class(0, "hover-telemetry-section")[0];
            let hover_svg_wrap = hover_dom.find_by_class(0, "card-hover-svg-container")[0];

            assert!(
                hover_dom
                    .find_by_class(0, "hover-card-title-row")
                    .is_empty(),
                "Hover preview must not render legacy .hover-card-title-row wrapper"
            );
            let overview_rarities =
                hover_dom.find_by_attr(hover_overview, "data-md-rarity", Some(slug));
            assert_eq!(
                overview_rarities.len(),
                1,
                "Hover preview .hero-overview-badges must display rarity {slug} for card {cid}"
            );
            assert_eq!(hover_dom.attr(overview_rarities[0], "title"), Some(tooltip));
            assert_eq!(
                hover_dom.attr(overview_rarities[0], "aria-label"),
                Some(tooltip)
            );
            assert_authentic_master_duel_emblem(&hover_dom, overview_rarities[0], short_lbl);

            assert!(
                hover_dom
                    .find_by_class(hover_telemetry, "md-rarity-badge")
                    .is_empty(),
                "Hover preview FORMAT telemetry cell must NOT contain .md-rarity-badge for card {cid}"
            );
            assert!(
                hover_dom
                    .find_by_class(hover_svg_wrap, "md-rarity-badge")
                    .is_empty(),
                "Hover preview artwork SVG container must NOT have .md-rarity-badge covering it"
            );
            let hover_ban =
                hover_dom.find_by_attr(hover_telemetry, "data-banlist-md", Some(ban_slug));
            assert_eq!(hover_ban.len(), 1);
            assert_eq!(hover_dom.node_text(hover_ban[0]), ban_lbl);

            // C) Hero Card Page & Card Tile:
            //    - Rarity emblem lives in .hero-overview-badges
            //    - .hero-card-rarity-bar does NOT exist above .svg-card-container
            //    - CardTileView is restored to original layout (no .mdm-tile-header, no .md-rarity-badge)
            let ht = render_hero_and_tiles_dom(Rc::clone(&index), vec![cid]);
            assert!(
                ht.find_by_class(0, "hero-card-rarity-bar").is_empty(),
                ".hero-card-rarity-bar must be completely removed"
            );
            let hero_stage = ht.find_by_class(0, "svg-card-stage")[0];
            assert!(
                ht.find_by_class(hero_stage, "md-rarity-badge").is_empty(),
                ".svg-card-stage must NOT contain any rarity emblem above or on the card"
            );
            let hero_overview = ht.find_by_class(0, "hero-overview-badges")[0];
            let hero_rarities = ht.find_by_attr(hero_overview, "data-md-rarity", Some(slug));
            assert_eq!(
                hero_rarities.len(),
                1,
                "Hero .hero-overview-badges must display rarity {slug} for card {cid}"
            );
            assert_authentic_master_duel_emblem(&ht, hero_rarities[0], short_lbl);
            assert!(
                ht.find_by_class(hero_overview, "hero-md-unavailable-badge")
                    .is_empty(),
                "MD-available card {cid} must not render Not in MD in Hero overview badges"
            );

            let tile_grid = ht.find_by_class(0, "test-tile-grid")[0];
            assert!(
                ht.find_by_class(tile_grid, "mdm-tile-header").is_empty(),
                "CardTileView must NOT render .mdm-tile-header"
            );
            assert!(
                ht.find_by_class(tile_grid, "md-rarity-badge").is_empty(),
                "CardTileView must NOT render .md-rarity-badge"
            );
            let tile_art = ht.find_by_class(tile_grid, "mdm-tile-art-wrap")[0];
            assert_eq!(
                ht.find_by_class(tile_art, "mdm-tile-badge").len(),
                1,
                "CardTileView must restore original frame tag badge inside .mdm-tile-art-wrap"
            );
        }

        // 2) Pre-banned unobtainable card (Amazoness Archer pattern): MD Forbidden + Not in MD, no rarity emblem
        let archer = index.get_card(1005).unwrap().clone();
        let archer_dossier = render_dossier_dom(Rc::clone(&index), archer);
        assert!(archer_dossier
            .find_by_attr(0, "data-md-rarity", None)
            .is_empty());
        let ban_nodes = archer_dossier.find_by_attr(0, "data-banlist-md", Some("forbidden"));
        assert_eq!(ban_nodes.len(), 1);
        assert_eq!(archer_dossier.node_text(ban_nodes[0]), "MD Forbidden");
        let unavail_nodes = archer_dossier.find_by_attr(0, "data-md-available", Some("false"));
        assert_eq!(unavail_nodes.len(), 1);
        assert_eq!(archer_dossier.node_text(unavail_nodes[0]), "Not in MD");
        assert_eq!(
            archer_dossier.attr(unavail_nodes[0], "title"),
            Some(MD_UNAVAILABLE_TOOLTIP)
        );

        let archer_hover = render_hover_dom(Rc::clone(&index), Some(1005));
        assert!(archer_hover
            .find_by_attr(0, "data-md-rarity", None)
            .is_empty());
        let archer_hover_overview = archer_hover.find_by_class(0, "hero-overview-badges")[0];
        let archer_hover_telemetry = archer_hover.find_by_class(0, "hover-telemetry-section")[0];
        assert_eq!(
            archer_hover
                .find_by_attr(archer_hover_overview, "data-md-available", Some("false"))
                .len(),
            1
        );
        assert_eq!(
            archer_hover
                .find_by_attr(archer_hover_telemetry, "data-banlist-md", Some("forbidden"))
                .len(),
            1
        );
        assert_eq!(
            archer_hover
                .find_by_attr(archer_hover_telemetry, "data-md-available", Some("false"))
                .len(),
            1
        );

        let archer_ht = render_hero_and_tiles_dom(Rc::clone(&index), vec![1005]);
        assert!(archer_ht
            .find_by_class(0, "hero-card-rarity-bar")
            .is_empty());
        let archer_overview = archer_ht.find_by_class(0, "hero-overview-badges")[0];
        assert_eq!(
            archer_ht
                .find_by_class(archer_overview, "hero-md-unavailable-badge")
                .len(),
            1
        );

        // 3) Unreleased card (!md_available && md_ban == Unlimited): muted Not in MD only
        let unreleased = index.get_card(1006).unwrap().clone();
        let unreleased_dossier = render_dossier_dom(Rc::clone(&index), unreleased);
        assert!(unreleased_dossier
            .find_by_attr(0, "data-md-rarity", None)
            .is_empty());
        assert!(unreleased_dossier
            .find_by_attr(0, "data-banlist-md", None)
            .is_empty());
        assert_eq!(
            unreleased_dossier
                .find_by_attr(0, "data-md-available", Some("false"))
                .len(),
            1
        );

        let unreleased_hover = render_hover_dom(Rc::clone(&index), Some(1006));
        let unreleased_hover_overview =
            unreleased_hover.find_by_class(0, "hero-overview-badges")[0];
        let unreleased_hover_telemetry =
            unreleased_hover.find_by_class(0, "hover-telemetry-section")[0];
        assert!(unreleased_hover
            .find_by_attr(0, "data-md-rarity", None)
            .is_empty());
        assert!(unreleased_hover
            .find_by_attr(0, "data-banlist-md", None)
            .is_empty());
        assert_eq!(
            unreleased_hover
                .find_by_attr(
                    unreleased_hover_overview,
                    "data-md-available",
                    Some("false")
                )
                .len(),
            1
        );
        assert_eq!(
            unreleased_hover
                .find_by_attr(
                    unreleased_hover_telemetry,
                    "data-md-available",
                    Some("false")
                )
                .len(),
            1
        );

        let unreleased_ht = render_hero_and_tiles_dom(Rc::clone(&index), vec![1006]);
        let unreleased_overview = unreleased_ht.find_by_class(0, "hero-overview-badges")[0];
        assert_eq!(
            unreleased_ht
                .find_by_class(unreleased_overview, "hero-md-unavailable-badge")
                .len(),
            1
        );

        // 4) Custom Studio sandbox card (99999999): omits all Master Duel badges across all surfaces
        let custom = index.get_card(CUSTOM_SANDBOX_CARD_ID).unwrap().clone();
        for dom in [
            render_dossier_dom(Rc::clone(&index), custom),
            render_hover_dom(Rc::clone(&index), Some(CUSTOM_SANDBOX_CARD_ID)),
            render_hero_and_tiles_dom(Rc::clone(&index), vec![CUSTOM_SANDBOX_CARD_ID]),
        ] {
            assert!(
                dom.find_by_attr(0, "data-md-rarity", None).is_empty(),
                "Custom Studio card must omit Master Duel rarity badges"
            );
            assert!(
                dom.find_by_attr(0, "data-banlist-md", None).is_empty(),
                "Custom Studio card must omit Master Duel banlist badges"
            );
            assert!(
                dom.find_by_attr(0, "data-md-available", None).is_empty(),
                "Custom Studio card must omit Not in MD badges"
            );
        }
    }
}
