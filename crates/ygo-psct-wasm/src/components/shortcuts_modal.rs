use crate::shortcuts::{shortcuts_for_context, ShortcutContext};
use dioxus::prelude::*;

/// Keyboard Shortcuts reference modal rendered above workspace overlays (`z-index: 220`),
/// populated directly from `crate::shortcuts::SHORTCUT_REGISTRY` so display and dispatch
/// stay strictly synchronized.
#[component]
pub fn ShortcutsModalView(is_open: bool, on_close: EventHandler<()>) -> Element {
    if !is_open {
        return rsx! {};
    }

    rsx! {
        div {
            id: "shortcuts-modal-backdrop",
            class: "shortcuts-modal-backdrop open",
            onclick: move |_| on_close.call(()),
            div {
                id: "shortcuts-modal-dialog",
                class: "shortcuts-modal-dialog",
                role: "dialog",
                "aria-modal": "true",
                "aria-labelledby": "shortcuts-modal-title",
                tabindex: "-1",
                onclick: move |evt| evt.stop_propagation(),
                div { class: "overlay-header-bar shortcuts-modal-header",
                    div { class: "overlay-title-cluster",
                        h2 {
                            id: "shortcuts-modal-title",
                            class: "browser-title",
                            "Keyboard Shortcuts"
                        }
                    }
                    div { class: "overlay-header-controls",
                        button {
                            r#type: "button",
                            id: "close-shortcuts-modal-btn",
                            class: "overlay-close-btn",
                            "aria-label": "Close keyboard shortcuts",
                            onclick: move |_| on_close.call(()),
                            "✕ Close"
                        }
                    }
                }

                div { class: "shortcuts-modal-grid",
                    for &ctx in ShortcutContext::ALL {
                        section {
                            key: "shortcut-ctx-{ctx.id_slug()}",
                            class: "shortcuts-section",
                            "data-shortcut-context": "{ctx.id_slug()}",
                            h3 { class: "shortcuts-section-title", "{ctx.title()}" }
                            if let Some(note) = ctx.subtitle() {
                                p { class: "shortcuts-section-note", "{note}" }
                            }
                            ul { class: "shortcuts-list",
                                for spec in shortcuts_for_context(ctx) {
                                    li {
                                        key: "shortcut-row-{spec.id.slug()}",
                                        class: "shortcuts-row",
                                        span { class: "shortcuts-desc", "{spec.description}" }
                                        span { class: "shortcuts-keys",
                                            for (c_idx, chord) in spec.chords.iter().enumerate() {
                                                if c_idx > 0 && !spec.chord_joiner.is_empty() {
                                                    span { class: "shortcuts-chord-sep", "{spec.chord_joiner}" }
                                                }
                                                span { class: "shortcuts-chord",
                                                    for (k_idx, key_cap) in chord.iter().enumerate() {
                                                        if k_idx > 0 {
                                                            span { class: "shortcuts-key-plus", "+" }
                                                        }
                                                        kbd { class: "shortcut-kbd", "{key_cap}" }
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::SHORTCUT_REGISTRY;

    #[test]
    fn shortcuts_modal_renders_every_registry_context_and_entry_without_footer_bloat() {
        use crate::components::card_hover_preview::tests::TestDom;
        use dioxus::dioxus_core::VirtualDom;

        #[component]
        fn OpenHarness() -> Element {
            rsx! {
                ShortcutsModalView {
                    is_open: true,
                    on_close: move |_| {},
                }
            }
        }

        #[component]
        fn ClosedHarness() -> Element {
            rsx! {
                ShortcutsModalView {
                    is_open: false,
                    on_close: move |_| {},
                }
            }
        }

        let mut closed_vdom = VirtualDom::new(ClosedHarness);
        let mut closed_dom = TestDom::new();
        closed_vdom.rebuild(&mut closed_dom);
        assert!(
            closed_dom
                .find_by_attr(0, "id", Some("shortcuts-modal-dialog"))
                .is_empty(),
            "Closed ShortcutsModalView must render empty without keeping modal DOM mounted"
        );

        let mut open_vdom = VirtualDom::new(OpenHarness);
        let mut dom = TestDom::new();
        open_vdom.rebuild(&mut dom);

        let dialogs = dom.find_by_attr(0, "id", Some("shortcuts-modal-dialog"));
        assert_eq!(dialogs.len(), 1);
        let dlg = dialogs[0];
        assert_eq!(dom.attr(dlg, "role"), Some("dialog"));
        assert_eq!(dom.attr(dlg, "aria-modal"), Some("true"));
        assert!(!dom
            .find_by_attr(0, "id", Some("close-shortcuts-modal-btn"))
            .is_empty());
        assert!(
            dom.find_by_tag(0, "footer").is_empty()
                && dom.find_by_class(0, "shortcuts-modal-footer").is_empty(),
            "ShortcutsModalView must not include a modal footer hint strip"
        );

        let full_text = dom.node_text(dlg);
        for &ctx in ShortcutContext::ALL {
            assert!(
                !dom.find_by_attr(dlg, "data-shortcut-context", Some(ctx.id_slug()))
                    .is_empty(),
                "ShortcutsModalView must render context group `{}`",
                ctx.title()
            );
            assert!(full_text.contains(ctx.title()));
        }

        let kbd_texts: Vec<String> = dom
            .find_by_tag(dlg, "kbd")
            .into_iter()
            .map(|id| dom.node_text(id))
            .collect();
        for spec in SHORTCUT_REGISTRY {
            assert!(
                full_text.contains(spec.description),
                "ShortcutsModalView must render registry description `{}`",
                spec.description
            );
            for chord in spec.chords {
                for key_cap in *chord {
                    assert!(
                        kbd_texts.iter().any(|t| t == key_cap),
                        "ShortcutsModalView must render `<kbd>` badge for `{key_cap}`"
                    );
                }
            }
        }
    }

    #[test]
    fn shortcuts_css_focus_contrast_and_removed_arrow_pagination_invariants() {
        let styles_css = include_str!("../../../../web/styles.css");
        let shell_css = include_str!("../../../../web/styles/shell.css");
        let app_rs = include_str!("../app.rs");
        let expanded_rs = include_str!("expanded_section_modal.rs");
        let drawer_rs = include_str!("requirement_drawer.rs");
        let storage_ts = include_str!("../../../../web/src/storage-cache.ts");

        // Topbar parity controls live in shell.css and tile keyboard focus lives in styles.css
        assert!(shell_css.contains(".topbar-search-hint"));
        assert!(shell_css.contains(".shortcuts-help-btn"));
        assert!(styles_css.contains(".mdm-card-tile:focus-visible"));
        assert!(styles_css.contains(".shortcuts-modal-dialog"));
        assert!(
            styles_css.contains(".shortcuts-modal-grid::-webkit-scrollbar")
                && styles_css.contains("scrollbar-color:")
                && styles_css
                    .contains(".shortcuts-section[data-shortcut-context=\"custom-card-studio\"]"),
            "Shortcuts modal grid must pair short sections with zero orphan cell and theme its scrollbar"
        );
        assert!(
            !styles_css.contains(".shortcuts-modal-dialog {\n  will-change")
                && !styles_css.contains(".shortcuts-modal-backdrop {\n  will-change"),
            "Shortcuts modal must not promote idle GPU layers via will-change"
        );

        // Zero ArrowLeft/ArrowRight pagination handlers remain in modal/drawer grids or TS fallback
        assert!(
            !drawer_rs.contains("Key::ArrowLeft") && !drawer_rs.contains("Key::ArrowRight"),
            "requirement_drawer.rs must replace ArrowLeft/ArrowRight pagination with PageUp/PageDown"
        );
        assert!(
            !storage_ts.contains("handleExpandedSectionArrowFallback"),
            "storage-cache.ts must replace handleExpandedSectionArrowFallback with PageUp/PageDown fallback"
        );
        assert!(
            app_rs.contains("Key::PageUp") && app_rs.contains("Key::PageDown"),
            "app.rs Card Browser must paginate with PageUp/PageDown"
        );
        assert!(
            expanded_rs.contains("Key::PageUp") && expanded_rs.contains("Key::PageDown"),
            "expanded_section_modal.rs must paginate with PageUp/PageDown"
        );
    }
}
