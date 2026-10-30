pub mod app;
pub mod bridge;
pub mod components;
pub mod requirements;

pub use crate::app::{
    CorpusCategoryFilter, RequirementPresetKey, Route, SandboxPresetKey, WorkspaceTab,
};
pub use crate::components::psct_inspector::active_query_for_entity;
pub use crate::components::requirement_drawer::{
    expand_requirements_for_drawer, format_friendly_group_title,
};
pub use crate::requirements::{build_resolved_requirements, CardSummary, ResolvedRequirementSet};

use serde::Serialize;
use wasm_bindgen::prelude::*;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::query::CardQuery;
use ygo_psct_core::rate_limiter::MAX_PAGE_DOWNLOAD_CARDS;
use ygo_psct_core::svg_card::{compute_card_svg_layout, CardSvgLayout};
use ygo_psct_core::types::{Attribute, Block, CardData, CardDocument, CardType, Race};
use ygo_psct_core::visualizer::VisualStep;
use ygo_psct_core::{compile_card, compile_card_text};

/// Mounts the declarative Dioxus web application onto `#app` in the browser DOM.
#[wasm_bindgen]
pub fn mount_dioxus_app() {
    dioxus_web::launch::launch_cfg(app::App, dioxus_web::Config::new().rootname("app"));
}

#[derive(Serialize)]
pub struct CompiledCardBundle<'a> {
    pub card: &'a CardData,
    pub card_type_bits: u32,
    pub attribute_name: &'static str,
    pub race_name: &'static str,
    pub document: CardDocument,
    pub lossless_verified: bool,
    pub reconstructed_len: usize,
    pub leaf_span_count: usize,
    pub effect_count: usize,
    pub entity_count: usize,
    pub svg_layout: CardSvgLayout,
    pub visual_steps: Vec<VisualStep>,
    pub resolved_requirements: Vec<ResolvedRequirementSet>,
}

#[wasm_bindgen]
pub struct WasmPsctEngine {
    index: CardIndex,
}

impl Default for WasmPsctEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl WasmPsctEngine {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            index: CardIndex::builtin_demo_index(),
        }
    }

    /// Loads a binary `cards-index.bin` snapshot into WASM memory, replacing the built-in starter index.
    pub fn load_index_bytes(&mut self, bytes: &[u8]) -> Result<usize, JsValue> {
        let loaded = CardIndex::from_bincode_bytes(bytes)
            .map_err(|e| JsValue::from_str(&format!("Failed to decode cards-index.bin: {e}")))?;
        let count = loaded.cards().len();
        self.index = loaded;
        Ok(count)
    }

    pub fn card_count(&self) -> usize {
        self.index.cards().len()
    }

    /// Searches cards by fuzzy card-name matching and returns a ranked JSON array of `CardSummary`
    /// capped to `MAX_PAGE_DOWNLOAD_CARDS` (256) per page.
    pub fn search_cards_json(&self, query: &str, limit: usize) -> String {
        let max = if limit == 0 {
            MAX_PAGE_DOWNLOAD_CARDS
        } else {
            limit.min(MAX_PAGE_DOWNLOAD_CARDS)
        };
        let (_, matched) = self.index.search_cards_by_name(query, None, max);
        let results: Vec<CardSummary> = matched.into_iter().map(CardSummary::from).collect();
        serde_json::to_string(&results).unwrap_or_else(|_| "[]".to_string())
    }

    /// Returns the O(1) `ArtPointer` (`{ chunk_id, offset, length }`) for a card as JSON.
    pub fn get_art_pointer_json(&self, card_id: u32) -> String {
        let ptr = self.index.get_card(card_id).and_then(|c| c.art);
        serde_json::to_string(&ptr).unwrap_or_else(|_| "null".to_string())
    }

    /// Compiles a card by its 8-digit Passcode and returns the full `CompiledCardBundle` JSON.
    pub fn compile_card_by_id_json(
        &self,
        card_id: u32,
        art_url: Option<String>,
    ) -> Result<String, JsValue> {
        let card = self
            .index
            .get_card(card_id)
            .ok_or_else(|| JsValue::from_str(&format!("Card ID {card_id} not found")))?;
        let doc = compile_card(card, Some(&self.index));
        let bundle = build_compiled_bundle(card, doc, art_url.as_deref(), &self.index);
        serde_json::to_string(&bundle).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Compiles arbitrary custom PSCT text live and returns a `CompiledCardBundle` JSON.
    pub fn compile_custom_text_json(
        &self,
        name: &str,
        raw_text: &str,
        card_type_bits: u32,
        level: u32,
        atk: i32,
        def: i32,
    ) -> String {
        let card_type = CardType::from_bits_truncate(card_type_bits);
        let synthetic_card = CardData {
            id: 99999999,
            alias: 0,
            conditional_alias: None,
            name: if name.trim().is_empty() {
                "Custom PSCT Card".to_string()
            } else {
                name.to_string()
            },
            card_type,
            atk,
            def,
            level,
            race: Race::SPELLCASTER,
            attribute: Attribute::DARK,
            setcode: 0,
            desc: raw_text.to_string(),
            art: None,
        };
        let doc = compile_card_text(raw_text, Some(card_type), Some(&self.index));
        let bundle = build_compiled_bundle(&synthetic_card, doc, None, &self.index);
        serde_json::to_string(&bundle).unwrap_or_else(|_| "{}".to_string())
    }

    /// Evaluates a serialized `CardQuery` JSON against the in-memory `CardIndex`.
    pub fn evaluate_query_json(&self, query_json: &str) -> Result<String, JsValue> {
        let query: CardQuery = serde_json::from_str(query_json)
            .map_err(|e| JsValue::from_str(&format!("Invalid CardQuery JSON: {e}")))?;
        let cards = self.evaluate_query_summaries(&query);
        serde_json::to_string(&cards).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Returns all cards in the index that mention `card_id` (`EntitySpan::Card`), enforcing *The Eye of Timaeus* rule.
    pub fn query_mentions_card_json(&self, card_id: u32) -> String {
        let cards = self.evaluate_query_summaries(&CardQuery::MentionsCard(card_id));
        serde_json::to_string(&cards).unwrap_or_else(|_| "[]".to_string())
    }

    /// Returns all cards in the index belonging to the given archetype.
    pub fn query_archetype_json(&self, name: &str, setcode: Option<u16>) -> String {
        let cards = self.evaluate_query_summaries(&CardQuery::Archetype {
            name: name.to_string(),
            setcode,
        });
        serde_json::to_string(&cards).unwrap_or_else(|_| "[]".to_string())
    }
}

impl WasmPsctEngine {
    fn evaluate_query_summaries(&self, query: &CardQuery) -> Vec<CardSummary> {
        self.index
            .evaluate_query(query)
            .into_iter()
            .map(CardSummary::from)
            .collect()
    }
}

pub fn build_compiled_bundle<'a>(
    card: &'a CardData,
    doc: CardDocument,
    _art_url: Option<&str>,
    index: &CardIndex,
) -> CompiledCardBundle<'a> {
    let reconstructed = doc.reconstruct();
    let lossless_verified = reconstructed == doc.raw_text;
    let reconstructed_len = reconstructed.len();
    let leaf_span_count = doc.leaf_spans().len();
    let effect_count = doc
        .pendulum_blocks
        .iter()
        .chain(doc.monster_blocks.iter())
        .filter(|b| matches!(b, Block::NumberedEffect { .. }))
        .count();
    let entity_count = doc.all_entities().len();

    let svg_layout = compute_card_svg_layout(card);
    let visual_steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
    let resolved_requirements = build_resolved_requirements(card, &doc, index);

    CompiledCardBundle {
        card,
        card_type_bits: card.card_type.bits(),
        attribute_name: card.attribute.display_name(),
        race_name: card.race.display_name(),
        document: doc,
        lossless_verified,
        reconstructed_len,
        leaf_span_count,
        effect_count,
        entity_count,
        svg_layout,
        visual_steps,
        resolved_requirements,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wasm_engine_compiles_card_and_resolves_requirements() {
        let engine = WasmPsctEngine::new();
        assert!(engine.card_count() >= 18);

        let bundle_json = engine
            .compile_card_by_id_json(23020408, None)
            .expect("Soul Servant compiles");
        assert!(bundle_json.contains("Soul Servant"));
        assert!(bundle_json.contains("Cards mentioning \\\"Dark Magician\\\""));
        assert!(bundle_json.contains("\\\"Palladium\\\" monsters"));
        assert!(bundle_json.contains("svg_layout"));
        assert!(!bundle_json.contains("monsterss"));
        assert!(!bundle_json.contains("DARK monster"));
        assert!(!bundle_json.contains("Cards mentioning \\\"Soul Servant\\\""));

        let timaeus_json = engine
            .compile_card_by_id_json(1784686, None)
            .expect("The Eye of Timaeus compiles");
        assert!(timaeus_json.contains("Cost/Target Filter: \\\"Dark Magician\\\" monster"));
        assert!(!timaeus_json.contains("DARK monster"));
        assert!(!timaeus_json.contains("Cards mentioning \\\"The Eye of Timaeus\\\""));

        let cyber_core_json = engine
            .compile_card_by_id_json(23893227, None)
            .expect("Cyber Dragon Core compiles");
        assert!(cyber_core_json.contains("Resolution Filter: \\\"Cyber\\\" Spell/Trap"));
        assert!(cyber_core_json.contains("Resolution Filter: \\\"Cyber Dragon\\\" monster"));
        assert!(!cyber_core_json.contains("Dragon monster"));
        assert!(!cyber_core_json.contains("Cards mentioning \\\"Cyber Dragon Core\\\""));

        let accesscode_json = engine
            .compile_card_by_id_json(86066372, None)
            .expect("Accesscode Talker compiles");
        assert!(!accesscode_json.contains("Cards mentioning \\\"Accesscode Talker\\\""));
        assert_eq!(engine.query_mentions_card_json(86066372), "[]");

        let mentions_dm = engine.query_mentions_card_json(46986414);
        assert!(mentions_dm.contains("Soul Servant"));
        assert!(!mentions_dm.contains("The Eye of Timaeus"));
    }

    #[test]
    fn dioxus_ast_indexer_and_conjunction_frames_align_with_visual_steps() {
        let index = CardIndex::builtin_demo_index();
        for card in index.cards() {
            let doc = compile_card(card, Some(&index));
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
        let index = CardIndex::builtin_demo_index();

        // 1. MaterialLine query populated on Number 39: Utopia ("2 Level 4 monsters")
        let utopia = index.get_card(84013237).expect("Utopia exists");
        let utopia_doc = compile_card(utopia, Some(&index));
        assert!(matches!(
            utopia_doc.monster_blocks.first(),
            Some(Block::MaterialLine { query: Some(_), .. })
        ));

        // 2. Tearlaments Kitkallos deduplicates identical Archetype queries between clause and entity pass
        let kit_card = CardData {
            id: 92731385,
            alias: 0,
            conditional_alias: None,
            name: "Tearlaments Kitkallos".to_string(),
            card_type: CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
            atk: 2300,
            def: 1200,
            level: 5,
            race: Race::AQUA,
            attribute: Attribute::DARK,
            setcode: 0,
            desc: "1 \"Tearlaments\" monster + 1 Aqua monster\nIf this card is Special Summoned: You can take 1 \"Tearlaments\" card from your Deck, and either add it to your hand or send it to the GY. You can target 1 monster you control; Special Summon 1 \"Tearlaments\" monster from your hand or GY, and if you do, send the targeted monster to the GY. If this card is sent to the GY by card effect: You can send the top 5 cards of your Deck to the GY. You can only use each effect of \"Tearlaments Kitkallos\" once per turn.".to_string(),
            art: None,
        };
        let kit_doc = compile_card(&kit_card, Some(&index));
        let kit_reqs = build_resolved_requirements(&kit_card, &kit_doc, &index);
        assert_eq!(kit_reqs.len(), 2);
        assert_eq!(kit_reqs[0].label, "Resolution Filter: \"Tearlaments\" card");
        assert_eq!(
            kit_reqs[1].label,
            "Resolution Filter: \"Tearlaments\" monster"
        );

        // 3. Category-scoped MentionsCard query includes category in label and suppresses redundant un-scoped MentionsCard
        let circle = index.get_card(47222536).expect("Dark Magical Circle");
        let circle_doc = compile_card(circle, Some(&index));
        let circle_reqs = build_resolved_requirements(circle, &circle_doc, &index);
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

        // 6. Fuzzy name-only search in WasmPsctEngine::search_cards_json
        let engine = WasmPsctEngine::new();
        let sp_json = engine.search_cards_json("sp little knight", 5);
        assert!(sp_json.contains("S:P Little Knight"));
        let baronne_json = engine.search_cards_json("barone de fluer", 5);
        assert!(baronne_json.contains("Baronne de Fleur"));
        let desc_only_json = engine.search_cards_json("excavate", 10);
        assert!(!desc_only_json.contains("Pot of Prosperity"));
    }

    #[test]
    fn astrograph_sorcerer_and_corpus_selectable_entities_open_related_cards_entries() {
        let index = CardIndex::builtin_demo_index();
        let astro = index.get_card(76794549).expect("Astrograph Sorcerer");
        let astro_doc = compile_card(astro, Some(&index));
        let astro_reqs = build_resolved_requirements(astro, &astro_doc, &index);

        // 1. Default Related Cards drawer for Astrograph Sorcerer includes all 4 Dragon groups + named cards
        let default_drawer = expand_requirements_for_drawer(astro.id, &astro_reqs, None, &index);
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
                expand_requirements_for_drawer(astro.id, &astro_reqs, Some(&active_req), &index);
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

        // 3. Full 14,139-card corpus invariant: every non-Normal-Monster card in cards-index.bin
        //    has zero unresolved EntitySpan::Card { id: 0 } entities, and selecting any entity
        //    on multi-reference cards opens a non-empty Related Cards entry at index 0.
        let bin_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .unwrap()
            .join("web/public/data/cards-index.bin");
        if let Ok(bytes) = std::fs::read(&bin_path) {
            let full_index = CardIndex::from_bincode_bytes(&bytes).expect("decode cards-index.bin");
            assert!(full_index.cards().len() > 14000);

            let mut unresolved_effect_cards = Vec::new();
            for card in full_index.cards() {
                if card.card_type.contains(CardType::NORMAL) && !card.card_type.is_pendulum() {
                    continue;
                }
                let doc = compile_card(card, Some(&full_index));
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
                let doc = compile_card(c, Some(&full_index));
                let reqs = build_resolved_requirements(c, &doc, &full_index);
                for ann in doc.all_entities() {
                    if let Some(active_q) = active_query_for_entity(&ann.entity) {
                        let expanded = expand_requirements_for_drawer(
                            c.id,
                            &reqs,
                            Some(&active_q),
                            &full_index,
                        );
                        assert!(
                            !expanded.is_empty() && !expanded[0].cards.is_empty(),
                            "Card {} ({}) entity {:?} failed to open non-empty Related Cards entry",
                            c.name,
                            c.id,
                            ann.entity
                        );
                    }
                }
            }
        }
    }
}
