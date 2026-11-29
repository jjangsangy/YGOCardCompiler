//! Thin UI/WASM re-export shim over `ygo_psct_core::requirements`.
//! All requirement resolution, query extraction, scope-collision upgrading,
//! archetype grouping, and sorting semantics live exclusively in `ygo-psct-core`.

pub use ygo_psct_core::db::CardSummary;
pub use ygo_psct_core::requirements::{
    build_resolved_archetype_groups, build_resolved_requirements,
    evaluate_query_summaries_by_popularity, expand_requirements_for_drawer, extract_archetype_name,
    extract_primary_archetype_setcode, format_friendly_group_title, friendly_ruling_tip,
    is_unconstrained_archetype_query, matches_non_archetype_constraints, query_deck_scope_suffix,
    query_has_specific_anchor, query_mentions_archetype_or_setcode, query_references_archetype,
    same_card_ids, same_card_ids_without_excluded, sort_card_summaries_default,
    strip_deck_scope_suffix, ActiveRequirementQuery, ResolvedArchetypeGroup,
    ResolvedRequirementSet,
};

#[cfg(test)]
mod tests {
    use super::*;
    use ygo_psct_core::db::CardIndex;
    use ygo_psct_core::query::{CardCategoryFilter, CardSearchFilter, CorpusCategoryFilter};
    use ygo_psct_core::types::{Attribute, CardType, Race};

    #[test]
    fn card_summary_filter_state_transitions_prevent_invalid_combinations() {
        let index = CardIndex::cached_corpus_index();
        const SAMPLE_IDS: &[u32] = &[
            46986414, // Dark Magician (Normal Monster, DARK)
            38033121, // Dark Magician Girl (Effect Monster, DARK)
            23020408, // Soul Servant (Quick-Play Spell)
            43898403, // Twin Twisters (Quick-Play Spell)
            47222536, // Dark Magical Circle (Continuous Spell)
            1784686,  // The Eye of Timaeus (Normal Spell)
            92714517, // Big Welcome Labrynth (Normal Trap)
            41420027, // Solemn Judgment (Counter Trap)
            84013237, // Number 39: Utopia (Xyz)
            76794549, // Astrograph Sorcerer (Pendulum)
            86066372, // Accesscode Talker (Link)
            44508094, // Stardust Dragon (Synchro)
            37818794, // Red-Eyes Dark Dragoon (Fusion)
            14558127, // Ash Blossom (Tuner)
        ];
        let summaries: Vec<CardSummary> = SAMPLE_IDS
            .iter()
            .filter_map(|&id| index.get_card(id))
            .map(CardSummary::from)
            .collect();

        // 1. Selecting Spells clears Trap subtypes and Monster-only facets
        let mut filter = CardSearchFilter::default();
        filter.toggle_attribute(Attribute::DARK);
        filter.set_race(Some(Race::SPELLCASTER));
        filter.toggle_card_type(CardType::SYNCHRO);
        filter.set_level_rank_link(Some(7));
        filter.set_scale(Some(4));
        filter.set_min_atk(Some(2000));
        filter.set_max_atk(Some(3000));
        filter.set_min_def(Some(1500));
        filter.set_max_def(Some(2500));
        filter
            .sub_categories
            .push(CardCategoryFilter::ContinuousTrap);
        filter
            .sub_categories
            .push(CardCategoryFilter::QuickPlaySpell);
        filter.sanitize_for_category(CorpusCategoryFilter::Spell);

        assert_eq!(filter.category, CorpusCategoryFilter::Spell);
        assert!(!filter.has_monster_facets());
        assert_eq!(
            filter.sub_categories,
            vec![CardCategoryFilter::QuickPlaySpell]
        );
        let spell_matches: Vec<&CardSummary> = summaries
            .iter()
            .filter(|c| c.matches_filter(&filter, Some(index)))
            .collect();
        assert!(!spell_matches.is_empty());
        assert!(spell_matches
            .iter()
            .all(|c| CardType::from_bits_truncate(c.card_type_bits).is_spell()));

        // 2. Selecting Traps clears Spell subtypes and Monster-only facets
        filter.toggle_attribute(Attribute::DARK);
        filter.sub_categories.push(CardCategoryFilter::NormalSpell);
        filter.sub_categories.push(CardCategoryFilter::CounterTrap);
        filter.sanitize_for_category(CorpusCategoryFilter::Trap);

        assert_eq!(filter.category, CorpusCategoryFilter::Trap);
        assert!(!filter.has_monster_facets());
        assert_eq!(filter.sub_categories, vec![CardCategoryFilter::CounterTrap]);
        let trap_matches: Vec<&CardSummary> = summaries
            .iter()
            .filter(|c| c.matches_filter(&filter, Some(index)))
            .collect();
        assert!(!trap_matches.is_empty());
        assert!(trap_matches
            .iter()
            .all(|c| CardType::from_bits_truncate(c.card_type_bits).is_trap()));

        // 3. Selecting a Spell subtype transitions category to Spells and clears Trap/Monster facets
        let mut st_transition = CardSearchFilter::default();
        st_transition.toggle_attribute(Attribute::DARK);
        st_transition.toggle_sub_category(CardCategoryFilter::NormalSpell);
        assert_eq!(st_transition.category, CorpusCategoryFilter::Spell);
        assert!(!st_transition.has_monster_facets());
        assert_eq!(
            st_transition.sub_categories,
            vec![CardCategoryFilter::NormalSpell]
        );

        // 4. Selecting a Trap subtype transitions category to Traps and clears Spell/Monster facets
        st_transition.toggle_sub_category(CardCategoryFilter::ContinuousTrap);
        assert_eq!(st_transition.category, CorpusCategoryFilter::Trap);
        assert!(!st_transition.has_monster_facets());
        assert_eq!(
            st_transition.sub_categories,
            vec![CardCategoryFilter::ContinuousTrap]
        );

        // 5. Selecting any Monster-only facet clears Spell/Trap subtypes and transitions category to Monsters
        st_transition.toggle_attribute(Attribute::DARK);
        assert_eq!(st_transition.category, CorpusCategoryFilter::Monster);
        assert!(st_transition.sub_categories.is_empty());
        let dark_monsters: Vec<&CardSummary> = summaries
            .iter()
            .filter(|c| c.matches_filter(&st_transition, Some(index)))
            .collect();
        assert!(!dark_monsters.is_empty());
        assert!(dark_monsters.iter().all(|c| {
            CardType::from_bits_truncate(c.card_type_bits).is_monster()
                && Attribute::from_bits_truncate(c.attribute_bits).contains(Attribute::DARK)
        }));

        // 6. PoolCapabilities scopes drawer sections so dead categories and impossible facets are hidden
        let spell_trap_only: Vec<CardSummary> = summaries
            .iter()
            .filter(|c| !CardType::from_bits_truncate(c.card_type_bits).is_monster())
            .cloned()
            .collect();
        let st_caps =
            crate::components::filter_panel::PoolCapabilities::from_summaries(&spell_trap_only);
        assert!(!st_caps.has_monsters);
        assert!(!st_caps.has_extra_deck);
        assert!(!st_caps.supports_category(CorpusCategoryFilter::Monster));
        assert!(!st_caps.supports_category(CorpusCategoryFilter::ExtraDeck));
        assert!(st_caps.supports_category(CorpusCategoryFilter::Spell));
        assert!(st_caps.supports_category(CorpusCategoryFilter::Trap));

        let single_normal_monster: Vec<CardSummary> = summaries
            .iter()
            .filter(|c| c.name == "Dark Magician")
            .cloned()
            .collect();
        let dm_caps = crate::components::filter_panel::PoolCapabilities::from_summaries(
            &single_normal_monster,
        );
        assert!(dm_caps.is_monster_only_pool());
        assert!(!dm_caps.has_multiple_categories());
        assert!(!dm_caps.supports_category(CorpusCategoryFilter::Spell));
        assert!(!dm_caps.supports_category(CorpusCategoryFilter::Trap));
        assert!(!dm_caps.supports_category(CorpusCategoryFilter::ExtraDeck));
    }
}
