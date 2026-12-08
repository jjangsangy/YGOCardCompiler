use crate::bridge::resolve_cached_artwork_url;
use crate::components::card_hover_preview::{
    clear_hover_card_signal, show_hover_card_signal, HoveredCardState,
};
use crate::components::{
    describe_frame_tag_and_slug, format_card_subtitle, resolve_card_art_url_from_ptr,
    resolve_card_placeholder_url, resolve_ui_orb_asset_url, resolve_ui_property_badge,
};
use crate::CardSummary;
use dioxus::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardTileVariant {
    CorpusList { is_selected: bool },
    RequirementPill,
    Drawer,
}

/// Lightweight, layout-stable loading view rendered inside `#card-list` and `.requirement-pills`
/// while a text search debounce is pending (`draft_query != committed_query`), unmounting
/// `[data-artwork-url]` tiles so zero intermediate artwork fetches or DOM tile diffs run per keystroke.
#[component]
pub fn CardListLoadingView() -> Element {
    rsx! {
        div {
            class: "card-list-loading",
            role: "status",
            "aria-live": "polite",
            "aria-busy": "true",
            "data-search-loading": "true",
            span {
                class: "card-list-loading-spinner",
                "aria-hidden": "true",
            }
            span {
                class: "card-list-loading-label",
                "Searching cards..."
            }
        }
    }
}

#[component]
pub fn CardTileView(
    card: CardSummary,
    variant: CardTileVariant,
    load_artwork: bool,
    #[props(into)] to: NavigationTarget,
    #[props(default)] on_select: Option<EventHandler<u32>>,
) -> Element {
    let cid = card.id;
    let (frame_tag, frame_lower) = describe_frame_tag_and_slug(card.card_type_bits);
    let subtitle = format_card_subtitle(
        card.card_type_bits,
        card.attribute_bits,
        card.race_bits,
        card.level as u32,
        card.atk,
        card.def,
    );
    let thumb_url = if load_artwork {
        resolve_card_art_url_from_ptr(cid, card.art)
    } else {
        None
    };
    let data_art_url = thumb_url.as_deref().unwrap_or("");
    let placeholder_url = resolve_card_placeholder_url(cid, card.card_type_bits);
    let cached_art_url = if data_art_url.is_empty() {
        None
    } else {
        resolve_cached_artwork_url(data_art_url)
    };
    let initial_src: &str = cached_art_url.as_deref().unwrap_or(&placeholder_url);
    let (initial_art_state, loaded_art_url, loaded_card_id) = if cached_art_url.is_some() {
        ("loaded", data_art_url, format!("{cid}"))
    } else if data_art_url.is_empty() {
        ("placeholder", "", String::new())
    } else {
        ("loading", "", String::new())
    };

    let (
        btn_cls,
        art_wrap_cls,
        thumb_cls,
        thumb_size,
        tag_cls,
        meta_cls,
        name_cls,
        sub_cls,
        badge_size,
        tile_priority,
        thumb_fetch_priority,
    ) = match variant {
        CardTileVariant::CorpusList { is_selected } => (
            if is_selected {
                format!("card-list-item mdm-card-tile frame-border-{frame_lower} selected")
            } else {
                format!("card-list-item mdm-card-tile frame-border-{frame_lower}")
            },
            "card-list-left mdm-tile-art-wrap",
            "card-list-thumb",
            "144",
            format!("card-frame-tag mdm-tile-badge frame-tag-{frame_lower}"),
            "card-list-meta mdm-tile-meta",
            "card-list-name mdm-tile-name",
            "card-list-sub mdm-tile-sub",
            "16",
            "browse",
            "auto",
        ),
        CardTileVariant::RequirementPill | CardTileVariant::Drawer => (
            format!("req-card-pill mdm-card-tile frame-border-{frame_lower}"),
            "mdm-tile-art-wrap",
            "req-pill-thumb",
            "136",
            format!("req-pill-tag mdm-tile-badge frame-tag-{frame_lower}"),
            "req-pill-meta mdm-tile-meta",
            "req-pill-name mdm-tile-name",
            "req-pill-sub mdm-tile-sub",
            "15",
            "tile",
            "low",
        ),
    };

    let hovered_card = try_use_context::<Signal<Option<HoveredCardState>>>();

    rsx! {
        Link {
            to,
            class: "{btn_cls}",
            "data-card-id": "{cid}",
            onclick: move |_| {
                if let Some(sig) = hovered_card {
                    clear_hover_card_signal(sig);
                }
                if let Some(handler) = &on_select {
                    handler.call(cid);
                }
            },
            div {
                class: "{art_wrap_cls}",
                "data-card-id": "{cid}",
                "data-artwork-state": "{initial_art_state}",
                onmouseenter: move |evt| {
                    if !crate::bridge::is_coarse_touch_environment() {
                        if let Some(sig) = hovered_card {
                            let coords = evt.client_coordinates();
                            show_hover_card_signal(sig, cid, coords.x, coords.y);
                        }
                    }
                },
                img {
                    class: "{thumb_cls}",
                    src: "{initial_src}",
                    "data-artwork-url": "{data_art_url}",
                    "data-fallback-src": "{placeholder_url}",
                    "data-card-id": "{cid}",
                    "data-artwork-state": "{initial_art_state}",
                    "data-loaded-artwork-url": "{loaded_art_url}",
                    "data-loaded-card-id": "{loaded_card_id}",
                    "data-priority": "{tile_priority}",
                    "fetchpriority": "{thumb_fetch_priority}",
                    alt: "{card.name}",
                    decoding: "async",
                    width: "{thumb_size}",
                    height: "{thumb_size}",
                }
                span { class: "{tag_cls}", "{frame_tag}" }
            }
            div {
                class: "{meta_cls}",
                onmouseenter: move |evt| {
                    if !crate::bridge::is_coarse_touch_environment() {
                        if let Some(sig) = hovered_card {
                            let coords = evt.client_coordinates();
                            show_hover_card_signal(sig, cid, coords.x, coords.y);
                        }
                    }
                },
                span { class: "{name_cls}", "{card.name}" }
                span { class: "{sub_cls}",
                    img {
                        class: "ui-attribute-orb-badge mdm-tile-stat-icon",
                        src: "{resolve_ui_orb_asset_url(card.card_type_bits, card.attribute_bits)}",
                        alt: "",
                        loading: "lazy",
                        decoding: "async",
                        "fetchpriority": "low",
                        width: "{badge_size}",
                        height: "{badge_size}",
                    }
                    if let Some((p_name, _p_sym, p_icon)) = resolve_ui_property_badge(card.card_type_bits) {
                        img {
                            class: "ui-property-icon-badge mdm-tile-stat-icon",
                            "data-property-icon": "{p_name}",
                            src: "{p_icon}",
                            alt: "{p_name}",
                            loading: "lazy",
                            decoding: "async",
                            "fetchpriority": "low",
                            width: "{badge_size}",
                            height: "{badge_size}",
                        }
                    }
                    span { "{subtitle}" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::card_hover_preview::tests::TestDom;
    use dioxus::dioxus_core::VirtualDom;
    use ygo_psct_core::db::CardIndex;

    #[derive(Routable, Clone, PartialEq)]
    enum TestTileRoute {
        #[route("/")]
        Home {},
    }

    #[component]
    fn Home() -> Element {
        let index = CardIndex::cached_corpus_index();
        let card = CardSummary::from(index.get_card(89631139).expect("Blue-Eyes White Dragon"));
        rsx! {
            div { id: "browse-wrap",
                CardTileView {
                    card: card.clone(),
                    variant: CardTileVariant::CorpusList { is_selected: false },
                    load_artwork: true,
                    to: TestTileRoute::Home {},
                }
            }
            div { id: "req-wrap",
                CardTileView {
                    card: card.clone(),
                    variant: CardTileVariant::RequirementPill,
                    load_artwork: true,
                    to: TestTileRoute::Home {},
                }
            }
            div { id: "drawer-wrap",
                CardTileView {
                    card,
                    variant: CardTileVariant::Drawer,
                    load_artwork: true,
                    to: TestTileRoute::Home {},
                }
            }
        }
    }

    #[test]
    fn card_tile_emits_expected_priority_and_fetchpriority_by_variant() {
        #[component]
        fn Harness() -> Element {
            rsx! { Router::<TestTileRoute> {} }
        }

        let mut vdom = VirtualDom::new(Harness);
        let mut dom = TestDom::new();
        vdom.rebuild(&mut dom);

        let browse_root = dom.find_by_attr(0, "id", Some("browse-wrap"))[0];
        let browse_img = dom.find_by_class(browse_root, "card-list-thumb")[0];
        assert_eq!(dom.attr(browse_img, "data-priority"), Some("browse"));
        assert_eq!(dom.attr(browse_img, "fetchpriority"), Some("auto"));

        for (wrap_id, expected_priority) in [("req-wrap", "tile"), ("drawer-wrap", "tile")] {
            let root = dom.find_by_attr(0, "id", Some(wrap_id))[0];
            let thumb = dom.find_by_class(root, "req-pill-thumb")[0];
            assert_eq!(dom.attr(thumb, "data-priority"), Some(expected_priority));
            assert_eq!(dom.attr(thumb, "fetchpriority"), Some("low"));
            let orb = dom.find_by_class(root, "ui-attribute-orb-badge")[0];
            assert_eq!(dom.attr(orb, "fetchpriority"), Some("low"));
            assert_eq!(dom.attr(orb, "loading"), Some("lazy"));
        }
    }
}
