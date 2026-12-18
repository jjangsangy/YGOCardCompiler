pub mod app;
pub mod bootcamp_data;
pub mod bridge;
pub mod components;
pub mod requirements;
pub mod search_debounce;
pub mod shortcuts;

pub use crate::app::{
    CardSearchFilter, RequirementPresetKey, Route, SandboxPresetKey, WorkspaceTab,
};
pub use crate::components::psct_inspector::active_query_for_entity;
pub use crate::components::requirement_drawer::{
    expand_requirements_for_drawer, filter_similar_cards, filter_similar_cards_with_facets,
    format_friendly_group_title,
};
pub use crate::requirements::{build_resolved_requirements, CardSummary, ResolvedRequirementSet};

use wasm_bindgen::prelude::*;

/// Decodes the pre-fetched `cards-index.bin` (and optional `popularity.bin` sidecar) and mounts
/// the declarative Dioxus web application onto `#app` with the full corpus ready on frame 1.
#[wasm_bindgen]
pub fn mount_dioxus_app(
    index_bytes: &[u8],
    popularity_bytes: Option<js_sys::Uint8Array>,
) -> Result<(), JsValue> {
    let mut index = ygo_psct_core::db::CardIndex::from_bincode_bytes(index_bytes)
        .map_err(|err| JsValue::from_str(&format!("Failed to decode cards-index.bin: {err}")))?;
    let mut popularity_applied = false;
    if let Some(pop_arr) = popularity_bytes {
        let pop_vec = pop_arr.to_vec();
        if !pop_vec.is_empty() && index.apply_popularity_sidecar_bytes(&pop_vec).is_ok() {
            popularity_applied = true;
        }
    }
    app::set_preloaded_card_index(index, popularity_applied);
    dioxus_web::launch::launch_cfg(app::App, dioxus_web::Config::new().rootname("app"));
    Ok(())
}

/// Returns the binary `CardIndexSnapshot` schema version compiled into this WASM module.
#[wasm_bindgen]
pub fn card_index_snapshot_version() -> u32 {
    ygo_psct_core::db::CARD_INDEX_SNAPSHOT_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;
    use ygo_psct_core::compile_card;
    use ygo_psct_core::db::CardIndex;
    use ygo_psct_core::query::{CardQuery, CorpusCategoryFilter};
    use ygo_psct_core::rate_limiter::MAX_PAGE_DOWNLOAD_CARDS;
    use ygo_psct_core::svg_card::compute_card_svg_layout;
    use ygo_psct_core::types::{Attribute, Block, CardData, CardType, Race};
    use ygo_psct_core::visualizer::VisualStep;

    /// Curated card IDs covering all card frames (Normal, Effect, Ritual, Fusion, Synchro, Xyz,
    /// Pendulum, Link, Spell, Trap) and key PSCT/ruling edge cases for fast debug-mode tests.
    const REPRESENTATIVE_CARD_IDS: &[u32] = &[
        46986414, // Dark Magician (Normal)
        38033121, // Dark Magician Girl (Effect)
        90960358, // Toon Dark Magician Girl (Toon)
        7084129,  // Magician's Rod
        23020408, // Soul Servant (Quick-Play Spell)
        47222536, // Dark Magical Circle (Continuous Spell)
        1784686,  // The Eye of Timaeus (Normal Spell)
        41735184, // Dark Magic Inheritance
        43898403, // Twin Twisters
        74117290, // Dark World Dealings
        70095154, // Cyber Dragon
        23893227, // Cyber Dragon Core
        24508238, // D.D. Crow
        84013237, // Number 39: Utopia (Xyz)
        76794549, // Astrograph Sorcerer (Pendulum)
        86066372, // Accesscode Talker (Link)
        92714517, // Big Welcome Labrynth (Normal Trap)
        37818794, // Red-Eyes Dark Dragoon (Fusion)
        44508094, // Stardust Dragon (Synchro)
        64655485, // Elemental HERO Brave Neos (Fusion)
        29301450, // S:P Little Knight (Link)
        84815190, // Baronne de Fleur (Synchro)
        14558127, // Ash Blossom & Joyous Spring (Tuner)
        41420027, // Solemn Judgment (Counter Trap)
        90448279, // Divine Arsenal AA-ZEUS - Sky Thunder (Xyz)
        16195942, // Dark Rebellion Xyz Dragon (Xyz)
        16178681, // Odd-Eyes Pendulum Dragon (Pendulum)
        74677422, // Red-Eyes Black Dragon (Normal)
        89631139, // Blue-Eyes White Dragon (Normal)
        92731385, // Tearlaments Kitkallos (Fusion)
        5405694,  // Black Luster Soldier (Ritual)
    ];

    fn representative_cards(index: &CardIndex) -> Vec<&CardData> {
        let mut cards: Vec<&CardData> = REPRESENTATIVE_CARD_IDS
            .iter()
            .filter_map(|&id| index.get_card(id))
            .collect();
        for c in index.cards().iter().take(32) {
            if !cards.iter().any(|existing| existing.id == c.id) {
                cards.push(c);
            }
        }
        cards
    }

    #[test]
    fn corpus_index_compiles_cards_and_resolves_requirements() {
        let index = CardIndex::cached_corpus_index();
        assert!(index.cards().len() > 14_000);

        let soul_servant = index.get_card(23020408).expect("Soul Servant exists");
        let soul_doc = compile_card(soul_servant, Some(index));
        assert_eq!(soul_doc.reconstruct(), soul_servant.desc);
        let soul_layout = compute_card_svg_layout(soul_servant);
        assert_eq!(soul_layout.card_id, 23020408);
        let soul_reqs = build_resolved_requirements(soul_servant, &soul_doc, index);
        let soul_labels: Vec<&str> = soul_reqs.iter().map(|r| r.label.as_str()).collect();
        assert!(
            soul_labels
                .iter()
                .any(|l| l.contains("Cards mentioning \"Dark Magician\"")),
            "Soul Servant labels missing Dark Magician mentions: {soul_labels:?}"
        );
        assert!(
            soul_labels
                .iter()
                .any(|l| l.contains("\"Palladium\" monsters")),
            "Soul Servant labels missing Palladium monsters: {soul_labels:?}"
        );
        assert!(soul_labels.iter().all(|l| !l.contains("monsterss")));
        assert!(soul_labels.iter().all(|l| !l.contains("DARK monster")));
        assert!(soul_labels
            .iter()
            .all(|l| !l.contains("Cards mentioning \"Soul Servant\"")));

        let timaeus = index.get_card(1784686).expect("The Eye of Timaeus exists");
        let timaeus_doc = compile_card(timaeus, Some(index));
        let timaeus_reqs = build_resolved_requirements(timaeus, &timaeus_doc, index);
        let timaeus_labels: Vec<&str> = timaeus_reqs.iter().map(|r| r.label.as_str()).collect();
        assert!(timaeus_labels
            .iter()
            .any(|l| l.contains("Cost/Target Filter: \"Dark Magician\" monster")));
        assert!(timaeus_labels.iter().all(|l| !l.contains("DARK monster")));
        assert!(timaeus_labels
            .iter()
            .all(|l| !l.contains("Cards mentioning \"The Eye of Timaeus\"")));

        let cyber_core = index.get_card(23893227).expect("Cyber Dragon Core exists");
        let cyber_doc = compile_card(cyber_core, Some(index));
        let cyber_reqs = build_resolved_requirements(cyber_core, &cyber_doc, index);
        let cyber_labels: Vec<&str> = cyber_reqs.iter().map(|r| r.label.as_str()).collect();
        assert!(cyber_labels
            .iter()
            .any(|l| l.contains("Resolution Filter: \"Cyber\" Spell/Trap")));
        assert!(cyber_labels
            .iter()
            .any(|l| l.contains("Resolution Filter: \"Cyber Dragon\" monster")));
        assert!(cyber_labels.iter().all(|l| !l.contains("Dragon monster")));
        assert!(cyber_labels
            .iter()
            .all(|l| !l.contains("Cards mentioning \"Cyber Dragon Core\"")));

        let accesscode = index.get_card(86066372).expect("Accesscode Talker exists");
        let accesscode_doc = compile_card(accesscode, Some(index));
        let accesscode_reqs = build_resolved_requirements(accesscode, &accesscode_doc, index);
        assert!(accesscode_reqs
            .iter()
            .all(|r| !r.label.contains("Cards mentioning \"Accesscode Talker\"")));
        assert!(index
            .evaluate_query(&CardQuery::MentionsCard(86066372))
            .is_empty());

        let mentions_dm: Vec<&str> = index
            .evaluate_query(&CardQuery::MentionsCard(46986414))
            .into_iter()
            .map(|c| c.name.as_str())
            .collect();
        assert!(mentions_dm.contains(&"Soul Servant"));
        assert!(!mentions_dm.contains(&"The Eye of Timaeus"));
    }

    #[test]
    fn dioxus_ast_indexer_and_conjunction_frames_align_with_visual_steps() {
        let index = CardIndex::cached_corpus_index();
        for card in representative_cards(index) {
            let doc = compile_card(card, Some(index));
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            let mut cursor = 0usize;
            let _pend = components::psct_inspector::index_blocks_with_offset(
                &doc.pendulum_blocks,
                &mut cursor,
            );
            let _mon = components::psct_inspector::index_blocks_with_offset(
                &doc.monster_blocks,
                &mut cursor,
            );
            assert_eq!(
                cursor,
                steps.len(),
                "Dioxus IndexedBlock step cursor must match total VisualStep count for {}",
                card.name
            );
            let frames = ygo_psct_core::visualizer::build_conjunction_playback_frames(&steps);
            let frame_step_count: usize = frames.iter().map(|f| f.steps.len()).sum();
            assert_eq!(frame_step_count, steps.len());
        }
    }

    #[test]
    fn deduplicates_requirements_and_populates_material_line_query() {
        let index = CardIndex::cached_corpus_index();

        // 1. MaterialLine query populated on Number 39: Utopia ("2 Level 4 monsters")
        let utopia = index.get_card(84013237).expect("Utopia exists");
        let utopia_doc = compile_card(utopia, Some(index));
        assert!(matches!(
            utopia_doc.monster_blocks.first(),
            Some(Block::MaterialLine { query: Some(_), .. })
        ));

        // 2. Tearlaments Kitkallos deduplicates identical Archetype queries between clause and entity pass
        let mock = |id, name: &str, ct, race, sc, desc: &str| {
            let mut c = index.cards()[0].clone();
            c.id = id;
            c.name = name.into();
            c.card_type = ct;
            c.race = race;
            c.setcode = sc;
            c.desc = desc.into();
            c
        };
        let m = CardType::MONSTER;
        let kit_card = mock(
            92731385,
            "Tearlaments Kitkallos",
            m | CardType::FUSION | CardType::EFFECT,
            Race::AQUA,
            0x181,
            "1 \"Tearlaments\" monster + 1 Aqua monster\nIf this card is Special Summoned: You can take 1 \"Tearlaments\" card from your Deck, and either add it to your hand or send it to the GY. You can target 1 monster you control; Special Summon 1 \"Tearlaments\" monster from your hand or GY, and if you do, send the targeted monster to the GY. If this card is sent to the GY by card effect: You can send the top 5 cards of your Deck to the GY. You can only use each effect of \"Tearlaments Kitkallos\" once per turn.",
        );
        let kit_pool = vec![
            kit_card.clone(),
            mock(
                73956664,
                "Tearlaments Reinoheart",
                m | CardType::EFFECT,
                Race::WARRIOR,
                0x181,
                "",
            ),
            mock(
                28226490,
                "Tearlaments Kaleido-Heart",
                m | CardType::FUSION | CardType::EFFECT,
                Race::FIEND,
                0x181,
                "",
            ),
            mock(
                14957440,
                "Tearlaments Sulliek",
                CardType::TRAP | CardType::CONTINUOUS,
                Race::empty(),
                0x181,
                "",
            ),
            mock(
                85639257,
                "Aqua Madoor",
                m | CardType::NORMAL,
                Race::AQUA,
                0,
                "",
            ),
        ];
        let kit_idx = CardIndex::from_cards_and_archetypes(
            kit_pool,
            vec![ygo_psct_core::archetype::ArchetypeEntry {
                setcode: 0x181,
                name: "Tearlaments".into(),
            }],
        );
        let kit_reqs = build_resolved_requirements(
            &kit_card,
            &compile_card(&kit_card, Some(&kit_idx)),
            &kit_idx,
        );
        let deck_tearl = kit_reqs
            .iter()
            .find(|r| r.label == "Resolution Filter: \"Tearlaments\" card")
            .unwrap();
        assert!(
            deck_tearl.cards.iter().any(|c| c.id == 73956664)
                && deck_tearl.cards.iter().any(|c| c.id == 14957440)
        );
        assert!(deck_tearl
            .cards
            .iter()
            .all(|c| !CardType::from_bits_retain(c.card_type_bits).is_extra_deck()));
        let hg_tearl = kit_reqs
            .iter()
            .find(|r| r.label == "Resolution Filter: \"Tearlaments\" monster")
            .unwrap();
        assert!(
            hg_tearl.cards.iter().any(|c| c.id == 73956664)
                && hg_tearl.cards.iter().any(|c| c.id == 28226490)
        );
        assert_eq!(
            kit_reqs
                .iter()
                .filter(|r| format_friendly_group_title(&r.label) == "\"Tearlaments\" Monsters")
                .count(),
            1
        );
        assert!(kit_reqs
            .iter()
            .any(|r| r.label == "Material Filter: Aqua monster"));

        // 3. Category-scoped MentionsCard query includes category in label and suppresses redundant un-scoped MentionsCard
        let circle = index.get_card(47222536).expect("Dark Magical Circle");
        let circle_doc = compile_card(circle, Some(index));
        let circle_reqs = build_resolved_requirements(circle, &circle_doc, index);
        assert!(circle_reqs
            .iter()
            .any(|r| r.label == "Resolution Filter: Spell/Trap that mentions \"Dark Magician\""));

        // 4. Cropped artwork URLs resolve synchronously in O(1) to images.ygoprodeck.com
        let lab = index.get_card(92714517).expect("Big Welcome Labrynth");
        assert_eq!(
            components::resolve_card_art_url_from_ptr(lab.id, lab.art).as_deref(),
            Some("https://images.ygoprodeck.com/images/cards_cropped/92714517.jpg")
        );
        assert_eq!(
            components::resolve_card_art_url_from_ptr(99999999, None),
            None
        );

        // 5. Local search filtering and <= 256 pagination cap on resolved requirement sets
        let dm_req = circle_reqs
            .iter()
            .find(|r| r.label == "Resolution Filter: Spell/Trap that mentions \"Dark Magician\"")
            .expect("Dark Magical Circle has Spell/Trap that mentions Dark Magician requirement");
        let filtered =
            components::requirement_drawer::filter_similar_cards(&dm_req.cards, "Soul Servant");
        assert!(!filtered.is_empty());
        assert!(filtered.iter().all(|c| c.name.contains("Soul Servant")));

        let page_slice = ygo_psct_core::rate_limiter::paginate_items(&dm_req.cards, 0, 500);
        assert!(page_slice.items.len() <= MAX_PAGE_DOWNLOAD_CARDS);

        // 6. Fuzzy name-only search in CardIndex::search_cards_by_name
        let (_, sp_hits) = index.search_cards_by_name("sp little knight", None, 5);
        assert!(sp_hits.iter().any(|c| c.name == "S:P Little Knight"));
        let (_, baronne_hits) = index.search_cards_by_name("barone de fluer", None, 5);
        assert!(baronne_hits.iter().any(|c| c.name == "Baronne de Fleur"));
        let (_, desc_only_hits) = index.search_cards_by_name("excavate", None, 10);
        assert!(!desc_only_hits.iter().any(|c| c.name == "Pot of Prosperity"));
    }

    #[test]
    fn astrograph_sorcerer_and_corpus_selectable_entities_open_related_cards_entries() {
        let index = CardIndex::cached_corpus_index();
        let astro = index.get_card(76794549).expect("Astrograph Sorcerer");
        let astro_doc = compile_card(astro, Some(index));
        let astro_reqs = build_resolved_requirements(astro, &astro_doc, index);

        // 1. Default Related Cards drawer for Astrograph Sorcerer includes all 4 Dragon groups + named cards
        let default_drawer = expand_requirements_for_drawer(astro.id, &astro_reqs, None, index);
        let default_titles: Vec<String> = default_drawer
            .iter()
            .map(|r| format_friendly_group_title(&r.label))
            .collect();
        for expected_title in [
            "Specifically Named Cards",
            "\"Pendulum Dragon\" Monsters",
            "\"Xyz Dragon\" Monsters",
            "\"Synchro Dragon\" Monsters",
            "\"Fusion Dragon\" Monsters",
        ] {
            let group = default_drawer
                .iter()
                .find(|r| format_friendly_group_title(&r.label) == expected_title)
                .unwrap_or_else(|| {
                    panic!(
                        "Astrograph Sorcerer Related Cards missing '{expected_title}' in {default_titles:?}"
                    )
                });
            assert!(
                !group.cards.is_empty(),
                "Related Cards group '{expected_title}' on Astrograph Sorcerer must not be empty"
            );
        }

        // 2. Selecting each selectable entity in Astrograph Sorcerer resolves an ActiveRequirementQuery
        //    and places its corresponding non-empty Related Cards entry at index 0
        let selectable_entities: Vec<_> = astro_doc
            .all_entities()
            .into_iter()
            .filter(|ann| active_query_for_entity(&ann.entity).is_some())
            .collect();
        assert_eq!(
            selectable_entities.len(),
            7,
            "Astrograph Sorcerer must have 7 selectable entities (Stargazer Magician, Astrograph Sorcerer, Pendulum Dragon, Xyz Dragon, Synchro Dragon, Fusion Dragon, Supreme King Z-ARC)"
        );

        for ann in selectable_entities {
            let active_req = active_query_for_entity(&ann.entity)
                .expect("Selectable entity must produce ActiveRequirementQuery");
            let expanded =
                expand_requirements_for_drawer(astro.id, &astro_reqs, Some(&active_req), index);
            assert!(
                !expanded.is_empty(),
                "Selecting {:?} on Astrograph Sorcerer must produce Related Cards groups",
                ann.entity
            );
            assert!(
                !expanded[0].cards.is_empty(),
                "Top Related Cards group '{}' for {:?} on Astrograph Sorcerer must have matching cards",
                expanded[0].label,
                ann.entity
            );
        }
    }

    fn verify_corpus_selectable_entities_open_related_cards(full_index: &CardIndex) {
        assert!(full_index.cards().len() > 14000);

        let mut unresolved_effect_cards = Vec::new();
        for card in representative_cards(full_index) {
            if card.card_type.contains(CardType::NORMAL) && !card.card_type.is_pendulum() {
                continue;
            }
            let doc = compile_card(card, Some(full_index));
            for ann in doc.all_entities() {
                if let ygo_psct_core::types::EntitySpan::Card { id: 0, name } = &ann.entity {
                    unresolved_effect_cards.push((card.id, card.name.clone(), name.clone()));
                }
            }
        }
        assert!(
            unresolved_effect_cards.is_empty(),
            "Found unresolved EntitySpan::Card {{ id: 0 }} in effect cards: {:?}",
            &unresolved_effect_cards[..unresolved_effect_cards.len().min(20)]
        );

        // Check representative complex cards in the full 14k corpus
        for &cid in &[
            76794549u32, // Astrograph Sorcerer
            23020408,    // Soul Servant
            47222536,    // Dark Magical Circle
            1784686,     // The Eye of Timaeus
            92714517,    // Big Welcome Labrynth
            23893227,    // Cyber Dragon Core
            92731385,    // Tearlaments Kitkallos
        ] {
            let c = full_index.get_card(cid).expect("card in full index");
            let doc = compile_card(c, Some(full_index));
            for ann in doc.all_entities() {
                if let ygo_psct_core::types::EntitySpan::Card { id: 0, name } = &ann.entity {
                    panic!(
                        "Unresolved EntitySpan::Card {{ id: 0, name: {name} }} on {} ({})",
                        c.name, c.id
                    );
                }
            }
            let reqs = build_resolved_requirements(c, &doc, full_index);
            assert!(!reqs.is_empty());
            let expanded = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
            assert!(
                !expanded.is_empty() && !expanded[0].cards.is_empty(),
                "Card {} ({}) failed to open non-empty Related Cards entry",
                c.name,
                c.id
            );
        }
    }

    fn query_has_mentions_card(q: &CardQuery) -> bool {
        match q {
            CardQuery::MentionsCard(_) => true,
            CardQuery::And(items) | CardQuery::Or(items) => {
                items.iter().any(query_has_mentions_card)
            }
            CardQuery::Except(base, _) => query_has_mentions_card(base),
            _ => false,
        }
    }

    #[test]
    fn dark_magician_girl_and_mentions_cards_related_groups_invariants() {
        let index = CardIndex::cached_corpus_index();
        {
            // 1. Dark Magician Girl (`38033121`):
            //    Must have ONLY `"Specifically Named Cards"` containing Dark Magician (`46986414`)
            //    and Magician of Black Chaos (`30208479`), and NO `"Cards that mention ..."` groups.
            let dmg = index.get_card(38033121).expect("Dark Magician Girl");
            let dmg_doc = compile_card(dmg, Some(index));
            let dmg_reqs = build_resolved_requirements(dmg, &dmg_doc, index);
            let dmg_drawer = expand_requirements_for_drawer(dmg.id, &dmg_reqs, None, index);
            let dmg_titles: Vec<String> = dmg_drawer
                .iter()
                .map(|r| format_friendly_group_title(&r.label))
                .collect();
            assert_eq!(
                dmg_titles,
                vec!["Specifically Named Cards"],
                "Dark Magician Girl must only display 'Specifically Named Cards', got {dmg_titles:?}"
            );
            let dmg_named_ids: Vec<u32> = dmg_drawer[0].cards.iter().map(|c| c.id).collect();
            assert_eq!(
                dmg_named_ids,
                vec![46986414, 30208479],
                "Dark Magician Girl 'Specifically Named Cards' must contain Dark Magician (46986414) and Magician of Black Chaos (30208479)"
            );
            assert!(
                !dmg_drawer.iter().any(|r| query_has_mentions_card(&r.query)
                    || format_friendly_group_title(&r.label).contains("mention")),
                "Dark Magician Girl must have zero 'Cards that mention ...' groups"
            );

            // 2. Cards that genuinely search for cards mentioning "X":
            //    - Magician's Rod (`7084129`): Specifically Named Cards (Dark Magician `46986414`) + Spell/Trap that mentions "Dark Magician"
            let rod = index.get_card(7084129).expect("Magician's Rod");
            let rod_doc = compile_card(rod, Some(index));
            let rod_reqs = build_resolved_requirements(rod, &rod_doc, index);
            let rod_drawer = expand_requirements_for_drawer(rod.id, &rod_reqs, None, index);
            assert_eq!(rod_drawer[0].label, "Specifically Named Cards");
            assert_eq!(
                rod_drawer[0].cards.iter().map(|c| c.id).collect::<Vec<_>>(),
                vec![46986414]
            );
            assert!(
                rod_drawer.iter().any(|r| {
                    r.label
                        .contains("Spell/Trap that mentions \"Dark Magician\"")
                        && query_has_mentions_card(&r.query)
                        && !r.cards.is_empty()
                }),
                "Magician's Rod must include 'Spell/Trap that mentions \"Dark Magician\"' group"
            );

            //    - Dark Magic Inheritance (`41735184`): Specifically Named Cards (Dark Magician & Dark Magician Girl)
            //      + Spell/Trap that mentions "Dark Magician" + Spell/Trap that mentions "Dark Magician Girl"
            let dmi = index.get_card(41735184).expect("Dark Magic Inheritance");
            let dmi_doc = compile_card(dmi, Some(index));
            let dmi_reqs = build_resolved_requirements(dmi, &dmi_doc, index);
            let dmi_drawer = expand_requirements_for_drawer(dmi.id, &dmi_reqs, None, index);
            assert_eq!(dmi_drawer[0].label, "Specifically Named Cards");
            assert_eq!(
                dmi_drawer[0].cards.iter().map(|c| c.id).collect::<Vec<_>>(),
                vec![46986414, 38033121]
            );
            assert!(dmi_drawer.iter().any(|r| r
                .label
                .contains("Spell/Trap that mentions \"Dark Magician\"")
                && !r.cards.is_empty()));
            assert!(dmi_drawer.iter().any(|r| {
                r.label
                    .contains("Spell/Trap that mentions \"Dark Magician Girl\"")
                    && !r.cards.is_empty()
            }));

            //    - Elemental HERO Brave Neos (`64655485`): Specifically Named Cards (Elemental HERO Neos `89943723`)
            //      + Spell/Trap that mentions "Elemental HERO Neos" + archetype & material queries
            let brave_neos = index.get_card(64655485).expect("Elemental HERO Brave Neos");
            let bn_doc = compile_card(brave_neos, Some(index));
            let bn_reqs = build_resolved_requirements(brave_neos, &bn_doc, index);
            let bn_drawer = expand_requirements_for_drawer(brave_neos.id, &bn_reqs, None, index);
            assert_eq!(bn_drawer[0].label, "Specifically Named Cards");
            assert_eq!(
                bn_drawer[0].cards.iter().map(|c| c.id).collect::<Vec<_>>(),
                vec![89943723]
            );
            assert!(bn_drawer.iter().any(|r| {
                r.label
                    .contains("Spell/Trap that mentions \"Elemental HERO Neos\"")
                    && query_has_mentions_card(&r.query)
                    && !r.cards.is_empty()
            }));
            assert!(bn_drawer
                .iter()
                .any(|r| format_friendly_group_title(&r.label) == "\"Neo-Spacian\" Monsters"));
            assert!(bn_drawer
                .iter()
                .any(|r| format_friendly_group_title(&r.label) == "\"HERO\" Monsters"));
            assert!(bn_drawer.iter().any(|r| {
                format_friendly_group_title(&r.label) == "Level 4 or lower Effect Monsters"
            }));

            //    - Red-Eyes Dark Dragoon (`37818794`): Specifically Named Cards (Dark Magician `46986414` & Red-Eyes Black Dragon `74677422`)
            //      + Dragon Effect Monsters (`1 Dragon Effect Monster` from `"Red-Eyes Black Dragon" or 1 Dragon Effect Monster`)
            let dragoon = index.get_card(37818794).expect("Red-Eyes Dark Dragoon");
            let dragoon_doc = compile_card(dragoon, Some(index));
            let dragoon_reqs = build_resolved_requirements(dragoon, &dragoon_doc, index);
            let dragoon_drawer =
                expand_requirements_for_drawer(dragoon.id, &dragoon_reqs, None, index);
            assert_eq!(dragoon_drawer[0].label, "Specifically Named Cards");
            assert_eq!(
                dragoon_drawer[0]
                    .cards
                    .iter()
                    .map(|c| c.id)
                    .collect::<Vec<_>>(),
                vec![46986414, 74677422]
            );
            assert!(
                dragoon_drawer.iter().any(|r| {
                    format_friendly_group_title(&r.label) == "Dragon Effect Monsters"
                        && !r.cards.is_empty()
                }),
                "Red-Eyes Dark Dragoon must include non-empty 'Dragon Effect Monsters' group"
            );
        }

        // Subtype-qualified mention headings pluralize cleanly in format_friendly_group_title
        assert_eq!(
            format_friendly_group_title(
                "Cost/Target Filter: Fusion Monster that mentions \"Fallen of Albaz\""
            ),
            "Fusion Monsters that mention \"Fallen of Albaz\""
        );
        assert_eq!(
            format_friendly_group_title(
                "Resolution Filter: Equip Spell that mentions \"Adventurer Token\""
            ),
            "Equip Spells that mention \"Adventurer Token\""
        );
        assert_eq!(
            format_friendly_group_title(
                "Resolution Filter: Continuous Trap that mentions \"Dark Magician\""
            ),
            "Continuous Traps that mention \"Dark Magician\""
        );

        // 3. Corpus-wide invariants across demo_index and a broad slice of full_index:
        //    - Never fabricates transitive `MentionsCard` groups when text has no mentions-marker (`mention` / `list` / `in its text`)
        //    - Never omits `"Specifically Named Cards"` when a card has non-self `EntitySpan::Card` references
        //    - Never emits bare unfiltered `CardQuery::Category(_)` groups or duplicate friendly group titles
        let check_card_invariants = |card: &CardData, index: &CardIndex| {
            let doc = compile_card(card, Some(index));
            let reqs = build_resolved_requirements(card, &doc, index);
            let drawer = expand_requirements_for_drawer(card.id, &reqs, None, index);

            let lower_desc = card.desc.to_ascii_lowercase();
            let has_mentions_marker = lower_desc.contains("mention")
                || lower_desc.contains("list")
                || lower_desc.contains("in its text");

            let mut seen_titles = std::collections::HashSet::new();
            for group in &drawer {
                let title = format_friendly_group_title(&group.label);
                assert!(
                    seen_titles.insert(title.clone()),
                    "Duplicate Related Cards group title '{title}' on card {} ({})",
                    card.id,
                    card.name
                );
                assert!(
                    !matches!(group.query, CardQuery::Category(_)),
                    "Unfiltered generic category query {:?} emitted on card {} ({})",
                    group.query,
                    card.id,
                    card.name
                );
                assert!(
                    !title.starts_with("Cards that summon ")
                        && !title.starts_with("Cards that use "),
                    "Card {} ({}) fabricated transitive Token/Counter group '{}' in default drawer",
                    card.id,
                    card.name,
                    title
                );
                if !has_mentions_marker {
                    assert!(
                        !query_has_mentions_card(&group.query)
                            && !title.starts_with("Cards that mention "),
                        "Card {} ({}) has no mentions-marker in text but fabricated MentionsCard group '{}': {:?}",
                        card.id,
                        card.name,
                        title,
                        group.query
                    );
                }
            }

            // Verify all positive non-self EntitySpan::Card references are present in "Specifically Named Cards"
            let mut expected_named_ids = Vec::new();
            for block in doc.all_blocks() {
                let mut ents = Vec::new();
                block.collect_entities(&mut ents);
                for ann in ents {
                    match &ann.entity {
                        ygo_psct_core::types::EntitySpan::Card { id, name } => {
                            let is_self = *id == card.id || name.eq_ignore_ascii_case(&card.name);
                            if *id != 0
                                && !ygo_psct_core::db::is_negative_or_excluded_card_reference(
                                    &doc.raw_text,
                                    ann.span,
                                )
                                && !((is_self || card.id == 0)
                                    && ygo_psct_core::db::is_restriction_self_reference(
                                        &doc.raw_text,
                                        ann.span,
                                    ))
                                && index.get_card(*id).is_some()
                                && !expected_named_ids.contains(id)
                            {
                                expected_named_ids.push(*id);
                            }
                        }
                        ygo_psct_core::types::EntitySpan::Archetype {
                            name,
                            setcode: None,
                            ..
                        } if !name.eq_ignore_ascii_case(&card.name)
                            && !ygo_psct_core::db::is_negative_or_excluded_card_reference(
                                &doc.raw_text,
                                ann.span,
                            )
                            && !ygo_psct_core::db::is_restriction_self_reference(
                                &doc.raw_text,
                                ann.span,
                            ) =>
                        {
                            if let Some(cid) = index.lookup_card_id_by_name(name) {
                                if cid != card.id
                                    && !expected_named_ids.contains(&cid)
                                    && index.query_is_unique_match(
                                        &CardQuery::Archetype {
                                            name: name.clone(),
                                            setcode: None,
                                        },
                                        cid,
                                    )
                                {
                                    expected_named_ids.push(cid);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }

            if !expected_named_ids.is_empty() {
                let named_group = drawer
                    .iter()
                    .find(|g| g.label == "Specifically Named Cards")
                    .unwrap_or_else(|| {
                        panic!(
                            "Card {} ({}) references cards {:?} but omitted 'Specifically Named Cards'",
                            card.id, card.name, expected_named_ids
                        )
                    });
                let actual_ids: Vec<u32> = named_group.cards.iter().map(|c| c.id).collect();
                assert_eq!(
                    actual_ids, expected_named_ids,
                    "Card {} ({}) 'Specifically Named Cards' mismatch",
                    card.id, card.name
                );
            }
        };

        for card in representative_cards(index) {
            check_card_invariants(card, index);
        }

        let full_index = index;
        {
            // Defect 1: `name becomes "X"` classified as EntitySpan::Card and indexed in mentions_index
            for (card_id, target_id) in [
                (26439287, 70095154), // Proto-Cyber Dragon -> Cyber Dragon
                (69884162, 89943723), // Elemental HERO Neos Alius -> Elemental HERO Neos
                (6172122, 74677422),  // Red-Eyes Fusion -> Red-Eyes Black Dragon
            ] {
                if let Some(c) = full_index.get_card(card_id) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    assert_eq!(drawer[0].label, "Specifically Named Cards");
                    assert!(
                        drawer[0].cards.iter().any(|m| m.id == target_id),
                        "Card {} ({}) must include {} in Specifically Named Cards",
                        c.id,
                        c.name,
                        target_id
                    );
                }
            }

            // Defect 2: Disjoined Specifically Named Card + counted archetype (`1 "X" or 1 "Y" <Cat>`)
            // and intervening Level/Race modifiers (`"Power Tool Dragon" or Level 4 or higher Machine-Type "Morphtronic" monster`)
            if let Some(albion) = full_index.get_card(25451383) {
                let doc = compile_card(albion, Some(full_index));
                let reqs = build_resolved_requirements(albion, &doc, full_index);
                let drawer = expand_requirements_for_drawer(albion.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|r| format_friendly_group_title(&r.label))
                    .collect();
                assert_eq!(drawer[0].label, "Specifically Named Cards");
                assert_eq!(drawer[0].cards[0].id, 68468459); // Fallen of Albaz
                assert!(
                    !titles.iter().any(|t| t.contains("Fallen of Albaz")),
                    "Albion must not fabricate a 'Fallen of Albaz' archetype group, got {titles:?}"
                );
                assert!(titles.contains(&"\"Branded\" Spells/Traps".to_string()));
            }
            if let Some(rockey) = full_index.get_card(20424878) {
                let doc = compile_card(rockey, Some(full_index));
                let reqs = build_resolved_requirements(rockey, &doc, full_index);
                let drawer = expand_requirements_for_drawer(rockey.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|r| format_friendly_group_title(&r.label))
                    .collect();
                assert_eq!(drawer[0].label, "Specifically Named Cards");
                assert_eq!(drawer[0].cards[0].id, 60884672); // Great Sand Sea - Gold Golgonda
                assert!(
                    !titles
                        .iter()
                        .any(|t| t.contains("Great Sand Sea - Gold Golgonda")),
                    "Springans Rockey must not fabricate a 'Great Sand Sea - Gold Golgonda' archetype group, got {titles:?}"
                );
            }
            if let Some(double_tool) = full_index.get_card(63730624) {
                let doc = compile_card(double_tool, Some(full_index));
                let reqs = build_resolved_requirements(double_tool, &doc, full_index);
                let drawer =
                    expand_requirements_for_drawer(double_tool.id, &reqs, None, full_index);
                assert_eq!(drawer[0].label, "Specifically Named Cards");
                assert_eq!(drawer[0].cards[0].id, 2403771); // Power Tool Dragon
                let morph_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Level 4 or higher Machine \"Morphtronic\" Monsters"
                    })
                    .expect("Double Tool C&D Morphtronic group");
                assert!(
                    morph_group.cards.iter().all(|c| c.level >= 4),
                    "Double Tool C&D Morphtronic group must only include Level 4 or higher Machine monsters"
                );
            }

            // Defect 3: Category-scoped `MentionsCard` for `"Adventurer Token"` (`3285552`)
            for card_id in [39568067, 30680659] {
                if let Some(c) = full_index.get_card(card_id) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    for g in &drawer {
                        if query_has_mentions_card(&g.query) {
                            assert!(
                                !g.cards.is_empty(),
                                "Card {} ({}) MentionsCard group '{}' must not be empty",
                                c.id,
                                c.name,
                                g.label
                            );
                        }
                    }
                }
            }

            // Defect 4: Non-self `EntitySpan::Card` inside `RestrictionBlock` (Blue-Eyes Jet Dragon `30576089`, Blue-Eyes Abyss Dragon `64202399`)
            for card_id in [30576089, 64202399] {
                if let Some(c) = full_index.get_card(card_id) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    assert_eq!(drawer[0].label, "Specifically Named Cards");
                    assert!(
                        drawer[0].cards.iter().any(|m| m.id == 89631139),
                        "Card {} ({}) must include Blue-Eyes White Dragon (89631139) in Specifically Named Cards",
                        c.id,
                        c.name
                    );
                }
            }

            // Defect 5: Wightbaking (`6128460`), Traptrix Myrmeleo (`91812341`), Keeper of Dragon Magic (`48048590`)
            if let Some(wightbaking) = full_index.get_card(6128460) {
                let doc = compile_card(wightbaking, Some(full_index));
                let reqs = build_resolved_requirements(wightbaking, &doc, full_index);
                let drawer =
                    expand_requirements_for_drawer(wightbaking.id, &reqs, None, full_index);
                let skull_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Monsters that mention \"Skull Servant\""
                    })
                    .expect("Wightbaking Monsters that mention \"Skull Servant\" group");
                assert!(
                    !skull_group.cards.iter().any(|c| c.id == 6128460),
                    "Wightbaking must exclude itself via `except \"Wightbaking\"`"
                );
                assert!(
                    skull_group.cards.iter().any(|c| c.id == 57473560)
                        && skull_group.cards.iter().any(|c| c.id == 40991587)
                        && skull_group.cards.iter().any(|c| c.id == 90243945),
                    "Wightbaking must include Wightprince (57473560), The Lady in Wight (40991587), and Wightprincess (90243945) whose names become \"Skull Servant\""
                );
            }
            if let Some(myrmeleo) = full_index.get_card(91812341) {
                let doc = compile_card(myrmeleo, Some(full_index));
                let reqs = build_resolved_requirements(myrmeleo, &doc, full_index);
                let drawer = expand_requirements_for_drawer(myrmeleo.id, &reqs, None, full_index);
                let hole_group = drawer
                    .iter()
                    .find(|g| format_friendly_group_title(&g.label) == "\"Hole\" Normal Traps")
                    .expect("Traptrix Myrmeleo \"Hole\" Normal Traps group");
                assert!(
                    hole_group.cards.iter().all(|c| {
                        let ct =
                            ygo_psct_core::types::CardType::from_bits_truncate(c.card_type_bits);
                        ct.is_trap()
                            && !ct.intersects(
                                ygo_psct_core::types::CardType::CONTINUOUS
                                    | ygo_psct_core::types::CardType::COUNTER,
                            )
                    }),
                    "Traptrix Myrmeleo \"Hole\" Normal Traps must exclude Counter/Continuous Traps"
                );
            }
            if let Some(keeper) = full_index.get_card(48048590) {
                let doc = compile_card(keeper, Some(full_index));
                let reqs = build_resolved_requirements(keeper, &doc, full_index);
                let drawer = expand_requirements_for_drawer(keeper.id, &reqs, None, full_index);
                let poly_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label) == "\"Polymerization\" Normal Spells"
                    })
                    .expect("Keeper of Dragon Magic \"Polymerization\" Normal Spells group");
                assert!(
                    poly_group.cards.iter().all(|c| {
                        let ct = ygo_psct_core::types::CardType::from_bits_truncate(c.card_type_bits);
                        ct.is_spell()
                            && !ct.intersects(
                                ygo_psct_core::types::CardType::QUICKPLAY
                                    | ygo_psct_core::types::CardType::CONTINUOUS
                                    | ygo_psct_core::types::CardType::EQUIP
                                    | ygo_psct_core::types::CardType::FIELD
                                    | ygo_psct_core::types::CardType::RITUAL,
                            )
                    }),
                    "Keeper of Dragon Magic \"Polymerization\" Normal Spells must only include Normal Spells"
                );
            }

            for card in full_index.cards().iter().take(5) {
                check_card_invariants(card, full_index);
            }

            let corpus_checks: &[fn(&CardIndex)] = &[
                verify_corpus_selectable_entities_open_related_cards,
                crate::components::requirement_drawer::tests::verify_full_corpus_related_cards_and_archetype_submenus,
                verify_related_groups_defects_6_through_10_and_search_filters,
                verify_related_groups_defects_11_through_16,
                verify_related_groups_round_2_defects,
                verify_related_groups_round_3_defects,
                verify_related_groups_rounds_4_through_6_defects,
                verify_related_groups_rounds_7_and_8_defects,
                verify_related_groups_rounds_9_and_10_defects,
                verify_filter_panel_capabilities_and_facets,
                verify_main_deck_vs_extra_deck_related_groups_pills_sandbox_and_filter_panel,
            ];
            std::thread::scope(|s| {
                for &check in corpus_checks {
                    s.spawn(move || check(full_index));
                }
            });
        }
    }

    fn verify_related_groups_defects_6_through_10_and_search_filters(full_index: &CardIndex) {
        {
            // Defect 6: Real `* Counter` cards (e.g. Assault Counter `76407432` on Assault Lich `86098176`)
            // and suppression of 0-card Token/Counter groups
            if let Some(lich) = full_index.get_card(86098176) {
                let doc = compile_card(lich, Some(full_index));
                let reqs = build_resolved_requirements(lich, &doc, full_index);
                let drawer = expand_requirements_for_drawer(lich.id, &reqs, None, full_index);
                assert_eq!(drawer[0].label, "Specifically Named Cards");
                let named_ids: Vec<u32> = drawer[0].cards.iter().map(|c| c.id).collect();
                assert_eq!(named_ids, vec![80280737, 40012727, 76407432]);
                assert!(drawer.iter().all(|g| !g.cards.is_empty()));
            }
            for cid in [27548199, 81767888, 44052074, 44586426] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    assert!(
                        drawer.iter().all(|g| !g.cards.is_empty()),
                        "Card {} ({}) must not render empty Token/Counter groups",
                        c.id,
                        c.name
                    );
                }
            }

            // Defect 7: `in its text` known cards, parenthesized MentionsCard, determiners, and anaphoric tails
            if let Some(smsd) = full_index.get_card(40939228) {
                let doc = compile_card(smsd, Some(full_index));
                let reqs = build_resolved_requirements(smsd, &doc, full_index);
                let drawer = expand_requirements_for_drawer(smsd.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(titles
                    .contains(&"Synchro Monsters that mention \"Stardust Dragon\"".to_string()));
                assert!(!titles.contains(&"\"Stardust Dragon\" Cards".to_string()));
            }
            if let Some(btd) = full_index.get_card(4008212) {
                let doc = compile_card(btd, Some(full_index));
                let reqs = build_resolved_requirements(btd, &doc, full_index);
                let drawer = expand_requirements_for_drawer(btd.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert_eq!(drawer[0].label, "Specifically Named Cards");
                assert_eq!(drawer[0].cards[0].id, 76263644); // Destiny End Dragoon
                assert!(titles
                    .contains(&"Spells/Traps that mention \"Destiny End Dragoon\"".to_string()));
                assert!(!titles.contains(&"\"Destiny End Dragoon\" Cards".to_string()));
            }
            for (cid, expected_title) in [
                (
                    13708888,
                    "Fusion Monsters that mention \"Elemental HERO Neos\"",
                ),
                (43834302, "Monsters that mention \"Junk Warrior\""),
                (43834302, "Monsters that mention \"Stardust Dragon\""),
                (16449363, "Monsters that mention \"Junk Warrior\""),
                (92650749, "Monsters that mention \"Yubel\""),
                (54092240, "Cards that mention \"Adventurer Token\""),
                (54092240, "Spells that mention \"Adventurer Token\""),
                (
                    81945678,
                    "Spells that mention \"Queen's Knight\", \"King's Knight\", and \"Jack's Knight\"",
                ),
                (
                    58415502,
                    "Monsters that mention \"Queen's Knight\", \"King's Knight\", and \"Jack's Knight\"",
                ),
                (18711696, "Cards that mention \"Junk Warrior\""),
                (18711696, "Cards that mention \"Assault Mode Activate\""),
                (26387390, "Monsters that mention \"Junk Warrior\""),
                (26387390, "Monsters that mention \"Stardust Dragon\""),
                (22283204, "Fusion Monsters that mention \"Dark Magician\""),
                (
                    22283204,
                    "Fusion Monsters that mention \"Dark Magician Girl\"",
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.iter().any(|t| t == expected_title),
                        "Card {} ({}) missing expected group '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }

            // Defect 8: Exact card ID resolution for alias cards (`A Legendary Ocean`, `Neo-Spacian Marine Dolphin`, `Angry Burger`, `Crimson Blade Dragon`, `Cyber Harpie Lady`)
            for (cid, expected_named_id) in [
                (43797906, 295517),   // Warrior of Atlantis -> A Legendary Ocean (295517)
                (5128859, 78734254), // Elemental HERO Marine Neos -> Neo-Spacian Marine Dolphin (78734254)
                (28306253, 30243636), // Angry Burger -> Hungry Burger (30243636)
                (295517, 22702055),  // A Legendary Ocean -> Umi (22702055)
                (3294539, 80321197), // Crimson Blade Dragon -> Crimson Blader (80321197)
                (80316585, 76812113), // Cyber Harpie Lady -> Harpie Lady (76812113)
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    assert_eq!(drawer[0].label, "Specifically Named Cards");
                    assert!(
                        drawer[0].cards.iter().any(|m| m.id == expected_named_id),
                        "Card {} ({}) Specifically Named Cards must contain {}, got {:?}",
                        c.id,
                        c.name,
                        expected_named_id,
                        drawer[0]
                            .cards
                            .iter()
                            .map(|m| (m.id, &m.name))
                            .collect::<Vec<_>>()
                    );
                }
            }

            // Defect 9: Clicking inline archetype pill preserves constrained clause query, and disjunctive `CardQuery::Or` groups have accurate combined titles
            for (cid, arch_name, expected_count) in [
                (63730624, "Morphtronic", 6usize),
                (20424878, "Springans", 9usize),
                (54374642, "@Ignister", 4usize),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let arch_ann = doc
                        .all_entities()
                        .into_iter()
                        .find(|ann| matches!(&ann.entity, ygo_psct_core::types::EntitySpan::Archetype { name, .. } if name == arch_name))
                        .expect("archetype entity on card");
                    let active_q = active_query_for_entity(&arch_ann.entity).expect("active query");
                    let expanded =
                        expand_requirements_for_drawer(c.id, &reqs, Some(&active_q), full_index);
                    assert_eq!(
                        expanded[0].cards.len(),
                        expected_count,
                        "Clicking '{}' pill on {} ({}) must preserve constrained count {}",
                        arch_name,
                        c.name,
                        c.id,
                        expected_count
                    );
                }
            }
            for (cid, combined_title, pure_title) in [
                (
                    68199168,
                    "\"Generaider\" or Spellcaster Monsters",
                    "\"Generaider\" Monsters",
                ),
                (
                    98715423,
                    "\"Gravekeeper's\" or EARTH Fairy Monsters",
                    "\"Gravekeeper's\" Monsters",
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&combined_title.to_string())
                            && !titles.contains(&pure_title.to_string()),
                        "Card {} ({}) must contain '{}' and NOT redundant '{}', got {titles:?}",
                        c.id,
                        c.name,
                        combined_title,
                        pure_title
                    );
                }
            }

            // Defect 10: Card specifications in PSCT card text (Rokket Loader, Blue-Eyes Abyss Dragon,
            // Return of the Dragon Lords, Baronne de Fleur, Joker's Wild, Swordsoul of Mo Ye,
            // Magician's Rod, Big Welcome Labrynth) always appear in the Related Cards section
            for (cid, expected_title) in [
                (25554552, "Level 7 DARK Dragon Monsters"),
                (7084129, "Spellcaster Monsters"),
                (92714517, "Fiend Monsters"),
                (92714517, "Level 8 or higher Fiend Monsters"),
                (84815190, "Level 9 or lower Monsters"),
                (64202399, "Level 8 or higher Dragon Monsters"),
                (6853254, "Level 7/8 Dragon Monsters"),
                (6853254, "Dragon Monsters"),
                (20001443, "Wyrm Monsters"),
                (81945678, "LIGHT Warrior Monsters"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_title.to_string()),
                        "Card {} ({}) must include card-text specification group '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }

            // Verify Rokket Loader (25554552) resolves Level 7 DARK Dragon monsters
            if let Some(rokket_loader) = full_index.get_card(25554552) {
                let doc = compile_card(rokket_loader, Some(full_index));
                let reqs = build_resolved_requirements(rokket_loader, &doc, full_index);
                let drawer =
                    expand_requirements_for_drawer(rokket_loader.id, &reqs, None, full_index);
                let lv7_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label) == "Level 7 DARK Dragon Monsters"
                    })
                    .expect("Rokket Loader must have 'Level 7 DARK Dragon Monsters' group");
                assert!(
                    lv7_group.cards.len() >= 20,
                    "Rokket Loader Level 7 DARK Dragon Monsters must resolve all matching corpus cards, got {}",
                    lv7_group.cards.len()
                );
                assert!(
                    lv7_group.cards.iter().all(|c| {
                        let ct = CardType::from_bits_truncate(c.card_type_bits);
                        ct.is_monster()
                            && !ct.intersects(CardType::XYZ | CardType::LINK)
                            && c.level == 7
                            && (c.attribute_bits & Attribute::DARK.bits()) != 0
                            && (c.race_bits & Race::DRAGON.bits()) != 0
                    }),
                    "Every card in Rokket Loader's 'Level 7 DARK Dragon Monsters' group must be a Level 7 DARK Dragon monster"
                );
                // Known Level 7 DARK Dragon monsters must be included (e.g. Red-Eyes Black Dragon, Odd-Eyes Pendulum Dragon, Absorouter Dragon)
                let ids: Vec<u32> = lv7_group.cards.iter().map(|c| c.id).collect();
                assert!(
                    ids.contains(&74677422),
                    "Must include Red-Eyes Black Dragon"
                );
                assert!(
                    ids.contains(&16178681),
                    "Must include Odd-Eyes Pendulum Dragon"
                );
                assert!(ids.contains(&67748760), "Must include Absorouter Dragon");
            }

            // Verify Astrograph Sorcerer (76794549) resolves both exact quoted Dimension Dragon archetypes
            // AND the full Subtype + Race monster sets against cards-index.bin
            if let Some(astro) = full_index.get_card(76794549) {
                let doc = compile_card(astro, Some(full_index));
                let reqs = build_resolved_requirements(astro, &doc, full_index);
                let drawer = expand_requirements_for_drawer(astro.id, &reqs, None, full_index);
                for (expected_title, min_count, parity_filter) in [
                    ("\"Pendulum Dragon\" Monsters", 7usize, None),
                    ("\"Xyz Dragon\" Monsters", 6usize, None),
                    ("\"Synchro Dragon\" Monsters", 6usize, None),
                    ("\"Fusion Dragon\" Monsters", 5usize, None),
                    (
                        "Pendulum + Dragon Monsters",
                        48usize,
                        Some((CardType::PENDULUM, Race::DRAGON)),
                    ),
                    (
                        "Xyz + Dragon Monsters",
                        73usize,
                        Some((CardType::XYZ, Race::DRAGON)),
                    ),
                    (
                        "Synchro + Dragon Monsters",
                        123usize,
                        Some((CardType::SYNCHRO, Race::DRAGON)),
                    ),
                    (
                        "Fusion + Dragon Monsters",
                        86usize,
                        Some((CardType::FUSION, Race::DRAGON)),
                    ),
                ] {
                    let group = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == expected_title)
                        .unwrap_or_else(|| {
                            panic!(
                                "Astrograph Sorcerer missing group '{}' in full corpus drawer",
                                expected_title
                            )
                        });
                    assert!(
                        group.cards.len() >= min_count,
                        "Astrograph Sorcerer group '{}' count regressed: {} < {}",
                        expected_title,
                        group.cards.len(),
                        min_count
                    );
                    if let Some((ct_mask, race_mask)) = parity_filter {
                        let f = CardSearchFilter {
                            card_type_mask: ct_mask,
                            race_mask,
                            ..Default::default()
                        };
                        let (expected_live_count, _) = full_index.filter_cards("", &f, 500);
                        assert_eq!(
                            group.cards.len(),
                            expected_live_count,
                            "Astrograph Sorcerer group '{}' must match live CardSearchFilter count",
                            expected_title
                        );
                    }
                }
            }

            // Verify CardSearchFilter across all 26 Races, all 7 Attributes, Subtypes, Level/Rank/Link, and Archetype
            {
                for (ct_mask, min_count, label) in [
                    (CardType::XYZ, 73usize, "Xyz Dragon"),
                    (CardType::SYNCHRO, 123usize, "Synchro Dragon"),
                    (CardType::FUSION, 86usize, "Fusion Dragon"),
                    (CardType::PENDULUM, 48usize, "Pendulum Dragon"),
                ] {
                    let f = CardSearchFilter {
                        card_type_mask: ct_mask,
                        race_mask: Race::DRAGON,
                        ..Default::default()
                    };
                    let (count, _) = full_index.filter_cards("", &f, 500);
                    assert!(
                        count >= min_count,
                        "{label} filter count regressed: {count} < {min_count}"
                    );
                }

                let arch_xyz_dragon_filter = CardSearchFilter {
                    archetype: Some("Xyz Dragon".to_string()),
                    ..Default::default()
                };
                let (arch_xyz_dragon_count, _) =
                    full_index.filter_cards("", &arch_xyz_dragon_filter, 100);
                assert!(
                    arch_xyz_dragon_count >= 16,
                    "Xyz Dragon archetype filter count regressed: {arch_xyz_dragon_count} < 16"
                );
                let mech_xyz_dragons = full_index.evaluate_query(&CardQuery::Archetype {
                    name: "Xyz Dragon".to_string(),
                    setcode: Some(0x2073),
                });
                assert!(
                    mech_xyz_dragons.len() >= 6,
                    "Xyz Dragon setcode 0x2073 count regressed: {} < 6",
                    mech_xyz_dragons.len()
                );
                assert!(
                    arch_xyz_dragon_count > mech_xyz_dragons.len(),
                    "Broad Xyz Dragon archetype filter must include support beyond 0x2073 setcode"
                );

                for &(race, label) in Race::ALL_RACES {
                    let f = CardSearchFilter {
                        race_mask: race,
                        ..Default::default()
                    };
                    assert!(
                        full_index
                            .cards()
                            .iter()
                            .any(|c| f.matches_card(c, full_index)),
                        "Race filter '{}' ({:?}) must match at least 1 card in 14k corpus",
                        label,
                        race
                    );
                }

                for &(attr, label) in Attribute::ALL_ATTRIBUTES {
                    let f = CardSearchFilter {
                        attribute_mask: attr,
                        ..Default::default()
                    };
                    assert!(
                        full_index
                            .cards()
                            .iter()
                            .any(|c| f.matches_card(c, full_index)),
                        "Attribute filter '{}' ({:?}) must match at least 1 card in 14k corpus",
                        label,
                        attr
                    );
                }
            }
        }
    }

    fn verify_related_groups_defects_11_through_16(full_index: &CardIndex) {
        {
            // Defect 11: Tesea (`except a Normal Spell`), Royal Straight (`all of`), Scrap Synchron (`"Warrior" Synchro Monsters`)
            if let Some(tesea) = full_index.get_card(54092240) {
                let doc = compile_card(tesea, Some(full_index));
                let reqs = build_resolved_requirements(tesea, &doc, full_index);
                let drawer = expand_requirements_for_drawer(tesea.id, &reqs, None, full_index);
                let spell_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Spells that mention \"Adventurer Token\""
                    })
                    .expect("Tesea Spells that mention Adventurer Token group");
                assert!(
                    !spell_group.cards.iter().any(|c| c.id == 3285551),
                    "Celestial Apparatus Tesea must exclude Rite of Aramesir (3285551, Normal Spell)"
                );
            }
            if let Some(royal) = full_index.get_card(58415502) {
                let doc = compile_card(royal, Some(full_index));
                let reqs = build_resolved_requirements(royal, &doc, full_index);
                let drawer = expand_requirements_for_drawer(royal.id, &reqs, None, full_index);
                let qk_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Monsters that mention \"Queen's Knight\", \"King's Knight\", and \"Jack's Knight\""
                    })
                    .expect("Royal Straight Monsters that mention Queen's Knight, King's Knight, and Jack's Knight group");
                assert!(
                    !qk_group.cards.iter().any(|c| c.id == 64788463),
                    "Royal Straight must exclude King's Knight (64788463) because it does not mention all 3 cards"
                );
            }
            if let Some(scrap) = full_index.get_card(16449363) {
                let doc = compile_card(scrap, Some(full_index));
                let reqs = build_resolved_requirements(scrap, &doc, full_index);
                let drawer = expand_requirements_for_drawer(scrap.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(
                    titles.contains(&"\"Warrior\" Synchro Monsters".to_string())
                        && !titles.contains(&"\"Warrior\" Monsters".to_string()),
                    "Scrap Synchron must emit '\"Warrior\" Synchro Monsters' instead of '\"Warrior\" Monsters', got {titles:?}"
                );
            }

            // Defect 12: Negative reminder `(You do not use "Polymerization".)` and `except "<CardName>"` exclusions
            for cid in [
                1561110, 15291624, 41685633, 2129638, 27346636, 3779662, 12678870, 15661378,
                11502550, 40080312, 43378048,
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    if let Some(named_g) = drawer
                        .iter()
                        .find(|g| g.label == "Specifically Named Cards")
                    {
                        assert!(
                            !named_g.cards.iter().any(|m| m.id == 24094653),
                            "Contact Fusion {} ({}) must not list Polymerization (24094653) in Specifically Named Cards",
                            c.id,
                            c.name
                        );
                    }
                    assert!(
                        !full_index.card_mentions(c.id, 24094653),
                        "Contact Fusion {} ({}) must not be indexed as mentioning Polymerization",
                        c.id,
                        c.name
                    );
                }
            }
            for (cid, excluded_id) in [
                (20663556, 68638985), // Substitoad -> Slime Toad (Frog the Jam)
                (23408872, 68638985), // Tradetoad -> Slime Toad
                (34351849, 68638985), // Froggy Forcefield -> Slime Toad
                (81278754, 68638985), // Flip Flop Frog -> Slime Toad
                (56052205, 68638985), // Unifrog -> Slime Toad
                (15839054, 87880531), // Synchro Fusionist -> Diffusion Wave-Motion
                (43698897, 87880531), // Frightfur Factory -> Diffusion Wave-Motion
                (12152769, 41142615), // Scrounging Goblin -> Goblin Fan
                (12755462, 5052212),  // Goblin Pothole Squad -> Darkfall (Dark Trap Hole)
                (52382379, 70155677), // Nemleria Dream Devourer - Reveil -> Dreaming Nemleria
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    if let Some(named_g) = drawer
                        .iter()
                        .find(|g| g.label == "Specifically Named Cards")
                    {
                        assert!(
                            !named_g.cards.iter().any(|m| m.id == excluded_id),
                            "Card {} ({}) must not include excluded card {} in Specifically Named Cards",
                            c.id,
                            c.name,
                            excluded_id
                        );
                    }
                    assert!(
                        !full_index.card_mentions(c.id, excluded_id),
                        "Card {} ({}) must not be indexed as mentioning excluded card {}",
                        c.id,
                        c.name,
                        excluded_id
                    );
                }
            }

            // Defect 13: Compound archetype labels (Kozmo Soartroopers `1274455`, Performapal Sky Pupil `122520`, Kageki `2511717`)
            if let Some(soartroopers) = full_index.get_card(1274455) {
                let doc = compile_card(soartroopers, Some(full_index));
                let reqs = build_resolved_requirements(soartroopers, &doc, full_index);
                let drawer =
                    expand_requirements_for_drawer(soartroopers.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(
                    titles.contains(&"Level 4 or higher \"Kozmo\" Monsters".to_string())
                        && titles.contains(&"Psychic \"Kozmo\" Monsters".to_string()),
                    "Kozmo Soartroopers must display both 'Level 4 or higher \"Kozmo\" Monsters' and 'Psychic \"Kozmo\" Monsters', got {titles:?}"
                );
            }
            for (cid, expected_constrained, expected_unconstrained) in [
                (
                    122520,
                    "Level 5 or higher \"Performapal\" Monsters",
                    "\"Performapal\" Monsters",
                ),
                (
                    2511717,
                    "Level 4 or lower \"Six Samurai\" Monsters",
                    "\"Six Samurai\" Monsters",
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_constrained.to_string())
                            && titles.contains(&expected_unconstrained.to_string()),
                        "Card {} ({}) must contain both '{}' and '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_constrained,
                        expected_unconstrained
                    );
                }
            }

            // Defect 14: Unquoted constrained disjuncts in non-material clauses
            for (cid, expected_title) in [
                (52553471, "Level 10 Monsters"),                // Over Fusion
                (17947697, "Level 1 LIGHT Tuners"),             // Maiden of White
                (14386013, "Level 8 Fiend Monsters"),           // Dark Spirit's Mastery
                (86098176, "Level 4 or lower Zombie Monsters"), // Assault Lich
                (92595825, "Level 4 or lower Plant Monsters"),  // Twilight Rose Black Knight
                (58203736, "WATER Normal Monsters"),            // Sea Stealth II
                (6763530, "Level 8 or higher Fusion Monsters"), // Branded Banishment
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_title.to_string()),
                        "Card {} ({}) must include disjoined group '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }

            // Defect 15: Pre-head Level filters on MentionsCard, Engine Token, Majestic Mirage (`mentioned`), and `except` clauses
            for (cid, expected_title, max_or_min_level, is_le) in [
                (
                    78397661,
                    "Level 4 or lower Monsters that mention \"Fallen of Albaz\"",
                    4u8,
                    true,
                ),
                (
                    4064925,
                    "Level 5 or higher Monsters that mention \"Ancient Gear Golem\"",
                    5u8,
                    false,
                ),
                (
                    2333466,
                    "Level 7 or lower Monsters that mention \"Shining Sarcophagus\"",
                    7u8,
                    true,
                ),
                (
                    6089145,
                    "Level 7 or higher Monsters that mention \"Clear World\"",
                    7u8,
                    false,
                ),
                (
                    22819092,
                    "Level 7 or lower Monsters that mention \"Umi\"",
                    7u8,
                    true,
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let g = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == expected_title)
                        .unwrap_or_else(|| {
                            panic!(
                                "Card {} ({}) missing '{}', got {:?}",
                                c.id,
                                c.name,
                                expected_title,
                                drawer
                                    .iter()
                                    .map(|x| format_friendly_group_title(&x.label))
                                    .collect::<Vec<_>>()
                            )
                        });
                    assert!(!g.cards.is_empty());
                    assert!(g.cards.iter().all(|m| {
                        if is_le {
                            m.level <= max_or_min_level
                        } else {
                            m.level >= max_or_min_level
                        }
                    }));
                }
            }
            for (cid, expected_title) in [
                (44459942, "Monsters that mention \"Engine Token\""),
                (
                    98020526,
                    "Synchro Monsters that mention \"Stardust Dragon\"",
                ),
                (2133971, "Spells/Traps that mention \"Union monster\""),
                (33325951, "Spells/Traps that mention \"Spirit monster\""),
                (72305034, "Spells/Traps that mention \"Gemini monster\""),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let g = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == expected_title)
                        .unwrap_or_else(|| {
                            panic!(
                                "Card {} ({}) missing '{}', got {:?}",
                                c.id,
                                c.name,
                                expected_title,
                                drawer
                                    .iter()
                                    .map(|x| format_friendly_group_title(&x.label))
                                    .collect::<Vec<_>>()
                            )
                        });
                    assert!(!g.cards.is_empty());
                }
            }
            // Supreme King Gate Magician (`14513273`), Scrap Warrior (`42711820`), Tri-Brigade Springans Kitt (`19304410`) self/category exclusions
            if let Some(skgm) = full_index.get_card(14513273) {
                let doc = compile_card(skgm, Some(full_index));
                let reqs = build_resolved_requirements(skgm, &doc, full_index);
                let drawer = expand_requirements_for_drawer(skgm.id, &reqs, None, full_index);
                for g in &drawer {
                    let title = format_friendly_group_title(&g.label);
                    if title == "\"Supreme King Gate\" Pendulum Monsters" {
                        assert!(!g.cards.iter().any(|m| m.id == 14513273));
                    }
                    if title == "Cards that mention \"Supreme King Z-ARC\"" {
                        assert!(g.cards.iter().all(|m| {
                            (m.race_bits & ygo_psct_core::types::Race::SPELLCASTER.bits()) == 0
                        }));
                    }
                }
            }
            if let Some(scrap_w) = full_index.get_card(42711820) {
                let doc = compile_card(scrap_w, Some(full_index));
                let reqs = build_resolved_requirements(scrap_w, &doc, full_index);
                let drawer = expand_requirements_for_drawer(scrap_w.id, &reqs, None, full_index);
                let jw_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Monsters that mention \"Junk Warrior\""
                    })
                    .expect("Scrap Warrior Monsters that mention Junk Warrior");
                assert!(!jw_group.cards.iter().any(|m| m.id == 42711820));
            }
            if let Some(kitt) = full_index.get_card(19304410) {
                let doc = compile_card(kitt, Some(full_index));
                let reqs = build_resolved_requirements(kitt, &doc, full_index);
                let drawer = expand_requirements_for_drawer(kitt.id, &reqs, None, full_index);
                for g in &drawer {
                    if g.label != "Specifically Named Cards" {
                        assert!(
                            !g.cards.iter().any(|m| m.id == 19304410),
                            "Tri-Brigade Springans Kitt group '{}' must exclude itself (19304410)",
                            g.label
                        );
                    }
                }
            }

            // Defect 16: No duplicate 1-card archetype groups on Dark Spirit's Mastery (`14386013`), Sentence of Doom (`40771118`), Drill Bug (`88733579`),
            // no 0-card groups on Fiendsmith's Rextremende (`11464648`) and Gagaga Magician - Gagaga Magic (`12908094`),
            // and accurate `0x3066`/`0xb066` setcode matching on Magnet Bonding (`65514302`)
            for (cid, forbidden_title) in [
                (14386013, "\"Destiny Board\" Cards"),
                (40771118, "\"Destiny Board\" Cards"),
                (88733579, "\"Parasite Paracide\" Cards"),
                (11464648, "\"Fiendsmith\" Equip Spells"),
                (12908094, "\"Dododo\" Xyz Monsters"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        !titles.contains(&forbidden_title.to_string()),
                        "Card {} ({}) must not emit '{}', got {titles:?}",
                        c.id,
                        c.name,
                        forbidden_title
                    );
                    assert!(drawer.iter().all(|g| !g.cards.is_empty()));
                }
            }
            if let Some(magnet_bonding) = full_index.get_card(65514302) {
                let doc = compile_card(magnet_bonding, Some(full_index));
                let reqs = build_resolved_requirements(magnet_bonding, &doc, full_index);
                let drawer =
                    expand_requirements_for_drawer(magnet_bonding.id, &reqs, None, full_index);
                let mw_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Level 4 or lower \"Magnet Warrior\" Monsters"
                    })
                    .expect("Magnet Bonding Level 4 or lower Magnet Warrior Monsters group");
                assert!(
                    mw_group
                        .cards
                        .iter()
                        .all(|m| m.name.to_ascii_lowercase().contains("magnet warrior")),
                    "Magnet Bonding Magnet Warrior group must only include Magnet/Electromagnet Warrior monsters, got {:?}",
                    mw_group.cards.iter().map(|m| &m.name).collect::<Vec<_>>()
                );
            }
            assert!(
                active_query_for_entity(&ygo_psct_core::types::EntitySpan::Token {
                    name: "Sheep Token".to_string()
                })
                .is_none()
            );
            assert!(
                active_query_for_entity(&ygo_psct_core::types::EntitySpan::Counter {
                    name: "Spell Counter".to_string()
                })
                .is_none()
            );
            assert!(
                active_query_for_entity(&ygo_psct_core::types::EntitySpan::Token {
                    name: "Adventurer Token".to_string()
                })
                .is_none()
            );
            assert!(
                active_query_for_entity(&ygo_psct_core::types::EntitySpan::Token {
                    name: "Engine Token".to_string()
                })
                .is_none()
            );
            assert!(
                full_index.cards().len() >= 14_139,
                "Expected full corpus >= 14,139 cards, got {}",
                full_index.cards().len()
            );
        }
    }

    fn verify_related_groups_round_2_defects(full_index: &CardIndex) {
        {
            // Round 2 Defect 1: Eternal Sunshine (`28903523`) must not fabricate a self-mention group from its OPT restriction
            if let Some(es) = full_index.get_card(28903523) {
                let doc = compile_card(es, Some(full_index));
                let reqs = build_resolved_requirements(es, &doc, full_index);
                let drawer = expand_requirements_for_drawer(es.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(
                    titles.contains(&"Monsters that mention \"Ancient Fairy Dragon\"".to_string()),
                    "Eternal Sunshine must include 'Monsters that mention \"Ancient Fairy Dragon\"', got {titles:?}"
                );
                assert!(
                    !titles.iter().any(|t| t.contains("Eternal Sunshine")),
                    "Eternal Sunshine must not fabricate a self-mention group from its OPT restriction, got {titles:?}"
                );
            }

            // Round 2 Defect 2: Junk Signal (`26387390`), Concours de Cuisine (`14283055`), Zefra Pendulums (`20773176`, `21495657`, `22617205`),
            // Summoner of the Sacred Beasts (`22734799`), Magistus Theurgy (`7548747`), and Noh-P.U.N.K. Deer Note (`6609736`)
            if let Some(js) = full_index.get_card(26387390) {
                let doc = compile_card(js, Some(full_index));
                let reqs = build_resolved_requirements(js, &doc, full_index);
                let drawer = expand_requirements_for_drawer(js.id, &reqs, None, full_index);
                let sd_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Monsters that mention \"Stardust Dragon\""
                    })
                    .expect("Junk Signal Monsters that mention Stardust Dragon");
                for synchro_id in [24696097u32, 7841112, 40939228, 30983281] {
                    assert!(
                        sd_group.cards.iter().any(|m| m.id == synchro_id),
                        "Junk Signal 'Monsters that mention \"Stardust Dragon\"' must not exclude Synchro Monster {synchro_id}"
                    );
                }
            }
            for (cid, forbidden_title) in [
                (14283055u32, "\"Patissciel\" Monsters"),
                (20773176, "\"Zefra\" Monsters"),
                (22617205, "\"Zefra\" Monsters"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        !titles.contains(&forbidden_title.to_string()),
                        "Card {} ({}) must not extract negative 'except' archetype '{}', got {titles:?}",
                        c.id,
                        c.name,
                        forbidden_title
                    );
                }
            }
            for (cid, group_title, excluded_level) in [
                (22734799u32, "\"Sacred Beast\" Monsters", 8u8),
                (7548747, "\"Magistus\" Monsters", 4u8),
                (6609736, "\"P.U.N.K.\" Monsters", 5u8),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let grp = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == group_title)
                        .unwrap_or_else(|| panic!("Card {} missing group {}", c.id, group_title));
                    assert!(
                        grp.cards.iter().all(|m| {
                            (m.card_type_bits
                                & (ygo_psct_core::types::CardType::XYZ
                                    | ygo_psct_core::types::CardType::LINK)
                                    .bits())
                                != 0
                                || m.level != excluded_level
                        }),
                        "Card {} ({}) group '{}' must exclude Level {} monsters",
                        c.id,
                        c.name,
                        group_title,
                        excluded_level
                    );
                }
            }

            // Round 2 Defect 3: `non-<SubType>`, `non-<Attribute>`, `non-<Race>`, and `non-Tuner` exclusions
            if let Some(ioc) = full_index.get_card(12266229) {
                let doc = compile_card(ioc, Some(full_index));
                let reqs = build_resolved_requirements(ioc, &doc, full_index);
                let drawer = expand_requirements_for_drawer(ioc.id, &reqs, None, full_index);
                let dm_group = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "non-Ritual Monsters that mention \"Dark Magician\""
                    })
                    .expect("Illusion of Chaos non-Ritual Monsters that mention Dark Magician");
                assert!(
                    dm_group.cards.iter().all(|m| {
                        (m.card_type_bits & ygo_psct_core::types::CardType::RITUAL.bits()) == 0
                    }),
                    "Illusion of Chaos must exclude Ritual Monsters from non-Ritual Monsters that mention Dark Magician"
                );
            }
            for (cid, expected_title, forbidden_type_bits) in [
                (
                    32519092u32,
                    "non-Link \"Tenyi\" Monsters",
                    ygo_psct_core::types::CardType::LINK.bits(),
                ),
                (
                    20515672,
                    "non-Link \"S-Force\" Monsters",
                    ygo_psct_core::types::CardType::LINK.bits(),
                ),
                (
                    23689428,
                    "non-Link \"Infinitrack\" Monsters",
                    ygo_psct_core::types::CardType::LINK.bits(),
                ),
                (
                    298846,
                    "non-Link \"Trickstar\" Monsters",
                    ygo_psct_core::types::CardType::LINK.bits(),
                ),
                (
                    35871958,
                    "non-Link \"Ghostrick\" Monsters",
                    ygo_psct_core::types::CardType::LINK.bits(),
                ),
                (
                    29251488,
                    "non-Pendulum \"Nouvelles\" Cards",
                    ygo_psct_core::types::CardType::PENDULUM.bits(),
                ),
                (
                    19491080,
                    "non-Pendulum \"Clown Crew\" Cards",
                    ygo_psct_core::types::CardType::PENDULUM.bits(),
                ),
                (
                    18514525,
                    "non-Fusion \"Prank-Kids\" Monsters",
                    ygo_psct_core::types::CardType::FUSION.bits(),
                ),
                (
                    44509529,
                    "non-Fusion \"Prank-Kids\" Monsters",
                    ygo_psct_core::types::CardType::FUSION.bits(),
                ),
                (
                    494922,
                    "non-Tuner \"Superheavy Samurai\" Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    2203790,
                    "non-Tuner \"X-Saber\" Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    25148255,
                    "non-Tuner \"Junk\" Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    8310162,
                    "non-Tuner \"Malefic\" Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    8316661,
                    "non-Tuner \"Fabled\" Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    9753964,
                    "non-Tuner DARK Dragon Synchro Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    900787,
                    "non-Tuner Winged Beast Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    2772236,
                    "non-Tuner Thunder Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
                (
                    12018201,
                    "non-Tuner FIRE Monsters",
                    ygo_psct_core::types::CardType::TUNER.bits(),
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let grp = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == expected_title)
                        .unwrap_or_else(|| {
                            let got: Vec<String> = drawer
                                .iter()
                                .map(|g| format_friendly_group_title(&g.label))
                                .collect();
                            panic!(
                                "Card {} ({}) missing '{}', got {got:?}",
                                c.id, c.name, expected_title
                            )
                        });
                    assert!(
                        grp.cards
                            .iter()
                            .all(|m| (m.card_type_bits & forbidden_type_bits) == 0),
                        "Card {} ({}) group '{}' included forbidden card_type bits",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }
            for (cid, expected_title, forbidden_attr_bits) in [
                (
                    8491308u32,
                    "non-WIND \"Sky Striker Ace\" Monsters",
                    ygo_psct_core::types::Attribute::WIND.bits(),
                ),
                (
                    63288573,
                    "non-FIRE \"Sky Striker Ace\" Monsters",
                    ygo_psct_core::types::Attribute::FIRE.bits(),
                ),
                (
                    90673288,
                    "non-WATER \"Sky Striker Ace\" Monsters",
                    ygo_psct_core::types::Attribute::WATER.bits(),
                ),
                (
                    12421694,
                    "non-EARTH \"Sky Striker Ace\" Monsters",
                    ygo_psct_core::types::Attribute::EARTH.bits(),
                ),
                (
                    9069157,
                    "non-WIND \"roid\" Monsters",
                    ygo_psct_core::types::Attribute::WIND.bits(),
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let grp = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == expected_title)
                        .unwrap_or_else(|| {
                            let got: Vec<String> = drawer
                                .iter()
                                .map(|g| format_friendly_group_title(&g.label))
                                .collect();
                            panic!(
                                "Card {} ({}) missing '{}', got {got:?}",
                                c.id, c.name, expected_title
                            )
                        });
                    assert!(
                        grp.cards
                            .iter()
                            .all(|m| (m.attribute_bits & forbidden_attr_bits) == 0),
                        "Card {} ({}) group '{}' included forbidden attribute",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }
            for (cid, expected_title, forbidden_race_bits) in [
                (
                    29302858u32,
                    "non-Warrior \"Vanquish Soul\" Monsters",
                    ygo_psct_core::types::Race::WARRIOR.bits(),
                ),
                (
                    91073013,
                    "non-Dragon \"Vanquish Soul\" Monsters",
                    ygo_psct_core::types::Race::DRAGON.bits(),
                ),
                (
                    23512906,
                    "non-Warrior \"Gold Pride\" Monsters",
                    ygo_psct_core::types::Race::WARRIOR.bits(),
                ),
                (
                    35886170,
                    "non-Warrior \"Gogogo\" Monsters",
                    ygo_psct_core::types::Race::WARRIOR.bits(),
                ),
                (
                    25342956,
                    "non-Rock \"Gem-\" Monsters",
                    ygo_psct_core::types::Race::ROCK.bits(),
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let grp = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == expected_title)
                        .unwrap_or_else(|| {
                            let got: Vec<String> = drawer
                                .iter()
                                .map(|g| format_friendly_group_title(&g.label))
                                .collect();
                            panic!(
                                "Card {} ({}) missing '{}', got {got:?}",
                                c.id, c.name, expected_title
                            )
                        });
                    assert!(
                        grp.cards
                            .iter()
                            .all(|m| (m.race_bits & forbidden_race_bits) == 0),
                        "Card {} ({}) group '{}' included forbidden race",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }

            // Round 2 Defect 4: Accel/Double-Tuning Synchros, `Level/Rank/Link 2`, and `original ATK/DEF` materials
            for (cid, expected_title) in [
                (50954680u32, "non-Tuner Synchro Monsters"),
                (21123811, "Tuner Synchro Monsters"),
                (21123811, "non-Tuner Synchro Monsters"),
                (37442336, "Tuner Synchro Monsters"),
                (37442336, "non-Tuner Synchro Monsters"),
                (2743001, "Tuner Synchro Monsters"),
                (2743001, "non-Tuner Synchro Monsters"),
                (35952884, "Tuner Synchro Monsters"),
                (24696097, "Tuner Synchro Monsters"),
                (26268488, "Tuner Synchro Monsters"),
                (30698243, "non-Tuner Synchro Monsters"),
                (51447164, "Tuner Synchro Monsters"),
                (97836203, "Tuner Synchro Monsters"),
                (18239909, "non-Tuner Pendulum Monsters"),
                (27381364, "Level/Rank/Link 2 Monsters"),
                (72329844, "Level/Rank/Link 2 Monsters"),
                (41739381, "non-Link Machine Monsters with 1000 or less ATK"),
                (3149401, "Monsters with 2500 ATK and 2500 DEF"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_title.to_string()),
                        "Card {} ({}) missing '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }
        }
    }

    fn verify_related_groups_round_3_defects(full_index: &CardIndex) {
        {
            // Round 3 Defect 1: `LevelKind` enforcement (`Level` excludes Xyz & Link)
            for (cid, group_title) in [
                (84013237u32, "Level 4 Monsters"),
                (15808381, "Level 4 or lower \"@Ignister\" Monsters"),
                (4729591, "Level 4 or lower \"Appliancer\" Monsters"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let grp = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == group_title)
                        .unwrap_or_else(|| panic!("Card {} missing {}", c.id, group_title));
                    assert!(
                        grp.cards.iter().all(|m| {
                            (m.card_type_bits
                                & (ygo_psct_core::types::CardType::XYZ
                                    | ygo_psct_core::types::CardType::LINK)
                                    .bits())
                                == 0
                        }),
                        "Card {} ({}) Level group '{}' must exclude Xyz and Link monsters",
                        c.id,
                        c.name,
                        group_title
                    );
                }
            }
            let lv4_preset = crate::app::RequirementPresetKey::Lv4DarkSpellcaster.to_active_query();
            let lv4_matches = full_index.evaluate_query(&lv4_preset.query);
            assert!(
                lv4_matches.iter().all(|c| {
                    !c.card_type.intersects(
                        ygo_psct_core::types::CardType::XYZ | ygo_psct_core::types::CardType::LINK,
                    )
                }),
                "Lv<=4 DARK Spellcaster preset must exclude Xyz and Link monsters"
            );

            // Round 3 Defect 2: Setcode-backed Archetype matching without substring pollution and pruned 0x00a2 Magician
            assert_eq!(
                full_index.lookup_all_archetype_setcodes("Magician"),
                &[0x0098]
            );
            if let Some(brave_neos) = full_index.get_card(64655485) {
                let doc = compile_card(brave_neos, Some(full_index));
                let reqs = build_resolved_requirements(brave_neos, &doc, full_index);
                let drawer = expand_requirements_for_drawer(brave_neos.id, &reqs, None, full_index);
                let hero_grp = drawer
                    .iter()
                    .find(|g| format_friendly_group_title(&g.label) == "\"HERO\" Monsters")
                    .expect("Brave Neos HERO Monsters group");
                for non_hero in [
                    "Subterror Behemoth Phospheroglacier",
                    "Spherous Lady",
                    "Hero Kid",
                    "Oscillo Hero",
                ] {
                    assert!(
                        !hero_grp.cards.iter().any(|m| m.name == non_hero),
                        "HERO Monsters must not include substring false-positive '{non_hero}'"
                    );
                }
            }
            if let Some(dharma) = full_index.get_card(88757791) {
                let doc = compile_card(dharma, Some(full_index));
                let reqs = build_resolved_requirements(dharma, &doc, full_index);
                let drawer = expand_requirements_for_drawer(dharma.id, &reqs, None, full_index);
                let mag_grp = drawer
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label) == "\"Magician\" Pendulum Monsters"
                    })
                    .expect("Dharma-Eye Magician Pendulum Monsters group");
                assert!(
                    mag_grp.cards.iter().all(|m| {
                        (m.card_type_bits & ygo_psct_core::types::CardType::PENDULUM.bits()) != 0
                    }),
                    "Dharma-Eye Magician group must only contain Pendulum Monsters"
                );
                assert!(
                    !mag_grp.cards.iter().any(|m| m.name == "Dark Magician"),
                    "Dharma-Eye Magician must not match Dark Magician"
                );
            }

            // Round 3 Defect 4: Arsenal Summoner, Darklord Gulgolet, Therion Charge, Road Synchron, Clay Guardian, RestrictionBlock archetypes, self-exclusion upgrade
            if let Some(arsenal) = full_index.get_card(85489096) {
                let doc = compile_card(arsenal, Some(full_index));
                let reqs = build_resolved_requirements(arsenal, &doc, full_index);
                let drawer = expand_requirements_for_drawer(arsenal.id, &reqs, None, full_index);
                assert!(
                    !drawer.iter().any(|g| g.label == "Specifically Named Cards"),
                    "Arsenal Summoner must not leak excluded cards into Specifically Named Cards"
                );
            }
            if let Some(gulgolet) = full_index.get_card(84031359) {
                let doc = compile_card(gulgolet, Some(full_index));
                let reqs = build_resolved_requirements(gulgolet, &doc, full_index);
                let drawer = expand_requirements_for_drawer(gulgolet.id, &reqs, None, full_index);
                assert!(
                    drawer.iter().any(|g| {
                        format_friendly_group_title(&g.label) == "\"Forbidden\" Quick-Play Spells"
                    }),
                    "Darklord Gulgolet must include '\"Forbidden\" Quick-Play Spells'"
                );
            }
            for (cid, expected_named_name) in [
                (57285770u32, "Endless Engine Argyro System"),
                (71971554, "Road Warrior"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let named = drawer
                        .iter()
                        .find(|g| g.label == "Specifically Named Cards")
                        .unwrap_or_else(|| {
                            panic!(
                                "Card {} ({}) missing Specifically Named Cards",
                                c.id, c.name
                            )
                        });
                    assert!(
                        named.cards.iter().any(|m| m.name == expected_named_name),
                        "Card {} ({}) must include '{}' in Specifically Named Cards, got {:?}",
                        c.id,
                        c.name,
                        expected_named_name,
                        named.cards.iter().map(|m| &m.name).collect::<Vec<_>>()
                    );
                }
            }
            if let Some(clay) = full_index.get_card(8593259) {
                let doc = compile_card(clay, Some(full_index));
                let reqs = build_resolved_requirements(clay, &doc, full_index);
                assert!(
                    !reqs.iter().any(|g| g.label.contains("Guardian")),
                    "Elemental HERO Clay Guardian ('not treated as a \"Guardian\" card') must not emit Guardian group"
                );
            }
            for (cid, expected_arch_sub) in [
                (18517177u32, "\"Koa'ki Meiru\""),
                (59069885, "\"Tistina\""),
                (44026393, "\"Mecha Phantom Beast\""),
                (42141493, "\"Mulcharmy\""),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    assert!(
                        drawer
                            .iter()
                            .any(|g| format_friendly_group_title(&g.label)
                                .contains(expected_arch_sub)),
                        "Card {} ({}) must include archetype group containing {}",
                        c.id,
                        c.name,
                        expected_arch_sub
                    );
                }
            }
            for (cid, group_title) in [
                (40140448u32, "\"Ancient Warriors\" Monsters"),
                (31102447, "\"Amazoness\" Monsters"),
                (51391183, "\"Abyss Actor\" Cards"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let g = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == group_title)
                        .unwrap_or_else(|| panic!("Card {} missing {}", c.id, group_title));
                    assert!(
                        !g.cards.iter().any(|m| m.id == cid),
                        "Card {} ({}) group '{}' must exclude itself",
                        c.id,
                        c.name,
                        g.label
                    );
                }
            }

            // Round 3 Defect 5: Gemini / Spirit / Union / Flip / Toon categories and Vaalmonica Creation Link filter
            for (cid, expected_title, req_type_bits) in [
                (
                    98167225u32,
                    "\"Vaalmonica\" Link Monsters",
                    ygo_psct_core::types::CardType::LINK.bits(),
                ),
                (
                    96029574,
                    "non-Tuner Gemini Monsters",
                    ygo_psct_core::types::CardType::GEMINI.bits(),
                ),
                (
                    38026562,
                    "Level 8 Gemini Monsters",
                    ygo_psct_core::types::CardType::GEMINI.bits(),
                ),
                (
                    64463828,
                    "Gemini Monsters",
                    ygo_psct_core::types::CardType::GEMINI.bits(),
                ),
                (
                    71808988,
                    "Toon Monsters",
                    ygo_psct_core::types::CardType::TOON.bits(),
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let grp = drawer
                        .iter()
                        .find(|g| format_friendly_group_title(&g.label) == expected_title)
                        .unwrap_or_else(|| {
                            let got: Vec<String> = drawer
                                .iter()
                                .map(|g| format_friendly_group_title(&g.label))
                                .collect();
                            panic!(
                                "Card {} ({}) missing '{}', got {got:?}",
                                c.id, c.name, expected_title
                            )
                        });
                    assert!(
                        grp.cards
                            .iter()
                            .all(|m| (m.card_type_bits & req_type_bits) != 0),
                        "Card {} ({}) group '{}' must only match required subtype bits",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }

            // Round 3 Defect 6: No duplicate archetype groups with identical card lists
            for cid in [15839054u32, 43698897, 83257450, 13035077, 88581108] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    for i in 0..drawer.len() {
                        for j in (i + 1)..drawer.len() {
                            if crate::requirements::extract_archetype_name(&drawer[i].query)
                                .is_some()
                                && crate::requirements::extract_archetype_name(&drawer[j].query)
                                    .is_some()
                            {
                                let same_ids = drawer[i].cards.len() == drawer[j].cards.len()
                                    && drawer[i]
                                        .cards
                                        .iter()
                                        .zip(drawer[j].cards.iter())
                                        .all(|(a, b)| a.id == b.id);
                                assert!(
                                    !same_ids,
                                    "Card {} ({}) emitted duplicate archetype groups '{}' and '{}' with identical {} cards",
                                    c.id,
                                    c.name,
                                    drawer[i].label,
                                    drawer[j].label,
                                    drawer[i].cards.len()
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    fn verify_related_groups_rounds_4_through_6_defects(full_index: &CardIndex) {
        {
            // Round 4 Defect 1: Normal/Continuous Spell/Trap, Ritual/Pendulum/Normal/Fusion/Synchro/Xyz/Link Monster, and Tuner groups
            if let Some(thrust) = full_index.get_card(35269904) {
                let doc = compile_card(thrust, Some(full_index));
                assert!(
                    doc.all_entities().iter().any(|ann| matches!(
                        &ann.entity,
                        ygo_psct_core::types::EntitySpan::Requirement { label, .. }
                            if label == "Normal Spell/Trap"
                    )),
                    "Triple Tactics Thrust must highlight '1 Normal Spell/Trap' as EntitySpan::Requirement"
                );
                let reqs = build_resolved_requirements(thrust, &doc, full_index);
                let drawer = expand_requirements_for_drawer(thrust.id, &reqs, None, full_index);
                let grp = drawer
                    .iter()
                    .find(|g| format_friendly_group_title(&g.label) == "Normal Spells/Traps")
                    .expect("Triple Tactics Thrust Normal Spells/Traps group");
                assert!(!grp.cards.is_empty());
                assert!(
                    !grp.cards.iter().any(|m| m.id == 35269904),
                    "Triple Tactics Thrust must exclude itself"
                );
            }
            for (cid, expected_title) in [
                (23401839u32, "Ritual Monsters"), // Senju of the Thousand Hands
                (18988396, "Ritual Monsters"),    // Miracle Raven
                (37458564, "Ritual Monsters"),    // Cyberse Contract Witch
                (44376395, "Ritual Monsters"),    // ASHLAN U1000
                (95492061, "Ritual Monsters"),    // Manju of the Ten Thousand Hands
                (95492061, "Ritual Spells"),      // Manju of the Ten Thousand Hands
                (13048472, "Ritual Spells"),      // Pre-Preparation of Rites
                (13048472, "Ritual Monsters"),    // Pre-Preparation of Rites
                (24094258, "Pendulum Monsters"),  // Heavymetalfoes Electrumite
                (22125101, "Pendulum Monsters"),  // Beyond the Pendulum
                (31222701, "Pendulum Monsters"),  // Wavering Eyes
                (58092907, "Pendulum Monsters"),  // Performapal Celestial Magician
                (45221020, "Normal Monsters"),    // Treasure Panda
                (84824728, "Normal Monsters"),    // Treasure Panther
                (46052429, "Normal Monsters"),    // Advanced Ritual Art
                (69015963, "Fusion Monsters"),    // Cyber-Stein
                (821049, "Tuners"),               // Visas Amritara
                (821049, "LIGHT Monsters"),       // Visas Amritara
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_title.to_string()),
                        "Card {} ({}) missing '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }
            if let Some(timaeus) = full_index.get_card(1784686) {
                let doc = compile_card(timaeus, Some(full_index));
                let reqs = build_resolved_requirements(timaeus, &doc, full_index);
                let drawer = expand_requirements_for_drawer(timaeus.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert_eq!(
                    titles,
                    vec!["\"Dark Magician\" Monsters"],
                    "The Eye of Timaeus must not emit unscoped 'Fusion Monsters', got {titles:?}"
                );
            }

            // Round 4 Defect 2: No unscoped EntitySpan::Requirement leak on `<NP> that mentions "X"` or `cannot activate non-<Attr> monster effects`
            for (cid, forbidden_title) in [
                (2333466u32, "Level 7 or lower Monsters"), // Gandora-G
                (6089145, "Monsters"),                     // Clear Wall
                (22819092, "Level 7 or lower Monsters"),   // Fish Sonar
                (27623932, "Equip Spells"),                // Thunder Discharge
                (30680659, "Field Spells"),                // Water Enchantress of the Temple
                (32270212, "Level 4 or lower Monsters"),   // Ties That Bind
                (39568067, "Equip Spells"),                // Fateful Adventure
                (64018647, "Equip Spells"),                // Breath of Resurrection
                (64230128, "Field Spells"),                // Zaralaam the Dark Palace
                (91228233, "Field Spells"),                // Forest of Lost Flowers
                (98684220, "Continuous Traps"),            // Black Chaos
                (15746348, "non-WATER Monsters"),          // Eria the Water Channeler
                (9238125, "non-EARTH Monsters"),           // Vernusylph of the Thawing Mountains
                (5908650, "non-LIGHT Monsters"),           // Shopina the Melodious Maestra
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        !titles.contains(&forbidden_title.to_string()),
                        "Card {} ({}) leaked forbidden unscoped group '{}', got {titles:?}",
                        c.id,
                        c.name,
                        forbidden_title
                    );
                }
            }

            // Round 4 Defect 3: Post-head stat titles (`with ... ATK and/or ... DEF`) and bulleted headless monster chains
            for (cid, expected_title) in [
                (
                    48800175u32,
                    "Dragon Monsters with 3000 or more ATK and 2500 or less DEF",
                ), // The Melody of Awakening Dragon
                (26202165, "Monsters with 1500 or less ATK"), // Sangan
                (77406972, "Level 7 DARK Dragon Monsters"),   // Giltia the D. Knight - Soul Spear
                (77406972, "Level 6 DARK Machine Monsters"),
                (77406972, "Level 5 WATER Warrior Monsters"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_title.to_string()),
                        "Card {} ({}) missing '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }

            // Round 4 Defect 4: Mutually exclusive monster frame OR-matching vs additive modifier AND-matching in CardSearchFilter
            let fusion_or_synchro = ygo_psct_core::query::CardSearchFilter {
                card_type_mask: ygo_psct_core::types::CardType::FUSION
                    | ygo_psct_core::types::CardType::SYNCHRO,
                ..Default::default()
            };
            let fs_matches: Vec<_> = full_index
                .cards()
                .iter()
                .take(600)
                .filter(|c| fusion_or_synchro.matches_card(c, full_index))
                .collect();
            assert!(
                fs_matches
                    .iter()
                    .any(|c| c.card_type.contains(ygo_psct_core::types::CardType::FUSION))
                    && fs_matches.iter().any(|c| c
                        .card_type
                        .contains(ygo_psct_core::types::CardType::SYNCHRO)),
                "Fusion + Synchro filter must match both Fusion and Synchro monsters"
            );

            let xyz_or_link = ygo_psct_core::query::CardSearchFilter {
                card_type_mask: ygo_psct_core::types::CardType::XYZ
                    | ygo_psct_core::types::CardType::LINK,
                ..Default::default()
            };
            let xl_matches: Vec<_> = full_index
                .cards()
                .iter()
                .take(600)
                .filter(|c| xyz_or_link.matches_card(c, full_index))
                .collect();
            assert!(
                xl_matches
                    .iter()
                    .any(|c| c.card_type.contains(ygo_psct_core::types::CardType::XYZ))
                    && xl_matches
                        .iter()
                        .any(|c| c.card_type.contains(ygo_psct_core::types::CardType::LINK)),
                "Xyz + Link filter must match both Xyz and Link monsters"
            );

            let normal_or_effect = ygo_psct_core::query::CardSearchFilter {
                card_type_mask: ygo_psct_core::types::CardType::NORMAL
                    | ygo_psct_core::types::CardType::EFFECT,
                ..Default::default()
            };
            let ne_matches: Vec<_> = full_index
                .cards()
                .iter()
                .take(600)
                .filter(|c| normal_or_effect.matches_card(c, full_index))
                .collect();
            assert!(
                ne_matches
                    .iter()
                    .any(|c| c.card_type.contains(ygo_psct_core::types::CardType::NORMAL))
                    && ne_matches
                        .iter()
                        .any(|c| c.card_type.contains(ygo_psct_core::types::CardType::EFFECT)),
                "Normal + Effect filter must match both Normal and Effect monsters"
            );

            let synchro_tuner = ygo_psct_core::query::CardSearchFilter {
                card_type_mask: ygo_psct_core::types::CardType::SYNCHRO
                    | ygo_psct_core::types::CardType::TUNER,
                ..Default::default()
            };
            let st_matches: Vec<_> = full_index
                .cards()
                .iter()
                .take(600)
                .filter(|c| synchro_tuner.matches_card(c, full_index))
                .collect();
            assert!(!st_matches.is_empty());
            assert!(
                st_matches.iter().all(|c| c.card_type.contains(
                    ygo_psct_core::types::CardType::SYNCHRO | ygo_psct_core::types::CardType::TUNER
                )),
                "Synchro + Tuner filter must require both SYNCHRO and TUNER"
            );

            // Round 5 Defect 1 & 2: Passive `cannot be ... except for/with/by/unless` and `that cannot` relative clauses,
            // plus `&` stat connectors and `, with <stat>` post-head stat clauses
            for (cid, expected_title) in [
                (1003028u32, "Warrior Monsters"),                   // Doggy Diver
                (66853752, "WATER Synchro Monsters"),               // Fishborg Launcher
                (35058857, "DARK Synchro Monsters"),                // Magical King Moonstar
                (28151978, "WIND Dragon/Machine Synchro Monsters"), // Speedroid Dominobutterfly
                (44682448, "DARK Monsters"),                        // Garbage Lord
                (57985393, "Level 8 or lower Monsters"),            // Broomy
                (67136033, "FIRE Warrior Monsters"),                // Coach Captain Bearman
                (2815176, "Fiend Monsters"), // Zebufera, Vaalmonican Hallow Heathen
                (1662004, "Beast-Warrior Monsters"), // Brotherhood of the Fire Fist - Spirit
                (10736540, "Warrior Monsters"), // Lady of the Lake
                (14212201, "DARK Monsters"), // Shadow Vampire
                (14761450, "WATER Monsters"), // Penguin Squire
                (14943837, "Dragon Monsters"), // Debris Dragon
                (73906480, "Beast/Beast-Warrior/Winged Beast Monsters"), // Bujincarnation
                (33609262, "Monsters with 2400 ATK and 1000 DEF"), // Tenacity of the Monarchs
                (9283801, "Monsters with 2400 or more ATK and 1000 DEF"), // The Monarchs Revolt
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_title.to_string()),
                        "Card {} ({}) missing '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }
            if let Some(mozarta) = full_index.get_card(3395226) {
                let doc = compile_card(mozarta, Some(full_index));
                let reqs = build_resolved_requirements(mozarta, &doc, full_index);
                let drawer = expand_requirements_for_drawer(mozarta.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert_eq!(
                    titles,
                    vec!["LIGHT Fairy Monsters"],
                    "Mozarta must only emit 'LIGHT Fairy Monsters' and suppress turn-lock 'LIGHT Monsters', got {titles:?}"
                );
            }

            // Round 6 Defect 1: Spirit + Gemini OR-group, multi-select Spell/Trap subtypes,
            // Xyz + Quick-Play Spell cross-category union, and sanitize_for_category
            {
                let mut spirit_gemini = CardSearchFilter::default();
                spirit_gemini.toggle_card_type(ygo_psct_core::types::CardType::SPIRIT);
                spirit_gemini.toggle_card_type(ygo_psct_core::types::CardType::GEMINI);
                let (sg_count, sg_cards) = full_index.filter_cards("", &spirit_gemini, 200);
                assert!(
                    sg_count >= 80,
                    "Spirit + Gemini should union both ability types, got {sg_count}"
                );
                assert!(sg_cards
                    .iter()
                    .any(|c| c.card_type.contains(ygo_psct_core::types::CardType::SPIRIT)));
                assert!(sg_cards
                    .iter()
                    .any(|c| c.card_type.contains(ygo_psct_core::types::CardType::GEMINI)));

                let mut multi_st = CardSearchFilter::default();
                multi_st.toggle_sub_category(ygo_psct_core::query::CardCategoryFilter::NormalSpell);
                multi_st
                    .toggle_sub_category(ygo_psct_core::query::CardCategoryFilter::QuickPlaySpell);
                assert_eq!(multi_st.active_facet_count(), 2);
                let (st_count, _) = full_index.filter_cards("", &multi_st, 2000);
                assert!(
                    st_count > 1500,
                    "Normal Spell + Quick-Play Spell should union both subtypes, got {st_count}"
                );

                let mut xyz_and_qp = CardSearchFilter::default();
                xyz_and_qp.toggle_card_type(ygo_psct_core::types::CardType::XYZ);
                assert_eq!(xyz_and_qp.category, CorpusCategoryFilter::Monster);
                xyz_and_qp
                    .toggle_sub_category(ygo_psct_core::query::CardCategoryFilter::QuickPlaySpell);
                assert_eq!(xyz_and_qp.category, CorpusCategoryFilter::Spell);
                assert!(xyz_and_qp.card_type_mask.is_empty());
                let (xq_count, _) = full_index.filter_cards("", &xyz_and_qp, 2000);
                assert!(
                    xq_count > 300,
                    "Selecting Quick-Play Spell after Xyz transitions cleanly to Spells + Quick-Play, got {xq_count}"
                );
            }

            // Round 6 Defect 3: Self-treatment (`as a Normal Monster`, `treated as a Tuner`),
            // anaphoric `that/the/another <SubType> Monster`, and `you can only Special Summon` turn-locks
            for cid in [
                1154611u32, 2376209, 9336190, 2372506, 3918345, 15767889, 16146511, 16984449,
                17871506, 18993198, 30079770,
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let titles: Vec<String> = reqs
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        !titles.contains(&"Normal Monsters".to_string()),
                        "Card {} ({}) must not fabricate 'Normal Monsters', got {titles:?}",
                        c.id,
                        c.name
                    );
                }
            }
            for cid in [
                4398189u32, 5614808, 8316661, 8736823, 12975671, 3891471, 7721912, 60306277,
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let titles: Vec<String> = reqs
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        !titles.contains(&"Tuners".to_string()),
                        "Card {} ({}) must not fabricate 'Tuners', got {titles:?}",
                        c.id,
                        c.name
                    );
                }
            }
            for (cid, forbidden_title) in [
                (39114494u32, "Ritual Monsters"),
                (51296484, "Ritual Monsters"),
                (1686814, "Synchro Monsters"),
                (8736823, "Level/Rank 3 or higher Monsters"),
                (12571621, "Level/Rank 3 or higher Monsters"),
                (20799347, "Level/Rank 3 or higher Monsters"),
                (49088914, "Level/Rank 3 or higher Monsters"),
                (49966326, "Level/Rank 3 or higher Monsters"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let titles: Vec<String> = reqs
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        !titles.contains(&forbidden_title.to_string()),
                        "Card {} ({}) must not emit '{}', got {titles:?}",
                        c.id,
                        c.name,
                        forbidden_title
                    );
                }
            }

            // Round 6 Defect 4 & 5: Normal/Continuous Spell/Trap archetypes, Rank/Link N,
            // post-head parenthesized Race/Attribute, appositive parenthesized NPs,
            // battle-position/summon-state adjectives, post-zone `or` stats, and `? ATK`
            for (cid, expected_title) in [
                (3048768u32, "\"Vaalmonica\" Normal Spells/Traps"),
                (30432463, "\"Vaalmonica\" Normal Spells/Traps"),
                (32731036, "\"Branded\" Continuous Spells/Traps"),
                (32756828, "\"Branded\" Continuous Spells/Traps"),
                (25801745, "\"Voiceless Voice\" Continuous Spells/Traps"),
                (25801745, "LIGHT Warrior/Dragon Ritual Monsters"),
                (8653757, "\"Photon\" Continuous Spells/Traps"),
                (8653757, "\"Galaxy\" Continuous Spells/Traps"),
                (20715411, "\"Dark Contract\" Continuous Spells/Traps"),
                (59138498, "\"Sacred Beast\" Continuous Spells/Traps"),
                (10966439, "\"Yummy\" Spells/Traps"),
                (10966439, "\"Yummy\" Continuous Spells/Traps"),
                (2311090, "Rank/Link 2 Monsters"),
                (10774240, "Warrior/Dragon Ritual Monsters"),
                (39114494, "LIGHT Warrior/Dragon Ritual Monsters"),
                (51296484, "LIGHT Warrior/Dragon Ritual Monsters"),
                (86310763, "LIGHT Warrior/Dragon Ritual Monsters"),
                (88284599, "LIGHT Warrior/Dragon Ritual Monsters"),
                (92221402, "Level 5 or higher LIGHT/DARK Pyro/Aqua Monsters"),
                (53087962, "Level 8 or higher Tuners"),
                (53087962, "non-Tuner Synchro Monsters"),
                (80086070, "Level 8 or higher Tuners"),
                (80086070, "non-Tuner Synchro Monsters"),
                (11047543, "Psychic Tuners"),
                (11047543, "Psychic non-Tuners"),
                (5795980, "Level 5 or higher Monsters"),
                (88197162, "Level 4 Monsters"),
                (5972394, "Level 2 or lower Monsters"),
                (32003338, "Level 4 or lower Monsters"),
                (32207100, "Level 2 or lower Monsters"),
                (52158283, "Level 3 or higher Monsters"),
                (62006866, "Level 4 or lower Monsters"),
                (9763474, "Monsters with 2000 or less ATK"),
                (55557574, "Level 10 non-DARK Monsters with ? ATK"),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_title.to_string()),
                        "Card {} ({}) missing '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }
            for cid in [
                10804018u32,
                23151193,
                34873741,
                37337327,
                38798785,
                43321985,
                44857722,
                48228390,
                61480937,
                82616239,
                95448372,
                98888032,
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let titles: Vec<String> = reqs
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.iter().any(|t| t.contains('/')),
                        "Card {} ({}) with parenthesized Race/Attribute must emit slash-joined Race/Attribute title, got {titles:?}",
                        c.id,
                        c.name
                    );
                }
            }
            if let Some(ts) = full_index.get_card(55557574) {
                let doc = compile_card(ts, Some(full_index));
                let reqs = build_resolved_requirements(ts, &doc, full_index);
                let q_group = reqs
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            == "Level 10 non-DARK Monsters with ? ATK"
                    })
                    .expect("Thunderspeed Summon must have ? ATK group");
                let mut expected_ids: Vec<u32> = full_index
                    .cards()
                    .iter()
                    .filter(|c| {
                        !c.card_type.contains(CardType::TOKEN)
                            && c.card_type.is_main_deck_monster()
                            && c.level_or_rank() == 10
                            && !c.attribute.contains(ygo_psct_core::types::Attribute::DARK)
                            && c.atk == -2
                    })
                    .map(|c| c.id)
                    .collect();
                expected_ids.sort_unstable();
                let mut actual_ids: Vec<u32> = q_group.cards.iter().map(|c| c.id).collect();
                actual_ids.sort_unstable();
                assert!(!actual_ids.is_empty());
                assert_eq!(
                    actual_ids, expected_ids,
                    "Thunderspeed Summon ? ATK group from Deck must match the exact dynamic set of Main Deck Level 10 non-DARK ? ATK monsters"
                );
            }
        }
    }

    fn verify_related_groups_rounds_7_and_8_defects(full_index: &CardIndex) {
        {
            // Round 7 Defect 1: In CorpusCategoryFilter::All, CardType::NORMAL matches only Normal Monsters (722 cards, 0 Spells/Traps),
            // and CardType::NORMAL | CardType::EFFECT matches only Normal or Effect Monsters (0 Spells/Traps)
            {
                let normal_monster_filter = CardSearchFilter {
                    category: CorpusCategoryFilter::All,
                    card_type_mask: ygo_psct_core::types::CardType::NORMAL,
                    ..Default::default()
                };
                let (normal_count, normal_cards) =
                    full_index.filter_cards("", &normal_monster_filter, 5000);
                assert_eq!(
                    normal_count, 722,
                    "CardType::NORMAL in All category must match only the 722 Normal Monsters"
                );
                assert!(
                    normal_cards.iter().all(|c| c.card_type.is_monster()
                        && c.card_type.contains(ygo_psct_core::types::CardType::NORMAL)),
                    "CardType::NORMAL in All category must not match any Spell or Trap cards"
                );

                let normal_or_effect_filter = CardSearchFilter {
                    category: CorpusCategoryFilter::All,
                    card_type_mask: ygo_psct_core::types::CardType::NORMAL
                        | ygo_psct_core::types::CardType::EFFECT,
                    ..Default::default()
                };
                let (ne_count, ne_cards) =
                    full_index.filter_cards("", &normal_or_effect_filter, 15000);
                assert!(ne_count > 9000);
                assert!(
                    ne_cards.iter().all(|c| c.card_type.is_monster()
                        && !c.card_type.is_spell()
                        && !c.card_type.is_trap()),
                    "CardType::NORMAL | CardType::EFFECT in All category must match zero Spells/Traps"
                );
            }

            // Round 7 Defect 2: Passive `This card can only be Special Summoned by ...` and protective `cannot target <NP>`
            for (cid, expected_title) in [
                (218704u32, "WATER Monsters"),        // Fenrir
                (38837163, "Beast-Warrior Monsters"), // Akz, the Pumer
                (73001017, "WIND Monsters"),          // Silpheed
                (77527210, "LIGHT Monsters"),         // Soul of Purity and Light
                (79080761, "EARTH Monsters"),         // Gigastone Omega
                (95291684, "Tuners"),                 // D.D. Unicorn Knight
                (96914272, "Beast Monsters"),         // Egotistical Ape
                (1344018, "Spellcaster Monsters"),    // Time Pendulumgraph
                (2460565, "Warrior Monsters"),        // Marauding Captain
                (2986553, "Plant Monsters"),          // Twilight Rose Knight
                (675319, "Beast-Warrior Monsters"),   // Zodiac Sign
                (4167084, "Fairy Monsters"),          // The First Darklord
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_title.to_string()),
                        "Card {} ({}) missing '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }

            // Round 7 Defect 3: Conjoined Pendulum archetypes (`"Supreme King Dragon" or "Supreme King Gate" Pendulum Monster`, etc.)
            for (cid, expected_title, forbidden_title) in [
                (
                    82190203u32,
                    "\"Supreme King Dragon\" Pendulum Monsters",
                    Some("\"Supreme King Dragon\" Monsters"),
                ),
                (
                    82190203,
                    "\"Supreme King Gate\" Pendulum Monsters",
                    Some("\"Supreme King Gate\" Monsters"),
                ),
                (
                    14920218,
                    "\"Magician\" Pendulum Monsters",
                    Some("\"Magician\" Monsters"),
                ),
                (48654267, "\"Supreme King Dragon\" Pendulum Monsters", None),
                (
                    73511233,
                    "\"Performapal\" Pendulum Monsters",
                    Some("\"Performapal\" Monsters"),
                ),
                (
                    73511233,
                    "\"Odd-Eyes\" Pendulum Monsters",
                    Some("\"Odd-Eyes\" Monsters"),
                ),
                (
                    73511233,
                    "\"Magician\" Pendulum Monsters",
                    Some("\"Magician\" Monsters"),
                ),
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_title.to_string()),
                        "Card {} ({}) missing '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                    if let Some(forbidden) = forbidden_title {
                        assert!(
                            !titles.contains(&forbidden.to_string()),
                            "Card {} ({}) must not mislabel Pendulum Monster archetype as '{}', got {titles:?}",
                            c.id,
                            c.name,
                            forbidden
                        );
                    }
                }
            }

            // Round 7 Defect 4: Unmodified `(1 Tuner and 1 non-Tuner)` appositive parens must not fabricate `"Tuners"`,
            // and `with <stat>` after `(1 Tuner and 1 non-Tuner)` must be captured on Birth of the Prominence Flame (`5439384`)
            for cid in [5439384u32, 69973414, 1686814, 27693363, 62714453, 90884403] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        !titles.contains(&"Tuners".to_string()),
                        "Card {} ({}) must not fabricate unscoped 'Tuners' from bare (1 Tuner and 1 non-Tuner), got {titles:?}",
                        c.id,
                        c.name
                    );
                }
            }
            if let Some(bopf) = full_index.get_card(5439384) {
                let doc = compile_card(bopf, Some(full_index));
                let reqs = build_resolved_requirements(bopf, &doc, full_index);
                let drawer = expand_requirements_for_drawer(bopf.id, &reqs, None, full_index);
                let titles: Vec<String> = drawer
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(
                    titles.contains(&"FIRE Monsters with 200 DEF".to_string()),
                    "Birth of the Prominence Flame must emit 'FIRE Monsters with 200 DEF', got {titles:?}"
                );
            }

            // Round 8 Defect 1 (Area 4): Spell/Trap-only requirement section filtering with CardType::NORMAL / CardType::RITUAL
            if let Some(tenacity) = full_index.get_card(33609262) {
                let doc = compile_card(tenacity, Some(full_index));
                let reqs = build_resolved_requirements(tenacity, &doc, full_index);
                let drawer = expand_requirements_for_drawer(tenacity.id, &reqs, None, full_index);
                let st_group = drawer
                    .iter()
                    .find(|g| format_friendly_group_title(&g.label) == "\"Monarch\" Spells/Traps")
                    .expect("Tenacity of the Monarchs \"Monarch\" Spells/Traps group");
                let mut normal_st_filter = CardSearchFilter::default();
                normal_st_filter.toggle_card_type(ygo_psct_core::types::CardType::NORMAL);
                let normal_monarchs =
                    crate::components::requirement_drawer::filter_similar_cards_with_facets(
                        &st_group.cards,
                        "",
                        &normal_st_filter,
                        Some(full_index),
                    );
                assert!(
                    !normal_monarchs.is_empty(),
                    "Toggling CardType::NORMAL on 'Monarch Spells/Traps' must match Normal Spells/Traps instead of returning 0 cards"
                );
            }

            // Round 8 Defect 2 (Area 2a & Area 3b): Unquoted `non-<SubType> Monster` and `non-<Attribute>` / `non-<Race>` monsters
            for (cid, expected_title) in [
                (21834870u32, "non-Effect Monsters"), // Fists of the Unrivaled Tenyi
                (39730727, "non-Effect Monsters"),    // Flawless Perfection of the Tenyi
                (16165939, "non-Effect Monsters"),    // Supernatural Danger Zone
                (51132012, "non-Effect Monsters"),    // Grand Knight of the Red Lotus
                (30765615, "non-Effect Monsters"),    // Ringowurm
                (38745520, "non-Effect Monsters"),    // Dracoback
                (23656668, "non-Link Monsters"),      // Gravity Controller
                (65741786, "non-Link Monsters"),      // I:P Masquerena
                (98225108, "non-Normal Monsters"),    // Leotaur
                (581014, "non-Effect Monsters"),      // Daigusto Emeral
                (85679527, "non-Effect Monsters"),    // Cosmo Brain
                (31897444, "non-Effect Monsters"),    // Defender of the Labyrinth
                (98159737, "non-Effect Monsters"),    // Tenyi Spirit - Adhara
                (87052196, "non-Effect Monsters"),    // Tenyi Spirit - Ashuna
                (23431858, "non-Effect Monsters"),    // Tenyi Spirit - Vishuda
                (78917791, "non-Effect Monsters"),    // Shaman of the Tenyi
                (1041278, "non-Fusion Monsters"),     // Branded Expulsion
                (81997228, "non-Fusion Monsters"),    // Prank-Kids Battle Butler
                (75153328, "non-Link Monsters"),      // Packet Swap
                (31822037, "non-Link Monsters"),      // Purification Power Patron
                (32986898, "non-Link Monsters"),      // Steel Star Regulator
                (52128900, "non-Synchro Monsters"),   // Synchro Gift
                (26593852, "non-DARK Monsters"),      // Ally of Justice Catastor
                (59235795, "non-WIND Monsters"),      // Destruction Cyclone
                (13846680, "non-FIRE Monsters"),      // Firestorm Prominence
                (38179121, "non-Dinosaur Monsters"),  // Double Evolution Pill
                (88724332, "non-Wyrm Monsters"),      // Night Dragolich
                (23931679, "non-WATER Monsters"),     // Ocean Dragon Lord - Kairyu-Shin
                (96433300, "non-Reptile Monsters"),   // Ogdoadic Hollow
                (96162588, "non-Plant Monsters"),     // Rikka Flurries
                (86442081, "non-WATER Monsters"),     // Silent Abyss
                (3897065, "non-Machine Monsters"),    // Super Vehicroid - Stealth Union
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_title.to_string()),
                        "Card {} ({}) [desc: {}] missing '{}', got {titles:?}",
                        c.id,
                        c.name,
                        c.desc,
                        expected_title
                    );
                }
            }

            // Round 8 Defect 3 (Area 3): Replacement effect quotes (`77297908`), self-clone search/summon (`9411399`, `55705473`, etc.),
            // and dual-alias / multi-card Specifically Named Cards click deduplication
            if let Some(theater) = full_index.get_card(77297908) {
                let doc = compile_card(theater, Some(full_index));
                assert!(
                    !doc.all_entities().iter().any(|ann| matches!(
                        &ann.entity,
                        ygo_psct_core::types::EntitySpan::Archetype { name, .. }
                            if name.starts_with("Destroy ")
                    )),
                    "Abyss Playhouse - Fantastic Theater must not tag replacement effect quote as EntitySpan::Archetype"
                );
            }
            for cid in [
                9411399u32, // Destiny HERO - Malicious
                55705473,   // Baobaboon
                72714226,   // Assault Dog
                63142001,   // Batteryman AA
                2656842,    // Beetrooper Scout Buggy
                85431040,   // Evil Thorn
                6142488,    // Fluffal Mouse
                22587018,   // Hydrogeddon
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let named = drawer
                        .iter()
                        .find(|g| g.label == "Specifically Named Cards")
                        .unwrap_or_else(|| {
                            panic!(
                                "Self-clone card {} ({}) must have Specifically Named Cards",
                                c.id, c.name
                            )
                        });
                    assert!(
                        named.cards.iter().any(|m| m.id == cid),
                        "Self-clone card {} ({}) must include itself in Specifically Named Cards",
                        c.id,
                        c.name
                    );
                }
            }
            if let Some(dmg) = full_index.get_card(38033121) {
                let doc = compile_card(dmg, Some(full_index));
                let reqs = build_resolved_requirements(dmg, &doc, full_index);
                let active_dm = crate::components::ActiveRequirementQuery {
                    label: "Specifically Named: \"Dark Magician\"".to_string(),
                    rule_note: String::new(),
                    query: CardQuery::NamedCard(46986414),
                };
                let expanded =
                    expand_requirements_for_drawer(dmg.id, &reqs, Some(&active_dm), full_index);
                assert_eq!(
                    expanded.len(),
                    1,
                    "Clicking 'Dark Magician' on Dark Magician Girl must match the existing Specifically Named Cards group without duplicating"
                );
            }
            for dual_cid in [48048590u32, 3410461, 43698897, 13035077, 66092596] {
                if let Some(c) = full_index.get_card(dual_cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let base_len = reqs.len();
                    for ann in doc.all_entities() {
                        if ygo_psct_core::db::is_negative_or_excluded_card_reference(
                            &doc.raw_text,
                            ann.span,
                        ) || ygo_psct_core::db::is_restriction_self_reference(
                            &doc.raw_text,
                            ann.span,
                        ) {
                            continue;
                        }
                        if let Some(active_q) = active_query_for_entity(&ann.entity) {
                            let expanded = expand_requirements_for_drawer(
                                c.id,
                                &reqs,
                                Some(&active_q),
                                full_index,
                            );
                            assert_eq!(
                                expanded.len(),
                                base_len,
                                "Clicking {:?} on {} ({}) must promote an existing group without synthesizing a duplicate",
                                ann.entity,
                                c.name,
                                c.id
                            );
                        }
                    }
                }
            }

            // Round 8 Defect 4 (Area 2b & 2c): Nightmare-Eyes Restrict (`30138615`), Azamina Aphes (`39491690`), Angry Burger (`28306253`)
            for (cid, expected_title) in [
                (30138615u32, "Fiend/Illusion/Spellcaster Monsters"), // Nightmare-Eyes Restrict
                (
                    39491690,
                    "Fiend/Illusion/Spellcaster Fusion or Synchro Monsters",
                ), // Azamina Aphes
                (28306253, "\"Hungry Burger\" with 2000 ATK"),        // Angry Burger
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    let titles: Vec<String> = drawer
                        .iter()
                        .map(|g| format_friendly_group_title(&g.label))
                        .collect();
                    assert!(
                        titles.contains(&expected_title.to_string()),
                        "Card {} ({}) missing '{}', got {titles:?}",
                        c.id,
                        c.name,
                        expected_title
                    );
                }
            }

            // Round 8 Defect 5 (Area 1): CardSummary carries `setcode: u64` and matches setcode-backed archetypes directly
            if let Some(summoned_skull) = full_index.get_card(70781052) {
                let mut detached_summary = CardSummary::from(summoned_skull);
                detached_summary.id = 999_999_999; // Prove setcode matching does not rely on `index.get_card(self.id)`
                let archfiend_filter = CardSearchFilter {
                    archetype: Some("Archfiend".to_string()),
                    ..Default::default()
                };
                assert!(
                    detached_summary.matches_filter(&archfiend_filter, Some(full_index)),
                    "Summoned Skull CardSummary must match 'Archfiend' archetype via its packed setcode"
                );
            }
        }
    }

    fn verify_related_groups_rounds_9_and_10_defects(full_index: &CardIndex) {
        {
            // Round 9 Defect 1: Passive OPT, turn-lock, multi-word except, negative control, self-uniqueness, and name-change self-references
            for self_leak_cid in [
                14198496u32, // Mystic Piper
                52158283,    // Chronomaly Colossal Head
                87347365,    // Revival Golem
                1490690,     // Canopic Protector
                6609736,     // Noh-P.U.N.K. Deer Note
                5574510,     // Shateki
                365213,      // Arrive in Light
                45950291,    // Rank-Up-Magic Astral Force
                71645242,    // Black Garden
                7373632,     // Divine Evolution
                12538374,    // Treeborn Frog
                368382,      // Dinomist Brachion
                3084730,     // Bio-Insect Armor
                6764709,     // F.A. Dark Dragster
                131182,      // Miracle Flipper
                2372506,     // Chaos Magical Hats
                14554127,    // Tiki Peace
                47060528,    // Sakra Vendirage
                12398280,    // Freya, Spirit of Victory
                66436257,    // Volcanic Counter
                69133798,    // Daidara-Bocchi
            ] {
                if let Some(c) = full_index.get_card(self_leak_cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let drawer = expand_requirements_for_drawer(c.id, &reqs, None, full_index);
                    for group in &drawer {
                        if group.label == "Specifically Named Cards" {
                            assert!(
                                !group.cards.iter().any(|m| m.id == c.id),
                                "Card {} ({}) leaked itself into Specifically Named Cards: {:?}",
                                c.id,
                                c.name,
                                group.cards.iter().map(|m| &m.name).collect::<Vec<_>>()
                            );
                        }
                    }
                }
            }
            if let Some(arcray) = full_index.get_card(6218704) {
                let doc = compile_card(arcray, Some(full_index));
                for step in doc.all_visual_steps() {
                    assert_ne!(
                        step.subject_label, "\"Odd-Eyes Arcray Dragon\"",
                        "Odd-Eyes Arcray Dragon OPT quote must not be extracted as an isolated step subject_label"
                    );
                }
            }

            // Round 10 Defects 1 & 2: Non-self references after "do not control", "control no",
            // "name becomes", "only Special Summon ... with this effect", "cannot ... except with / unless",
            // and "always treated as a \"Familiar-Possessed\" card"
            assert!(
                full_index.card_mentions(15520842, 93717133),
                "Photon Hand (15520842) must mention Galaxy-Eyes Photon Dragon (93717133)"
            );
            for (cid, expected_card_name) in [
                (15520842u32, "Galaxy-Eyes Photon Dragon"), // Photon Hand
                (89194033, "Temple of the Kings"),          // Mystical Beast of Serket
                (54656950, "Junk Warrior"),                 // Anchorbolt Hedgehog
                (6172122, "Red-Eyes Black Dragon"),         // Red-Eyes Fusion
                (7721912, "Fleur Synchron"),                // Noble Knight's Spearholder
                (58153103, "Armed Dragon LV10"),            // Armed Dragon Thunder LV10
                (17725109, "Blue-Eyes White Dragon"),       // Roar of the Blue-Eyed Dragons
                (8062132, "Rise of the Snake Deity"),       // Vennominaga
                (4162088, "Photon Generator Unit"),         // Cyber Laser Dragon
                (9633505, "Rod of Silence - Kay'est"),      // Guardian Kay'est
            ] {
                if let Some(c) = full_index.get_card(cid) {
                    let doc = compile_card(c, Some(full_index));
                    let reqs = build_resolved_requirements(c, &doc, full_index);
                    let named_group = reqs
                        .iter()
                        .find(|g| g.label == "Specifically Named Cards")
                        .unwrap_or_else(|| {
                            panic!(
                                "Card {} ({}) missing Specifically Named Cards group",
                                c.id, c.name
                            )
                        });
                    assert!(
                        named_group
                            .cards
                            .iter()
                            .any(|m| m.name.eq_ignore_ascii_case(expected_card_name)),
                        "Card {} ({}) missing '{}' in Specifically Named Cards: {:?}",
                        c.id,
                        c.name,
                        expected_card_name,
                        named_group
                            .cards
                            .iter()
                            .map(|m| &m.name)
                            .collect::<Vec<_>>()
                    );
                    for ann in doc.all_entities() {
                        if let ygo_psct_core::types::EntitySpan::Card { name, .. } = &ann.entity {
                            if name.eq_ignore_ascii_case(expected_card_name) {
                                let is_self = name.eq_ignore_ascii_case(&c.name);
                                assert!(
                                    !ygo_psct_core::db::is_negative_or_excluded_card_reference(
                                        &doc.raw_text,
                                        ann.span
                                    ) && !(is_self
                                        && ygo_psct_core::db::is_restriction_self_reference(
                                            &doc.raw_text,
                                            ann.span
                                        )),
                                    "Non-self card '{}' on {} ({}) must not be suppressed as negative or restriction self-ref",
                                    expected_card_name,
                                    c.name,
                                    c.id
                                );
                            }
                        }
                    }
                }
            }
            if let Some(dharc) = full_index.get_card(8264361) {
                let doc = compile_card(dharc, Some(full_index));
                let reqs = build_resolved_requirements(dharc, &doc, full_index);
                let titles: Vec<String> = reqs
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(
                    titles.contains(&"\"Familiar-Possessed\" Cards".to_string()),
                    "Dharc the Dark Charmer, Gloomy (8264361) must include '\"Familiar-Possessed\" Cards', got {titles:?}"
                );
            }

            // Round 10 Defect 3: Post-nominal "Fur Hire", multi-kind/comparator level_constraints,
            // and shared pre-quote modifiers before disjunctive unquoted branch
            if let Some(whirlwind) = full_index.get_card(53557529) {
                let doc = compile_card(whirlwind, Some(full_index));
                let reqs = build_resolved_requirements(whirlwind, &doc, full_index);
                let titles: Vec<String> = reqs
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(
                    titles.contains(&"Level 4 or lower \"Fur Hire\" Monsters".to_string()),
                    "Whirlwind Fur Hire (53557529) must include 'Level 4 or lower \"Fur Hire\" Monsters', got {titles:?}"
                );
                assert!(
                    !titles.contains(&"Level 4 or lower Monsters".to_string()),
                    "Whirlwind Fur Hire (53557529) must not emit unconstrained 'Level 4 or lower Monsters', got {titles:?}"
                );
            }
            if let Some(furtive) = full_index.get_card(59374259) {
                let doc = compile_card(furtive, Some(full_index));
                let reqs = build_resolved_requirements(furtive, &doc, full_index);
                let titles: Vec<String> = reqs
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(
                    titles.contains(
                        &"Level 8 or higher or Link-3 or higher \"Fur Hire\" Monsters".to_string()
                    ),
                    "Furtive Techniques Fur Hire (59374259) must include 'Level 8 or higher or Link-3 or higher \"Fur Hire\" Monsters', got {titles:?}"
                );
                assert!(
                    !titles.iter().any(|t| t.contains("Level 8/3")),
                    "Furtive Techniques Fur Hire (59374259) must not render corrupted 'Level 8/3', got {titles:?}"
                );
            }
            if let Some(nanana) = full_index.get_card(98931003) {
                let doc = compile_card(nanana, Some(full_index));
                let reqs = build_resolved_requirements(nanana, &doc, full_index);
                let titles: Vec<String> = reqs
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(
                    titles.contains(&"Level 7 or Rank 7 Monsters".to_string()),
                    "Nanana (98931003) must include 'Level 7 or Rank 7 Monsters', got {titles:?}"
                );
            }
            if let Some(selandea) = full_index.get_card(2618725) {
                let doc = compile_card(selandea, Some(full_index));
                let reqs = build_resolved_requirements(selandea, &doc, full_index);
                let gmx_or_dino = reqs
                    .iter()
                    .find(|g| {
                        format_friendly_group_title(&g.label)
                            .starts_with("Level 4 or lower \"GMX\"")
                    })
                    .expect("GMX Partner Selandea must have Level 4 or lower \"GMX\" group");
                assert!(
                    gmx_or_dino.cards.iter().all(|c| c.level <= 4),
                    "All matched cards in '{}' on GMX Partner Selandea must be Level 4 or lower",
                    gmx_or_dino.label
                );
            }

            // Round 10 Defect 4: Constrained archetype chip compound label resolution & sanitize_for_category clearing RITUAL/NORMAL
            if let Some(kappa) = full_index.get_card(4729591) {
                let doc = compile_card(kappa, Some(full_index));
                let lv4_span = doc
                    .all_entities()
                    .into_iter()
                    .find(|ann| {
                        doc.raw_text[..ann.span.start]
                            .ends_with("Special Summon 1 Level 4 or lower ")
                    })
                    .expect("Appliancer Kappa Scale must have 'Appliancer' entity after 'Level 4 or lower '");
                let compound_lbl = ygo_psct_core::query::resolve_archetype_compound_label_in_text(
                    &doc.raw_text,
                    lv4_span.span,
                    "Appliancer",
                    "monster",
                );
                assert_eq!(
                    compound_lbl.as_deref(),
                    Some("Level 4 or lower \"Appliancer\" monster")
                );
                let reqs = build_resolved_requirements(kappa, &doc, full_index);
                assert_eq!(reqs.len(), 3);
                let mut active_q = active_query_for_entity(&lv4_span.entity).unwrap();
                active_q.label = compound_lbl.unwrap();
                let expanded =
                    expand_requirements_for_drawer(kappa.id, &reqs, Some(&active_q), full_index);
                assert_eq!(
                    expanded.len(),
                    3,
                    "Clicking constrained 'Appliancer' chip on Appliancer Kappa Scale must preserve all 3 groups"
                );
                assert_eq!(
                    format_friendly_group_title(&expanded[0].label),
                    "Level 4 or lower \"Appliancer\" Monsters"
                );
            }
            if let Some(selandea) = full_index.get_card(2618725) {
                let doc = compile_card(selandea, Some(full_index));
                let reqs = build_resolved_requirements(selandea, &doc, full_index);
                let gmx_lv4_span = doc
                    .all_entities()
                    .into_iter()
                    .find(|ann| {
                        doc.raw_text[..ann.span.start]
                            .ends_with("Special Summon 1 Level 4 or lower ")
                    })
                    .expect(
                        "GMX Partner Selandea must have 'GMX' entity after 'Level 4 or lower '",
                    );
                let compound_lbl = ygo_psct_core::query::resolve_archetype_compound_label_in_text(
                    &doc.raw_text,
                    gmx_lv4_span.span,
                    "GMX",
                    "monster",
                )
                .expect("GMX Partner Selandea 4th GMX chip must have compound label");
                let mut active_q = active_query_for_entity(&gmx_lv4_span.entity).unwrap();
                active_q.label = compound_lbl;
                let expanded =
                    expand_requirements_for_drawer(selandea.id, &reqs, Some(&active_q), full_index);
                assert_eq!(expanded.len(), reqs.len());
                assert!(
                    format_friendly_group_title(&expanded[0].label)
                        .starts_with("Level 4 or lower \"GMX\" monster or "),
                    "Clicking 4th 'GMX' chip on GMX Partner Selandea must promote disjunctive group to index 0, got '{}'",
                    expanded[0].label
                );
            }
            if let Some(fandora) = full_index.get_card(26162470) {
                let doc = compile_card(fandora, Some(full_index));
                let reqs = build_resolved_requirements(fandora, &doc, full_index);
                let titles: Vec<String> = reqs
                    .iter()
                    .map(|g| format_friendly_group_title(&g.label))
                    .collect();
                assert!(
                    titles.contains(&"\"Fur Hire\" Monsters".to_string())
                        && titles.contains(&"\"Fur Hire\" Monsters (Main Deck)".to_string())
                        && !titles.contains(&"\"Fur Hire\" Cards".to_string()),
                    "Fandora, the Flying Fighting Furtress (26162470) must include field and Main Deck '\"Fur Hire\" Monsters' without leaking self-treatment '\"Fur Hire\" Cards', got {titles:?}"
                );
            }
            if let Some(utopic_future) = full_index.get_card(65305468) {
                let doc = compile_card(utopic_future, Some(full_index));
                let reqs = build_resolved_requirements(utopic_future, &doc, full_index);
                let xyz_group = reqs
                    .iter()
                    .find(|g| format_friendly_group_title(&g.label) == "Xyz Monsters")
                    .expect("Number F0: Utopic Future must have Xyz Monsters group");
                assert!(
                    !xyz_group
                        .cards
                        .iter()
                        .any(|c| c.name.starts_with("Number ")),
                    "Number F0: Utopic Future Xyz Monsters group must exclude \"Number\" monsters"
                );
            }
            if let Some(quick_chaos) = full_index.get_card(33252803) {
                let doc = compile_card(quick_chaos, Some(full_index));
                let reqs = build_resolved_requirements(quick_chaos, &doc, full_index);
                let num_xyz_group = reqs
                    .iter()
                    .find(|g| format_friendly_group_title(&g.label) == "\"Number\" Xyz Monsters")
                    .expect("Rank-Up-Magic Quick Chaos must have '\"Number\" Xyz Monsters' group");
                assert!(
                    !num_xyz_group
                        .cards
                        .iter()
                        .any(|c| c.name.starts_with("Number C")),
                    "Rank-Up-Magic Quick Chaos '\"Number\" Xyz Monsters' group must exclude \"Number C\" monsters"
                );
            }
            for req_span_cid in [2254222u32, 2618725] {
                if let Some(c) = full_index.get_card(req_span_cid) {
                    let doc = compile_card(c, Some(full_index));
                    for ann in doc.all_entities() {
                        if matches!(
                            ann.entity,
                            ygo_psct_core::types::EntitySpan::Requirement { .. }
                        ) {
                            let slice = ann.span.slice(&doc.raw_text);
                            assert!(
                                !slice.starts_with("and ")
                                    && !slice.starts_with("or ")
                                    && !slice.starts_with(", ")
                                    && !slice.starts_with('/'),
                                "Requirement span on {} ({}) must not start with a connector: {:?}",
                                c.name,
                                c.id,
                                slice
                            );
                        }
                    }
                }
            }
            {
                let mut ritual_filter = CardSearchFilter::default();
                ritual_filter.toggle_card_type(ygo_psct_core::types::CardType::RITUAL);
                ritual_filter.sanitize_for_category(CorpusCategoryFilter::Spell);
                assert!(ritual_filter.card_type_mask.is_empty());
                assert_eq!(ritual_filter.active_facet_count(), 0);
                assert_eq!(ritual_filter.total_active_filter_count(), 1);
            }
        }
    }

    fn verify_filter_panel_capabilities_and_facets(full_index: &CardIndex) {
        {
            // Comprehensive 14k corpus verification for all primary categories, Spell/Trap subtypes,
            // Monster Frames, Monster Abilities, Scale, and ATK/DEF filters
            {
                assert!(
                    !CardSearchFilter::CATEGORY_OPTIONS
                        .iter()
                        .any(|&(c, _)| c == CorpusCategoryFilter::Pendulum),
                    "CATEGORY_OPTIONS must not duplicate Pendulum alongside MONSTER_FRAME_OPTIONS"
                );
                for &(cat, label) in CardSearchFilter::CATEGORY_OPTIONS {
                    let mut f = CardSearchFilter::default();
                    f.sanitize_for_category(cat);
                    assert!(
                        full_index
                            .cards()
                            .iter()
                            .any(|c| f.matches_card(c, full_index)),
                        "Category '{}' ({:?}) must match cards in 14k corpus",
                        label,
                        cat
                    );
                }
                for &(sub_cat, label) in CardSearchFilter::SPELL_SUBTYPE_OPTIONS
                    .iter()
                    .chain(CardSearchFilter::TRAP_SUBTYPE_OPTIONS.iter())
                {
                    let mut f = CardSearchFilter::default();
                    f.toggle_sub_category(sub_cat);
                    assert!(
                        full_index
                            .cards()
                            .iter()
                            .any(|c| f.matches_card(c, full_index)),
                        "Spell/Trap subtype '{}' ({:?}) must match cards in 14k corpus",
                        label,
                        sub_cat
                    );
                }
                for &(flag, label) in CardSearchFilter::MONSTER_FRAME_OPTIONS
                    .iter()
                    .chain(CardSearchFilter::MONSTER_ABILITY_OPTIONS.iter())
                {
                    let mut f = CardSearchFilter::default();
                    f.toggle_card_type(flag);
                    assert!(
                        full_index
                            .cards()
                            .iter()
                            .any(|c| f.matches_card(c, full_index)),
                        "Monster frame/ability '{}' ({:?}) must match cards in 14k corpus",
                        label,
                        flag
                    );
                }

                // Pendulum + Link in Monster Frame must union both frames
                let mut pend_or_link = CardSearchFilter::default();
                pend_or_link.toggle_card_type(ygo_psct_core::types::CardType::PENDULUM);
                pend_or_link.toggle_card_type(ygo_psct_core::types::CardType::LINK);
                let (pl_cnt, pl_cards) = full_index.filter_cards("", &pend_or_link, 1000);
                assert!(
                    pl_cnt > 500,
                    "Pendulum + Link should union both frames, got {pl_cnt}"
                );
                assert!(pl_cards.iter().any(|c| c
                    .card_type
                    .contains(ygo_psct_core::types::CardType::PENDULUM)));
                assert!(pl_cards
                    .iter()
                    .any(|c| c.card_type.contains(ygo_psct_core::types::CardType::LINK)));

                // Tuner + Toon in Monster Ability must union both abilities
                let mut tuner_or_toon = CardSearchFilter::default();
                tuner_or_toon.toggle_card_type(ygo_psct_core::types::CardType::TUNER);
                tuner_or_toon.toggle_card_type(ygo_psct_core::types::CardType::TOON);
                let (tt_cnt, tt_cards) = full_index.filter_cards("", &tuner_or_toon, 1000);
                assert!(
                    tt_cnt > 500,
                    "Tuner + Toon should union both abilities, got {tt_cnt}"
                );
                assert!(tt_cards
                    .iter()
                    .any(|c| c.card_type.contains(ygo_psct_core::types::CardType::TUNER)));
                assert!(tt_cards
                    .iter()
                    .any(|c| c.card_type.contains(ygo_psct_core::types::CardType::TOON)));

                // Counter Trap followed by Attribute::DARK transitions to Monsters + DARK and clears CounterTrap
                let mut counter_trap_dark = CardSearchFilter::default();
                counter_trap_dark
                    .toggle_sub_category(ygo_psct_core::query::CardCategoryFilter::CounterTrap);
                assert_eq!(counter_trap_dark.category, CorpusCategoryFilter::Trap);
                counter_trap_dark.toggle_attribute(ygo_psct_core::types::Attribute::DARK);
                assert_eq!(counter_trap_dark.category, CorpusCategoryFilter::Monster);
                assert!(counter_trap_dark.sub_categories.is_empty());
                let (ct_dark_cnt, _) = full_index.filter_cards("", &counter_trap_dark, 100);
                assert!(
                    ct_dark_cnt > 1000,
                    "Selecting DARK attribute after Counter Trap must transition to DARK Monsters and clear Counter Trap"
                );

                // Context-aware archetype option counts, pool scoping, and capability sanitization
                let (all_arch_tot, all_arch_opts) =
                    crate::components::filter_panel::match_archetype_options_in_context(
                        full_index,
                        None,
                        "",
                        &CardSearchFilter::default(),
                        usize::MAX,
                    );
                assert_eq!(
                    all_arch_tot,
                    all_arch_opts.len(),
                    "Empty query with usize::MAX must return all {all_arch_tot} archetypes without truncation"
                );
                assert!(all_arch_opts.len() >= 700);
                assert!(all_arch_opts
                    .iter()
                    .any(|&(name, _)| name == "Dark Magician"));
                assert!(all_arch_opts.iter().any(|&(name, _)| name == "Zoodiac"));

                // When Category: Monsters is active, Abyss Script count reflects only Monster matches (strictly fewer than total Abyss Script cards)
                let abyss_script_all = full_index.cards_in_archetype("Abyss Script");
                let expected_abyss_script_monsters = abyss_script_all
                    .iter()
                    .filter(|c| c.card_type.is_monster())
                    .count();
                assert!(
                    expected_abyss_script_monsters >= 7
                        && expected_abyss_script_monsters < abyss_script_all.len(),
                    "Expected >= 7 Abyss Script monster support cards and fewer than total {} cards, got {expected_abyss_script_monsters}",
                    abyss_script_all.len()
                );
                let mut monster_only_filter = CardSearchFilter::default();
                monster_only_filter.sanitize_for_category(CorpusCategoryFilter::Monster);
                let (_, monster_arch_opts) =
                    crate::components::filter_panel::match_archetype_options_in_context(
                        full_index,
                        None,
                        "Abyss Script",
                        &monster_only_filter,
                        50,
                    );
                let abyss_script_monster_cnt = monster_arch_opts
                    .iter()
                    .find_map(|&(name, cnt)| (name == "Abyss Script").then_some(cnt));
                assert_eq!(
                    abyss_script_monster_cnt,
                    Some(expected_abyss_script_monsters)
                );

                // When Category: Traps is active, an archetype with 0 traps (e.g. Superheavy Samurai) is excluded
                // and sanitize_filter resets Category: Traps -> All when Dark Magician Girl is removed.
                let zero_trap_arch = if !full_index
                    .cards_in_archetype("Superheavy Samurai")
                    .iter()
                    .any(|c| c.card_type.is_trap())
                {
                    "Superheavy Samurai".to_string()
                } else {
                    all_arch_opts
                        .iter()
                        .find_map(|&(name, cnt)| {
                            (cnt >= 10
                                && !full_index
                                    .cards_in_archetype(name)
                                    .iter()
                                    .any(|c| c.card_type.is_trap()))
                            .then(|| name.to_string())
                        })
                        .expect(
                            "corpus must contain at least one trap-free archetype with >= 10 cards",
                        )
                };
                let expected_zero_trap_cnt = full_index.cards_in_archetype(&zero_trap_arch).len();
                assert!(expected_zero_trap_cnt >= 10);
                if zero_trap_arch == "Superheavy Samurai" {
                    assert!(
                        expected_zero_trap_cnt >= 47,
                        "Expected >= 47 Superheavy Samurai cards, got {expected_zero_trap_cnt}"
                    );
                }

                let mut trap_only_filter = CardSearchFilter::default();
                trap_only_filter.sanitize_for_category(CorpusCategoryFilter::Trap);
                let (_, trap_arch_opts) =
                    crate::components::filter_panel::match_archetype_options_in_context(
                        full_index,
                        None,
                        &zero_trap_arch,
                        &trap_only_filter,
                        50,
                    );
                assert!(
                    !trap_arch_opts
                        .iter()
                        .any(|&(name, _)| name == zero_trap_arch),
                    "Trap-free archetype '{zero_trap_arch}' must be excluded when Category: Traps is active"
                );

                // Scoped PoolCapabilities hides Traps for zero-trap archetypes and sanitizes
                // incompatible Category: Traps when Dark Magician Girl is removed
                let mut dmg_shs = CardSearchFilter::default();
                dmg_shs.add_archetype("Dark Magician Girl");
                dmg_shs.add_archetype(&zero_trap_arch);
                dmg_shs.sanitize_for_category(CorpusCategoryFilter::Trap);
                let union_caps =
                    crate::components::filter_panel::PoolCapabilities::for_filter_context(
                        Some(full_index),
                        None,
                        &dmg_shs,
                        crate::components::filter_panel::PoolCapabilities::all(),
                    );
                assert!(union_caps.has_traps);

                // Removing Dark Magician Girl leaves only the trap-free archetype,
                // so sanitize_filter resets Category: Traps to All and yields all its cards instead of 0
                dmg_shs.remove_archetype("Dark Magician Girl");
                let shs_caps =
                    crate::components::filter_panel::PoolCapabilities::for_filter_context(
                        Some(full_index),
                        None,
                        &dmg_shs,
                        crate::components::filter_panel::PoolCapabilities::all(),
                    );
                assert!(!shs_caps.has_traps);
                assert!(!shs_caps.supports_category(CorpusCategoryFilter::Trap));
                shs_caps.sanitize_filter(&mut dmg_shs, Some(full_index), None);
                assert_eq!(dmg_shs.category, CorpusCategoryFilter::All);
                let (shs_cnt, _) = full_index.filter_cards("", &dmg_shs, usize::MAX);
                assert_eq!(shs_cnt, expected_zero_trap_cnt);
            }
        }
    }

    fn verify_main_deck_vs_extra_deck_related_groups_pills_sandbox_and_filter_panel(
        full_index: &CardIndex,
    ) {
        use crate::components::filter_panel::PoolCapabilities;
        use crate::components::psct_inspector::{
            active_query_for_entity_in_text, active_query_for_entity_in_text_with_step_context,
            active_query_for_entity_in_text_with_step_context_and_cost,
            annotate_step_subject_leaves, deck_zone_scope_for_visual_step,
        };
        use crate::requirements::{
            query_deck_scope_suffix, query_references_archetype, strip_deck_scope_suffix,
        };
        use ygo_psct_core::query::{CardCategoryFilter, DeckZoneScope};
        use ygo_psct_core::types::{EntitySpan, Race};
        type Corp = CorpusCategoryFilter;

        let is_ed = |c: &CardSummary| CardType::from_bits_retain(c.card_type_bits).is_extra_deck();
        let is_pend = |c: &CardSummary| CardType::from_bits_retain(c.card_type_bits).is_pendulum();
        let pool_satisfies_scope = |pool: &[CardSummary], sc: DeckZoneScope, c2h: bool| match sc {
            DeckZoneScope::Any => true,
            DeckZoneScope::MainDeckOnly => pool.iter().all(|c| !is_ed(c)),
            DeckZoneScope::FaceDownExtraDeckOnly => pool.iter().all(is_ed),
            DeckZoneScope::FaceUpExtraDeckOnly => {
                pool.iter().all(|c| is_pend(c) && (!c2h || !is_ed(c)))
            }
            DeckZoneScope::ExtraDeckOnly => pool.iter().all(|c| is_ed(c) || is_pend(c)),
        };

        let audit_card_sync = |cid: u32| -> (
            ygo_psct_core::types::CardDocument,
            Vec<ResolvedRequirementSet>,
            usize,
        ) {
            let card = full_index.get_card(cid).unwrap();
            let doc = compile_card(card, Some(full_index));
            let reqs = build_resolved_requirements(card, &doc, full_index);
            for r in &reqs {
                let t = format_friendly_group_title(&r.label);
                let qs = query_deck_scope_suffix(&r.query);
                assert!(
                    !(t.ends_with(" (Main Deck)") || qs == " (Main Deck)")
                        || r.cards.iter().all(|c| !is_ed(c)),
                    "{cid} Main Deck leak: {t:?}"
                );
                assert!(
                    !(t.ends_with(" (Extra Deck)") || qs == " (Extra Deck)")
                        || r.cards.iter().all(is_ed),
                    "{cid} Extra Deck leak: {t:?}"
                );
                assert!(
                    !t.ends_with(" (Face-up Extra Deck)") || r.cards.iter().all(is_pend),
                    "{cid} Face-up Extra Deck leak: {t:?}"
                );
                let base_t = strip_deck_scope_suffix(&t);
                if base_t != t
                    && !matches!(
                        &r.query,
                        CardQuery::Category(
                            CardCategoryFilter::MainDeckMonster
                                | CardCategoryFilter::ExtraDeckMonster
                                | CardCategoryFilter::MainDeckCard
                        )
                    )
                {
                    assert!(
                        reqs.iter().any(|o| {
                            o.label != r.label
                                && strip_deck_scope_suffix(&format_friendly_group_title(&o.label))
                                    == base_t
                        }),
                        "{cid} orphan disambiguated group {t:?}"
                    );
                }
            }
            for ann in doc.all_entities() {
                if !matches!(
                    ann.entity,
                    EntitySpan::Archetype { .. } | EntitySpan::Requirement { .. }
                ) {
                    continue;
                }
                let is_self = matches!(
                    &ann.entity,
                    EntitySpan::Archetype { name, .. } if name.eq_ignore_ascii_case(&card.name)
                );
                if ygo_psct_core::db::is_negative_or_excluded_card_reference(
                    &doc.raw_text,
                    ann.span,
                ) || (is_self
                    && ygo_psct_core::db::is_restriction_self_reference(&doc.raw_text, ann.span))
                {
                    continue;
                }
                if let Some(act) = active_query_for_entity_in_text(
                    &ann.entity,
                    &doc.raw_text,
                    ann.span,
                    Some(full_index),
                ) {
                    let act_base =
                        strip_deck_scope_suffix(&format_friendly_group_title(&act.label))
                            .to_string();
                    if reqs.iter().any(|r| {
                        let rf = format_friendly_group_title(&r.label);
                        let rb = strip_deck_scope_suffix(&rf);
                        rb == act_base
                            || rb
                                .strip_prefix(&act_base)
                                .is_some_and(|s| s.starts_with(" (except "))
                    }) {
                        let exp =
                            expand_requirements_for_drawer(card.id, &reqs, Some(&act), full_index);
                        assert!(
                            exp.first().is_some_and(|h| !h.cards.is_empty())
                                && exp.len() == reqs.len(),
                            "{cid}"
                        );
                        if full_index.has_any_match(&act.query) {
                            let head = exp.first().unwrap();
                            let act_scope = query_deck_scope_suffix(&act.query);
                            if act_scope == " (Main Deck)" {
                                assert!(
                                    head.cards.iter().all(|c| !is_ed(c)),
                                    "{cid} inline Main Deck leak: {act:?}"
                                );
                            } else if act_scope == " (Extra Deck)" {
                                assert!(
                                    head.cards.iter().all(|c| is_ed(c) || is_pend(c)),
                                    "{cid} inline Extra Deck leak: {act:?}"
                                );
                            }
                        }
                    }
                }
            }
            let mut step_promos = 0usize;
            for step in doc.all_visual_steps() {
                let sc = deck_zone_scope_for_visual_step(step);
                let c2h = ygo_psct_core::visualizer::is_visual_step_cost_to_hand(step);
                if let Some(ref sq) = step.query {
                    if sc != DeckZoneScope::Any && !matches!(sq, CardQuery::NamedCard(_)) {
                        let sq_cards: Vec<CardSummary> = full_index
                            .evaluate_query(sq)
                            .into_iter()
                            .map(CardSummary::from)
                            .collect();
                        assert!(
                            pool_satisfies_scope(&sq_cards, sc, c2h),
                            "{cid} step query {sq:?} violated {sc:?}"
                        );
                    }
                }
                for leaf in annotate_step_subject_leaves(
                    &step.subject_label,
                    step.query.as_ref(),
                    full_index,
                ) {
                    if matches!(
                        &leaf.entity,
                        EntitySpan::Archetype { name, .. }
                            if name.eq_ignore_ascii_case(&card.name)
                                || ygo_psct_core::db::is_negative_or_excluded_card_reference(
                                    &step.subject_label,
                                    leaf.span,
                                )
                    ) {
                        continue;
                    }
                    let Some(act) = active_query_for_entity_in_text_with_step_context_and_cost(
                        &leaf.entity,
                        &step.subject_label,
                        leaf.span,
                        sc,
                        c2h,
                        step.query.as_ref(),
                        Some(full_index),
                    ) else {
                        continue;
                    };
                    let exp =
                        expand_requirements_for_drawer(card.id, &reqs, Some(&act), full_index);
                    if full_index.has_any_match(&act.query) {
                        let head = exp.first().unwrap();
                        let act_scope = query_deck_scope_suffix(&act.query);
                        if act_scope == " (Main Deck)" {
                            assert!(
                                head.cards.iter().all(|c| !is_ed(c)),
                                "{cid} step promoted Extra Deck cards for Main Deck query {act:?}"
                            );
                        } else if act_scope == " (Extra Deck)" {
                            assert!(
                                head.cards.iter().all(|c| {
                                    is_ed(c)
                                        || (sc != DeckZoneScope::FaceDownExtraDeckOnly
                                            && is_pend(c))
                                }),
                                "{cid} step promoted non-Extra-Deck cards for Extra Deck query {act:?}"
                            );
                        }
                    }
                    match &leaf.entity {
                        EntitySpan::Archetype { name, setcode, .. } => {
                            let act_scope = query_deck_scope_suffix(&act.query);
                            let has_compatible_arch = reqs.iter().any(|r| {
                                crate::components::requirement_drawer::query_mentions_archetype_or_setcode(
                                    &r.query, name, *setcode,
                                ) && (act_scope.is_empty()
                                    || (act_scope == " (Main Deck)"
                                        && r.cards.iter().all(|c| !is_ed(c)))
                                    || (act_scope == " (Extra Deck)"
                                        && r.cards.iter().all(|c| {
                                            is_ed(c)
                                                || (sc != DeckZoneScope::FaceDownExtraDeckOnly
                                                    && is_pend(c))
                                        })))
                            });
                            if has_compatible_arch
                                && !matches!(act.query, CardQuery::Except(..))
                                && full_index.has_any_match(&act.query)
                            {
                                assert_eq!(exp.len(), reqs.len(), "{cid} duplicate step group");
                            }
                            if let Some(head) = exp.first() {
                                if step.query.is_some()
                                    && reqs.iter().any(|r| r.label == head.label)
                                {
                                    step_promos += 1;
                                }
                            }
                        }
                        EntitySpan::Requirement {
                            query: leaf_query, ..
                        } => {
                            assert!(
                                full_index
                                    .evaluate_query(&act.query)
                                    .into_iter()
                                    .all(|c| leaf_query.matches(c, full_index)),
                                "{cid} step hijacked requirement leaf"
                            );
                            if step.query.is_some() {
                                step_promos += 1;
                            }
                        }
                        _ => {}
                    }
                }
            }
            (doc, reqs, step_promos)
        };

        // 1. Main-Deck-only equivalence classes: destination, duel-origin, cost-to-hand, and past-tense `added` / `revealed`
        for cid in [
            35419032u32,
            80959027,
            53116300,
            18616294,
            71771004,
            50073633,
            71203602,
        ] {
            let (_, reqs, _) = audit_card_sync(cid);
            let non_named: Vec<_> = reqs
                .iter()
                .filter(|r| {
                    !r.label.starts_with("Material Filter:")
                        && !matches!(r.query, CardQuery::NamedCard(_) | CardQuery::Or(_))
                })
                .collect();
            assert!(
                !non_named.is_empty()
                    && non_named.iter().all(|r| r.cards.iter().all(|c| !is_ed(c))),
                "{cid} leaked Extra Deck cards: {reqs:?}"
            );
        }

        // 2. Scope collision, Pendulum fallback, multi-step/Cost/Target step promotion, and `non-"Archetype"` equivalence table
        let (_, quem_reqs, _) = audit_card_sync(45883110);
        assert!(
            quem_reqs.iter().any(|r| {
                !matches!(r.query, CardQuery::NamedCard(_)) && r.cards.iter().all(|c| !is_ed(c))
            }) && quem_reqs.iter().any(|r| r.cards.iter().any(is_ed))
        );
        for (cid, expected_title, expect_ed, check_self_excl) in [
            (30286474u32, "\"Gouki\" Monsters (Main Deck)", false, false),
            (75215744u32, "\"Gunkan\" Monsters", true, false),
            (21293424u32, "\"Gunkan\" Monsters", true, false),
            (97769122u32, "\"Number\" Monsters", true, false),
            (897409u32, "\"Number\" Monsters", true, false),
            (
                80570228u32,
                "\"Six Samurai\" Monsters (Extra Deck)",
                true,
                false,
            ),
            (
                16968936u32,
                "\"Six Samurai\" Monsters (Extra Deck)",
                true,
                false,
            ),
            (62481203u32, "\"Trickstar\" Monsters", true, false),
            (77913594u32, "\"Exosister\" Cards", false, true),
            (
                50596425u32,
                "\"Nekroz\" Monsters (Face-up Extra Deck)",
                false,
                false,
            ),
            (98229575u32, "\"U.A.\" Monsters", false, true),
            (32785578u32, "non-\"Labrynth\" Normal Traps", false, false),
            (
                7548747u32,
                "non-\"Magistus\" Fusion or Synchro or Xyz or Link Monsters",
                true,
                false,
            ),
        ] {
            let (doc, reqs, _) = audit_card_sync(cid);
            let grp = reqs
                .iter()
                .find(|r| {
                    if cid == 75215744 {
                        query_references_archetype(&r.query, "Gunkan")
                    } else if cid == 21293424 {
                        query_references_archetype(&r.query, "Gunkan")
                            && r.cards
                                .iter()
                                .any(|c| CardType::from_bits_retain(c.card_type_bits).is_monster())
                    } else if cid == 77913594 {
                        query_references_archetype(&r.query, "Exosister")
                            && r.cards.iter().all(|c| !is_ed(c))
                    } else {
                        format_friendly_group_title(&r.label) == expected_title
                    }
                })
                .unwrap_or_else(|| panic!("{cid}: missing {expected_title}"));
            assert!(
                !grp.cards.is_empty()
                    && grp.cards.iter().all(|c| {
                        is_ed(c) == expect_ed
                            && (!check_self_excl || c.id != cid)
                            && (cid != 50596425 || is_pend(c))
                            && (!matches!(cid, 80570228 | 16968936)
                                || CardType::from_bits_retain(c.card_type_bits)
                                    .intersects(CardType::SYNCHRO))
                    }),
                "{cid}"
            );
            if check_self_excl {
                assert!(
                    doc.all_visual_steps().into_iter().all(|st| {
                        st.query.as_ref().is_none_or(|sq| {
                            full_index.evaluate_query(sq).iter().all(|c| c.id != cid)
                        })
                    }),
                    "{cid} VisualStep.query retained self"
                );
            }
        }
        for (cid, arch_hint) in [
            (20934852u32, "Marincess"),
            (94207108u32, "Marincess"),
            (15635751u32, "Artorigus"),
            (40164421u32, "Lightsworn"),
            (36492575u32, "Marincess"),
            (58083496u32, "Odd-Eyes"),
            (30998403u32, "D/D"),
            (52553471u32, "Elemental HERO"),
        ] {
            let (doc, _, _) = audit_card_sync(cid);
            let has_ed_step = doc.all_visual_steps().into_iter().any(|st| {
                let sc = deck_zone_scope_for_visual_step(st);
                let c2h = ygo_psct_core::visualizer::is_visual_step_cost_to_hand(st);
                st.query.as_ref().is_some_and(|sq| {
                    full_index
                        .evaluate_query(sq)
                        .iter()
                        .any(|c| c.card_type.is_extra_deck())
                }) || annotate_step_subject_leaves(&st.subject_label, st.query.as_ref(), full_index)
                    .into_iter()
                    .filter_map(|lf| {
                        matches!(&lf.entity, EntitySpan::Archetype { name, .. } if name.eq_ignore_ascii_case(arch_hint))
                            .then(|| {
                                active_query_for_entity_in_text_with_step_context_and_cost(
                                    &lf.entity,
                                    &st.subject_label,
                                    lf.span,
                                    sc,
                                    c2h,
                                    st.query.as_ref(),
                                    Some(full_index),
                                )
                            })
                            .flatten()
                    })
                    .any(|act| {
                        full_index
                            .evaluate_query(&act.query)
                            .iter()
                            .any(|c| c.card_type.is_extra_deck())
                    })
            });
            assert!(has_ed_step, "{cid} lost Extra Deck step matches");
        }
        for cid in [58083496u32, 30998403] {
            let card = full_index.get_card(cid).unwrap();
            let doc = compile_card(card, Some(full_index));
            let pend_step = doc
                .all_visual_steps()
                .into_iter()
                .find(|st| st.summon_mechanic == ygo_psct_core::types::SummonMechanic::Pendulum)
                .unwrap();
            assert_eq!(
                pend_step.from_zones,
                vec![
                    ygo_psct_core::visualizer::DuelZone::Hand,
                    ygo_psct_core::visualizer::DuelZone::ExtraDeck,
                ]
            );
            assert_eq!(
                deck_zone_scope_for_visual_step(pend_step),
                DeckZoneScope::Any
            );
        }
        let over_fusion_doc =
            compile_card(full_index.get_card(52553471).unwrap(), Some(full_index));
        let reveal_step = over_fusion_doc
            .all_visual_steps()
            .into_iter()
            .find(|st| st.action == ygo_psct_core::visualizer::ActionKind::RevealOrLook)
            .unwrap();
        assert_eq!(
            reveal_step.from_zones,
            vec![
                ygo_psct_core::visualizer::DuelZone::Hand,
                ygo_psct_core::visualizer::DuelZone::Deck,
                ygo_psct_core::visualizer::DuelZone::ExtraDeck,
            ]
        );
        assert_eq!(
            deck_zone_scope_for_visual_step(reveal_step),
            DeckZoneScope::Any
        );

        // Bare quoted summon object (`Test Tiger` `92373006`) + drawer promotion against mixed-only groups
        let (tiger_doc, tiger_reqs, tiger_promos) = audit_card_sync(92373006);
        assert!(tiger_promos > 0);
        let gb_md_grp = tiger_reqs
            .iter()
            .find(|r| {
                query_references_archetype(&r.query, "Gladiator Beast")
                    && r.cards.iter().all(|c| !is_ed(c))
            })
            .unwrap();
        assert!(gb_md_grp
            .cards
            .iter()
            .all(|c| CardType::from_bits_retain(c.card_type_bits).is_main_deck_monster()));
        assert!(tiger_doc.all_visual_steps().into_iter().any(|st| {
            st.move_reason == Some(ygo_psct_core::visualizer::MoveReason::SpecialSummon)
                && st.query.as_ref().is_some_and(|sq| {
                    let hits = full_index.evaluate_query(sq);
                    !hits.is_empty() && hits.iter().all(|c| c.card_type.is_main_deck_monster())
                })
        }));
        let gb_sc = full_index.lookup_archetype_setcode("Gladiator Beast");
        let unscoped_gb_query = CardQuery::And(vec![
            CardQuery::Archetype {
                name: "Gladiator Beast".to_string(),
                setcode: gb_sc,
            },
            CardQuery::Category(CardCategoryFilter::Monster),
        ]);
        let mixed_only_reqs = vec![ResolvedRequirementSet {
            label: "\"Gladiator Beast\" monster".to_string(),
            query: unscoped_gb_query,
            cards: full_index
                .evaluate_query(&CardQuery::And(vec![
                    CardQuery::Archetype {
                        name: "Gladiator Beast".to_string(),
                        setcode: gb_sc,
                    },
                    CardQuery::Category(CardCategoryFilter::Monster),
                ]))
                .into_iter()
                .map(CardSummary::from)
                .collect(),
            rule_note: String::new(),
        }];
        let scoped_gb_act = crate::components::ActiveRequirementQuery {
            label: "\"Gladiator Beast\" monster (Main Deck)".to_string(),
            rule_note: String::new(),
            query: CardQuery::And(vec![
                CardQuery::Archetype {
                    name: "Gladiator Beast".to_string(),
                    setcode: gb_sc,
                },
                CardQuery::Category(CardCategoryFilter::MainDeckMonster),
            ]),
        };
        let scoped_gb_exp = expand_requirements_for_drawer(
            92373006,
            &mixed_only_reqs,
            Some(&scoped_gb_act),
            full_index,
        );
        assert!(scoped_gb_exp
            .first()
            .is_some_and(|h| !h.cards.is_empty() && h.cards.iter().all(|c| !is_ed(c))));

        // Adjunct, condition, scalar-count, and `mentions`/`lists ... as material` NPs preserve unscoped pools
        for (cid, adjunct_arch, expect_main_and_ed) in [
            (21057444u32, "Marincess", true),
            (51196805u32, "Ghostrick", true),
            (77913594u32, "Exosister", false),
            (25148255u32, "Synchron", true),
            (75047173u32, "HERO", true),
            (30875635u32, "Elemental HERO", true),
            (15313433u32, "Infernity", true),
        ] {
            let (adj_doc, adj_reqs, _) = audit_card_sync(cid);
            if expect_main_and_ed {
                assert!(
                    adj_reqs.iter().any(|r| {
                        query_references_archetype(&r.query, adjunct_arch)
                            && r.cards.iter().any(|c| !is_ed(c))
                            && r.cards.iter().any(is_ed)
                    }),
                    "{cid} lost mixed Main+Extra Deck pool for {adjunct_arch}"
                );
                assert!(
                    adj_doc.all_visual_steps().into_iter().all(|st| {
                        st.query.as_ref().is_none_or(|sq| {
                            !query_references_archetype(sq, adjunct_arch) || {
                                let hits = full_index.evaluate_query(sq);
                                hits.iter().any(|c| !c.card_type.is_extra_deck())
                                    && hits.iter().any(|c| c.card_type.is_extra_deck())
                            }
                        })
                    }),
                    "{cid} VisualStep.query over-scoped adjunct {adjunct_arch}"
                );
            }
        }
        let (gagaga_doc, gagaga_reqs, _) = audit_card_sync(12908094);
        let xyz_step = gagaga_doc
            .all_visual_steps()
            .into_iter()
            .find(|st| st.summon_mechanic == ygo_psct_core::types::SummonMechanic::Xyz)
            .unwrap();
        assert!(full_index
            .evaluate_query(xyz_step.query.as_ref().unwrap())
            .iter()
            .all(|c| c.id != 12908094));
        let dododo_xyz_ann = gagaga_doc
            .all_entities()
            .into_iter()
            .rev()
            .find(
                |ann| matches!(&ann.entity, EntitySpan::Archetype { name, .. } if name == "Dododo"),
            )
            .unwrap();
        let dododo_act = active_query_for_entity_in_text(
            &dododo_xyz_ann.entity,
            &gagaga_doc.raw_text,
            dododo_xyz_ann.span,
            Some(full_index),
        )
        .unwrap();
        let dododo_exp =
            expand_requirements_for_drawer(12908094, &gagaga_reqs, Some(&dododo_act), full_index);
        assert!(dododo_exp.first().is_some_and(|g| g.cards.is_empty()));
        for cid in [3723262u32, 49094491, 53618293] {
            let (ed_doc, _, _) = audit_card_sync(cid);
            let has_ed_req = ed_doc.all_entities().into_iter().any(|ann| {
                matches!(&ann.entity, EntitySpan::Requirement { query, .. } if {
                    let hits = full_index.evaluate_query(query);
                    !hits.is_empty() && hits.iter().all(|c| c.card_type.is_extra_deck() || c.card_type.is_pendulum())
                })
            });
            assert!(
                has_ed_req,
                "{cid} missing Extra-Deck-scoped monster requirement"
            );
        }
        for cid in [57111661u32, 14934922, 30286474] {
            let (_, _, promos) = audit_card_sync(cid);
            assert!(promos > 0, "{cid} expected VisualStep.query promotion");
        }
        let (tear_doc, tear_reqs, _) = audit_card_sync(34225426);
        assert!(
            tear_reqs
                .iter()
                .all(|r| !format_friendly_group_title(&r.label).starts_with("non-\"Tearlaments\""))
                && tear_doc.all_entities().into_iter().all(|ann| {
                    !matches!(
                        &ann.entity,
                        EntitySpan::Requirement { label, .. }
                            if format_friendly_group_title(label).starts_with("non-\"Tearlaments\"")
                    )
                })
        );

        // Contradictory step_query falls back to step_zone_scope while compatible Requirement adopts step_query
        let maliss_sc = full_index.lookup_archetype_setcode("Maliss");
        let contradicting_sq = CardQuery::And(vec![
            CardQuery::Archetype {
                name: "Maliss".to_string(),
                setcode: maliss_sc,
            },
            CardQuery::Category(CardCategoryFilter::MainDeckMonster),
        ]);
        let ignored_act = active_query_for_entity_in_text_with_step_context(
            &EntitySpan::Archetype {
                name: "Maliss".to_string(),
                setcode: maliss_sc,
                category_suffix: "card".to_string(),
            },
            "\"Maliss\"",
            ygo_psct_core::types::Span::new(0, 8),
            DeckZoneScope::ExtraDeckOnly,
            Some(&contradicting_sq),
            Some(full_index),
        )
        .unwrap();
        assert!(full_index
            .evaluate_query(&ignored_act.query)
            .into_iter()
            .all(|c| c.card_type.is_extra_deck()));
        let req_excl_sq = CardQuery::Except(
            Box::new(CardQuery::And(vec![
                CardQuery::Race(Race::WARRIOR.bits()),
                CardQuery::Category(CardCategoryFilter::MainDeckMonster),
            ])),
            Box::new(CardQuery::NamedCard(32807846)),
        );
        assert_eq!(
            active_query_for_entity_in_text_with_step_context(
                &EntitySpan::Requirement {
                    label: "Warrior monster".to_string(),
                    query: CardQuery::And(vec![
                        CardQuery::Race(Race::WARRIOR.bits()),
                        CardQuery::Category(CardCategoryFilter::Monster),
                    ]),
                },
                "Warrior monster",
                ygo_psct_core::types::Span::new(0, 15),
                DeckZoneScope::MainDeckOnly,
                Some(&req_excl_sq),
                Some(full_index),
            )
            .unwrap()
            .query,
            req_excl_sq
        );

        // 3. `/studio` Sandbox table-driven equivalence classes
        let make_sandbox = |desc: &str| CardData {
            id: 0,
            alias: 0,
            conditional_alias: None,
            name: "Sandbox Card".to_string(),
            card_type: CardType::SPELL,
            atk: 0,
            def: 0,
            level: 0,
            race: Race::empty(),
            attribute: Attribute::empty(),
            setcode: 0,
            desc: desc.to_string(),
            art: None,
            release_date: 0,
        };
        for (desc, mode) in [
            (
                "Special Summon 1 non-\"Dark Magician\" Spellcaster monster from your Deck.",
                "main_only",
            ),
            (
                "Add 1 non-\"Dark Magician\" Spellcaster monster that mentions \"Dark Magician\" from your Deck to your hand.",
                "main_only",
            ),
            (
                "You can reveal your entire hand, and if you revealed a card that mentions \"Fallen of Albaz\", draw 1 card.",
                "main_only",
            ),
            (
                "Special Summon 1 \"Heroic\" or non-\"Heroic\" Level 4 Warrior monster from your Deck.",
                "main_only",
            ),
            (
                "Reveal 1 \"Blue-Eyes\" monster in your hand, then Special Summon that revealed \"Blue-Eyes\" monster.",
                "main_only",
            ),
            (
                "Reveal 1 card in your Extra Deck, and if you revealed a \"Blue-Eyes\" monster, draw 1 card.",
                "extra_only",
            ),
            (
                "Reveal 1 \"Blue-Eyes\" monster in your Extra Deck, then send that revealed \"Blue-Eyes\" monster to the GY.",
                "extra_only",
            ),
            (
                "Target 1 Special Summoned \"Blue-Eyes\" monster or 1 Tribute Summoned \"Dark Magician\" monster you control; destroy it.",
                "mixed",
            ),
            (
                "Target 1 Tribute Summoned \"Dark Magician\" monster and 1 \"Blue-Eyes\" monster you control; destroy them.",
                "mixed",
            ),
            (
                "If a \"Dark Magician\" monster is sent from your hand, field, or GY to the GY: Draw 1 card.",
                "mixed",
            ),
            (
                "Target 1 monster; place it on top of the Deck, and if it is a \"Dark Magician\" monster, draw 1 card.",
                "mixed",
            ),
            (
                "Ritual Summon 1 \"Nekroz\" monster.",
                "main_only",
            ),
            (
                "Look at your opponent's hand, then banish 1 \"HERO\" monster from it.",
                "main_only",
            ),
            (
                "Add 1 \"Performapal\" monster that was face-up in your Extra Deck to your hand.",
                "pendulum_only",
            ),
            (
                "Xyz Summon 1 \"Gagaga\" monster.",
                "extra_only",
            ),
            (
                "Fusion Summon 1 \"HERO\" monster.",
                "extra_only",
            ),
            (
                "Special Summon 1 \"Code Talker\" monster from your Deck.",
                "impossible",
            ),
            (
                "Target 1 \"Shaddoll\" monster that was not Special Summoned from the Extra Deck; destroy it.",
                "mixed",
            ),
            (
                "If a \"HERO\" monster that was not Special Summoned from the Extra Deck attacks: Draw 1 card.",
                "mixed",
            ),
            (
                "Target 1 Level 4 monster that was not Special Summoned from the Deck; destroy it.",
                "mixed",
            ),
            (
                "Target 1 \"Dark Magician\" monster that is not in your Deck; destroy it.",
                "mixed",
            ),
            (
                "Target 1 \"Six Samurai\" monster that was not Synchro Summoned; destroy it.",
                "mixed",
            ),
            (
                "Special Summon 1 \"Monarch\" monster from your Extra Deck.",
                "impossible",
            ),
            (
                "Add 1 Link Monster from your Deck to your hand.",
                "impossible",
            ),
            (
                "Add 1 \"Sky Striker Ace\" Link Monster from your Deck to your hand.",
                "impossible",
            ),
            (
                "Special Summon 1 Ritual Monster from your Extra Deck.",
                "impossible",
            ),
        ] {
            let sb = make_sandbox(desc);
            let sb_doc = compile_card(&sb, Some(full_index));
            let sb_reqs = build_resolved_requirements(&sb, &sb_doc, full_index);
            let mut sb_titles = std::collections::HashSet::new();
            assert!(
                sb_reqs
                    .iter()
                    .all(|g| sb_titles.insert(format_friendly_group_title(&g.label))),
                "{desc:?} duplicate titles: {sb_reqs:?}"
            );
            let dyn_reqs: Vec<_> = sb_reqs
                .iter()
                .filter(|g| !matches!(g.query, CardQuery::NamedCard(_)))
                .collect();
            match mode {
                "main_only" => assert!(
                    !dyn_reqs.is_empty()
                        && dyn_reqs
                            .iter()
                            .all(|g| !g.cards.is_empty() && g.cards.iter().all(|c| !is_ed(c))),
                    "{desc:?}: {sb_reqs:?}"
                ),
                "extra_only" => assert!(
                    dyn_reqs.len() == 1
                        && !dyn_reqs[0].cards.is_empty()
                        && dyn_reqs[0].cards.iter().all(is_ed),
                    "{desc:?}: {sb_reqs:?}"
                ),
                "pendulum_only" => assert!(
                    dyn_reqs.len() == 1
                        && dyn_reqs
                            .first()
                            .is_some_and(|g| !g.cards.is_empty() && g.cards.iter().all(is_pend)),
                    "{desc:?}: {sb_reqs:?}"
                ),
                "mixed" => assert!(
                    dyn_reqs
                        .iter()
                        .any(|g| g.cards.iter().any(|c| !is_ed(c)) && g.cards.iter().any(is_ed)),
                    "{desc:?}: {sb_reqs:?}"
                ),
                _ => assert!(sb_reqs.is_empty(), "{desc:?}: {sb_reqs:?}"),
            }
        }

        let cmp_equip_sb = make_sandbox(
            "Special Summon 1 monster with the same Level as a monster equipped to this card.",
        );
        let cmp_equip_doc = compile_card(&cmp_equip_sb, Some(full_index));
        assert_eq!(
            cmp_equip_doc.all_visual_steps()[0].from_zones,
            vec![ygo_psct_core::visualizer::DuelZone::Hand]
        );
        for eq_cid in [20934852u32, 94207108, 2896663] {
            let eq_doc = compile_card(full_index.get_card(eq_cid).unwrap(), Some(full_index));
            assert!(
                eq_doc.all_visual_steps().into_iter().any(|st| {
                    st.move_reason == Some(ygo_psct_core::visualizer::MoveReason::SpecialSummon)
                        && st.from_zones == vec![ygo_psct_core::visualizer::DuelZone::SpellTrapZone]
                }),
                "{eq_cid} expected SpellTrapZone Special Summon source"
            );
        }

        // 4. `CardFilterPanelView` & `PoolCapabilities`: Toon Extra Deck (`71808988`), Ritual Effect/tautological frames, & 0-card setcode scoping
        let default_f = CardSearchFilter::default();
        let (_, gran_reqs, _) = audit_card_sync(24915933);
        let despia_caps = PoolCapabilities::from_summaries(
            &gran_reqs
                .iter()
                .find(|g| format_friendly_group_title(&g.label) == "\"Despia\" Monsters")
                .unwrap()
                .cards,
        );
        assert_eq!(
            despia_caps.effective_monster_frame_options(&default_f),
            vec![(CardType::FUSION, "Fusion"), (CardType::SYNCHRO, "Synchro"),]
        );
        assert!(despia_caps
            .effective_monster_ability_options(&default_f)
            .is_empty());

        let (_, prep_reqs, _) = audit_card_sync(96729612);
        let prep_caps = PoolCapabilities::from_summaries(
            &prep_reqs
                .iter()
                .find(|g| {
                    format_friendly_group_title(&g.label) == "Level 7 or lower Ritual Monsters"
                })
                .unwrap()
                .cards,
        );
        assert!(prep_caps
            .frame_mask
            .contains(CardType::RITUAL | CardType::EFFECT));
        assert_eq!(
            prep_caps.effective_monster_frame_options(&default_f),
            vec![
                (CardType::EFFECT, "Effect"),
                (CardType::PENDULUM, "Pendulum"),
            ]
        );

        let mut browse_ed = CardSearchFilter::default();
        browse_ed.set_ability(Some(CardType::TOON));
        browse_ed.sanitize_for_category(Corp::ExtraDeck);
        let browse_ed_caps = PoolCapabilities::for_filter_context(
            Some(full_index),
            None,
            &browse_ed,
            PoolCapabilities::all(),
        );
        browse_ed_caps.sanitize_filter(&mut browse_ed, Some(full_index), None);
        assert_eq!(
            browse_ed_caps.ability_mask,
            CardType::TUNER | CardType::TOON
        );
        assert_eq!(
            browse_ed_caps.effective_monster_ability_options(&browse_ed),
            CardSearchFilter::TUNER_TOON_ABILITY_OPTIONS
        );
        assert_eq!(browse_ed.card_type_mask, CardType::TOON);
        let (_, ed_toon_hits) = full_index.filter_cards("", &browse_ed, 10);
        assert!(
            !ed_toon_hits.is_empty() && ed_toon_hits.iter().any(|c| c.id == 71808988),
            "ExtraDeck + Toon must return Blue-Eyes Toon Ultimate Dragon (71808988)"
        );

        let mut megalith = CardSearchFilter::default();
        megalith.sanitize_for_category(Corp::MainDeckMonster);
        megalith.set_frame(Some(CardType::EFFECT));
        megalith.add_archetype("Megalith");
        let meg_caps = PoolCapabilities::for_filter_context(
            Some(full_index),
            None,
            &megalith,
            PoolCapabilities::all(),
        );
        meg_caps.sanitize_filter(&mut megalith, Some(full_index), None);
        assert!(
            megalith.category == Corp::MainDeckMonster
                && megalith.card_type_mask == CardType::EFFECT
                && full_index.filter_cards("", &megalith, 1).0 > 0
        );

        for cat in [Corp::MainDeckMonster, Corp::ExtraDeck] {
            let mut ex_f = CardSearchFilter::default();
            ex_f.sanitize_for_category(cat);
            ex_f.add_archetype("Exosister");
            let ex_caps = PoolCapabilities::for_filter_context(
                Some(full_index),
                None,
                &ex_f,
                PoolCapabilities::all(),
            );
            assert!(
                ex_caps.effective_monster_frame_options(&ex_f).is_empty(),
                "Exosister Card Browser {cat:?} leaked tautological frame options"
            );
        }

        let mut zero_arch_md = CardSearchFilter::default();
        zero_arch_md.sanitize_for_category(Corp::MainDeckMonster);
        zero_arch_md.add_archetype("Ars Magna");
        let zero_md_caps = PoolCapabilities::for_filter_context(
            Some(full_index),
            None,
            &zero_arch_md,
            PoolCapabilities::all(),
        );
        assert!(!zero_md_caps
            .frame_mask
            .intersects(CardType::FUSION | CardType::SYNCHRO | CardType::XYZ | CardType::LINK));

        for cat in [Corp::MainDeckMonster, Corp::ExtraDeck] {
            let mut base_f = CardSearchFilter::default();
            base_f.sanitize_for_category(cat);
            if cat == Corp::ExtraDeck {
                let ed_frames: Vec<CardType> = base_f
                    .visible_monster_frame_options()
                    .iter()
                    .map(|&(f, _)| f)
                    .collect();
                assert!(
                    !ed_frames.contains(&CardType::NORMAL)
                        && !ed_frames.contains(&CardType::RITUAL)
                );
            }
            let caps = PoolCapabilities::for_filter_context(
                Some(full_index),
                None,
                &base_f,
                PoolCapabilities::all(),
            );
            for &(attr, lbl) in Attribute::ALL_ATTRIBUTES {
                if caps.attribute_mask.contains(attr) {
                    let mut f = base_f.clone();
                    f.set_attribute(Some(attr));
                    assert!(full_index.filter_cards("", &f, 1).0 > 0, "{cat:?} {lbl}");
                }
            }
            for &(race, lbl) in Race::ALL_RACES {
                if caps.race_mask.contains(race) {
                    let mut f = base_f.clone();
                    f.set_race(Some(race));
                    assert!(full_index.filter_cards("", &f, 1).0 > 0, "{cat:?} {lbl}");
                }
            }
            for (frame, lbl) in caps.effective_monster_frame_options(&base_f) {
                let mut f = base_f.clone();
                f.set_frame(Some(frame));
                assert!(full_index.filter_cards("", &f, 1).0 > 0, "{cat:?} {lbl}");
            }
            for (ab, lbl) in caps.effective_monster_ability_options(&base_f) {
                let mut f = base_f.clone();
                f.set_ability(Some(ab));
                assert!(full_index.filter_cards("", &f, 1).0 > 0, "{cat:?} {lbl}");
            }
        }
    }
}
