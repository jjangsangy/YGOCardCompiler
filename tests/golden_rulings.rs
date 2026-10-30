use ygo_psct_core::db::CardIndex;
use ygo_psct_core::query::{CardCategoryFilter, CardQuery, CmpOp, StatKind};
use ygo_psct_core::svg_card::{compute_card_svg_layout, ArtworkViewport};
use ygo_psct_core::types::{
    Attribute, Block, CausalDependency, ConjunctionKind, ConjunctionTimeline, EntitySpan, Race,
    RestrictionKind,
};
use ygo_psct_core::visualizer::{ActionKind, CountSpec, DuelZone, MoveReason, StepTiming};
use ygo_psct_core::{compile_card, compile_card_text};

#[test]
fn category_a_punctuation_inside_card_and_archetype_names() {
    let index = CardIndex::builtin_demo_index();
    let text = r#"If "D.D. Crow", "B.E.S. Big Core", or "Number 39: Utopia" is in your GY (Quick Effect): You can discard 1 "U.A. Mighty Slugger"; add 1 "!?" or "7" from your Deck to your hand. You can only use this effect of "D.D. Test" once per turn."#;

    let doc = compile_card_text(text, None, Some(&index));
    assert_eq!(doc.reconstruct(), text);

    // Must be exactly 1 NumberedEffect and 1 RestrictionBlock — no false splits on `.` or `:` inside quotes!
    assert_eq!(doc.monster_blocks.len(), 2);

    let Block::NumberedEffect {
        index: eff_idx,
        sentences,
        ..
    } = &doc.monster_blocks[0]
    else {
        panic!("Expected NumberedEffect for first block");
    };
    assert_eq!(*eff_idx, 1);
    assert_eq!(sentences.len(), 1);

    let sent = &sentences[0];
    let cond = sent.condition.as_ref().expect("Must have ConditionClause");
    let cost = sent
        .cost_or_target
        .as_ref()
        .expect("Must have CostOrTargetClause");

    // The condition must end at the top-level colon after `(Quick Effect)`, NOT the colon inside `"Number 39: Utopia"`
    assert_eq!(
        cond.span.slice(text),
        r#"If "D.D. Crow", "B.E.S. Big Core", or "Number 39: Utopia" is in your GY (Quick Effect)"#
    );
    assert!(cond.is_quick_effect);
    assert_eq!(
        cost.span.slice(text),
        r#" You can discard 1 "U.A. Mighty Slugger""#
    );

    assert!(matches!(
        doc.monster_blocks[1],
        Block::RestrictionBlock {
            kind: RestrictionKind::HardOncePerTurnUse,
            ..
        }
    ));
}

#[test]
fn category_b_the_eye_of_timaeus_archetype_vs_card_mention_ruling() {
    let index = CardIndex::builtin_demo_index();
    let dm_id = 46986414; // Dark Magician

    // 1. Inspect The Eye of Timaeus AST directly
    let timaeus = index
        .get_card(1784686)
        .expect("The Eye of Timaeus in index");
    let timaeus_doc = compile_card(timaeus, Some(&index));
    assert_eq!(timaeus_doc.reconstruct(), timaeus.desc);

    let timaeus_entities = timaeus_doc.all_entities();
    let has_dm_archetype = timaeus_entities.iter().any(|ann| {
        matches!(
            &ann.entity,
            EntitySpan::Archetype {
                name,
                setcode: Some(0x10a2),
                category_suffix
            } if name == "Dark Magician" && category_suffix == "monster"
        )
    });
    assert!(
        has_dm_archetype,
        "The Eye of Timaeus must classify '\"Dark Magician\" monster' as EntitySpan::Archetype"
    );

    let has_dm_card_mention = timaeus_entities.iter().any(|ann| {
        matches!(
            &ann.entity,
            EntitySpan::Card { id, .. } if *id == dm_id
        )
    });
    assert!(
        !has_dm_card_mention,
        "The Eye of Timaeus must NOT contain EntitySpan::Card(46986414)"
    );

    // 2. Run `MentionsCard(46986414)` query across the database (e.g. Magician's Rod search)
    let rod_query = CardQuery::And(vec![
        CardQuery::Category(CardCategoryFilter::SpellOrTrap),
        CardQuery::MentionsCard(dm_id),
    ]);
    let matching_spells_traps = index.evaluate_query(&rod_query);
    let matched_names: Vec<&str> = matching_spells_traps
        .iter()
        .map(|c| c.name.as_str())
        .collect();

    assert!(
        !matched_names.contains(&"The Eye of Timaeus"),
        "RULING VIOLATION: The Eye of Timaeus cannot be searched by Magician's Rod!"
    );
    assert!(matched_names.contains(&"Dark Magical Circle"));
    assert!(matched_names.contains(&"Eternal Soul"));
    assert!(matched_names.contains(&"Soul Servant"));

    // 3. Verify all cards (including monsters/Fusions) mentioning Dark Magician
    let all_mentions_dm = index.evaluate_query(&CardQuery::MentionsCard(dm_id));
    let all_names: Vec<&str> = all_mentions_dm.iter().map(|c| c.name.as_str()).collect();
    assert!(all_names.contains(&"Dark Magician Girl"));
    assert!(all_names.contains(&"Toon Dark Magician Girl"));
    assert!(all_names.contains(&"Magician's Rod"));
    assert!(all_names.contains(&"Magicians' Souls"));
    assert!(all_names.contains(&"Red-Eyes Dark Dragoon"));
    assert!(!all_names.contains(&"The Eye of Timaeus"));
}

#[test]
fn category_b_longest_match_prefix_disambiguation() {
    let index = CardIndex::builtin_demo_index();
    let text = r#"Special Summon 1 "Toon Dark Magician Girl", 1 "Dark Magician Girl", or 1 "Dark Magician" from your hand."#;
    let doc = compile_card_text(text, None, Some(&index));
    assert_eq!(doc.reconstruct(), text);

    let card_entities: Vec<(u32, &str)> = doc
        .all_entities()
        .into_iter()
        .filter_map(|ann| match &ann.entity {
            EntitySpan::Card { id, name } => Some((*id, name.as_str())),
            _ => None,
        })
        .collect();

    assert_eq!(
        card_entities,
        vec![
            (90960358, "Toon Dark Magician Girl"),
            (38033121, "Dark Magician Girl"),
            (46986414, "Dark Magician"),
        ]
    );
}

#[test]
fn category_c_cost_vs_effect_discard_timing_twin_twisters_vs_dark_world_dealings() {
    let index = CardIndex::builtin_demo_index();

    // Twin Twisters: Discard is Cost (`;`), Target is Target (`;`), Destroy is Resolution
    let twin = index.get_card(43898403).unwrap();
    let twin_doc = compile_card(twin, Some(&index));
    let twin_steps = twin_doc.all_visual_steps();
    assert_eq!(twin_steps.len(), 3);

    assert_eq!(twin_steps[0].timing, StepTiming::Cost);
    assert_eq!(twin_steps[0].move_reason, Some(MoveReason::Discard));
    assert_eq!(twin_steps[0].from_zones, vec![DuelZone::Hand]);
    assert_eq!(twin_steps[0].to_zone, Some(DuelZone::GY));

    assert_eq!(twin_steps[1].timing, StepTiming::Target);
    assert_eq!(twin_steps[1].action, ActionKind::Target);
    assert_eq!(twin_steps[1].count, CountSpec::UpTo(2));

    assert_eq!(twin_steps[2].timing, StepTiming::Resolution);
    assert_eq!(twin_steps[2].move_reason, Some(MoveReason::Destroy));
    assert_eq!(twin_steps[2].to_zone, Some(DuelZone::GY));

    // Dark World Dealings: Both Draw and Discard are Resolution steps joined by `ConjunctionKind::Then`
    let dwd = index.get_card(74117290).unwrap();
    let dwd_doc = compile_card(dwd, Some(&index));
    let dwd_steps = dwd_doc.all_visual_steps();
    assert_eq!(dwd_steps.len(), 2);

    assert_eq!(dwd_steps[0].timing, StepTiming::Resolution);
    assert_eq!(dwd_steps[0].conjunction, None);
    assert_eq!(dwd_steps[0].move_reason, Some(MoveReason::Draw));
    assert_eq!(dwd_steps[0].from_zones, vec![DuelZone::Deck]);
    assert_eq!(dwd_steps[0].to_zone, Some(DuelZone::Hand));

    assert_eq!(dwd_steps[1].timing, StepTiming::Resolution);
    assert_eq!(dwd_steps[1].conjunction, Some(ConjunctionKind::Then));
    assert_eq!(dwd_steps[1].move_reason, Some(MoveReason::Discard));
    assert_eq!(dwd_steps[1].from_zones, vec![DuelZone::Hand]);
    assert_eq!(dwd_steps[1].to_zone, Some(DuelZone::GY));
}

#[test]
fn category_c_all_four_psct_conjunctions_and_semantics() {
    let text = "Destroy 1 monster on the field, and if you do, draw 1 card, then discard 1 card, also you cannot Special Summon monsters from the Extra Deck for the rest of this turn, also, after that, banish 1 card from your GY.";
    let doc = compile_card_text(text, None, None);
    assert_eq!(doc.reconstruct(), text);

    let Block::NumberedEffect { sentences, .. } = &doc.monster_blocks[0] else {
        panic!("Expected NumberedEffect");
    };
    let subs = &sentences[0].resolution.sub_clauses;
    assert_eq!(subs.len(), 5);

    assert!(subs[0].leading_conjunction.is_none());

    let c1 = subs[1].leading_conjunction.as_ref().unwrap().kind;
    assert_eq!(c1, ConjunctionKind::AndIfYouDo);
    assert_eq!(c1.timeline(), ConjunctionTimeline::Simultaneous);
    assert_eq!(c1.dependency(), CausalDependency::ARequiredForB);

    let c2 = subs[2].leading_conjunction.as_ref().unwrap().kind;
    assert_eq!(c2, ConjunctionKind::Then);
    assert_eq!(c2.timeline(), ConjunctionTimeline::Sequential);
    assert_eq!(c2.dependency(), CausalDependency::ARequiredForB);

    let c3 = subs[3].leading_conjunction.as_ref().unwrap().kind;
    assert_eq!(c3, ConjunctionKind::Also);
    assert_eq!(c3.timeline(), ConjunctionTimeline::Simultaneous);
    assert_eq!(c3.dependency(), CausalDependency::Independent);

    let c4 = subs[4].leading_conjunction.as_ref().unwrap().kind;
    assert_eq!(c4, ConjunctionKind::AlsoAfterThat);
    assert_eq!(c4.timeline(), ConjunctionTimeline::Sequential);
    assert_eq!(c4.dependency(), CausalDependency::Independent);
}

#[test]
fn category_d_inherent_summon_vs_activated_summon_and_multi_sentence_grouping() {
    let index = CardIndex::builtin_demo_index();

    // Cyber Dragon: Inherent Summon (no `:` or `;`)
    let cydra = index.get_card(70095154).unwrap();
    let cydra_doc = compile_card(cydra, Some(&index));
    assert_eq!(cydra_doc.monster_blocks.len(), 1);
    assert!(matches!(
        cydra_doc.monster_blocks[0],
        Block::InherentSummon { .. }
    ));

    // Multi-sentence continuation grouping: "Its effects are negated." stays in Effect ①
    let multi = "When this card is Normal Summoned: You can target 1 Level 4 monster in your GY; Special Summon it in Defense Position. Its effects are negated. You can only use this effect of \"Test Synchron\" once per turn.";
    let multi_doc = compile_card_text(multi, None, None);
    assert_eq!(multi_doc.reconstruct(), multi);
    assert_eq!(multi_doc.monster_blocks.len(), 2);
    if let Block::NumberedEffect {
        index: idx,
        sentences,
        ..
    } = &multi_doc.monster_blocks[0]
    {
        assert_eq!(*idx, 1);
        assert_eq!(
            sentences.len(),
            2,
            "Continuation sentence 'Its effects are negated.' must be grouped into Effect ①"
        );
    } else {
        panic!("Expected NumberedEffect");
    }

    // Pendulum dual-box separation on Astrograph Sorcerer
    let astro = index.get_card(76794549).unwrap();
    let astro_doc = compile_card(astro, Some(&index));
    assert_eq!(astro_doc.reconstruct(), astro.desc);
    assert!(!astro_doc.pendulum_blocks.is_empty());
    assert!(!astro_doc.monster_blocks.is_empty());
}

#[test]
fn requirement_query_engine_level_attribute_race_and_except() {
    let index = CardIndex::builtin_demo_index();

    // "1 Level 4 or lower DARK Spellcaster monster, except \"Magician's Rod\""
    let base = CardQuery::And(vec![
        CardQuery::LevelRankLink {
            op: CmpOp::Le,
            value: 4,
        },
        CardQuery::Attribute(Attribute::DARK.bits()),
        CardQuery::Race(Race::SPELLCASTER.bits()),
        CardQuery::Category(CardCategoryFilter::Monster),
    ]);
    let with_except = CardQuery::Except(
        Box::new(base.clone()),
        Box::new(CardQuery::NamedCard(7084129)),
    );

    let base_hits: Vec<&str> = index
        .evaluate_query(&base)
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert!(base_hits.contains(&"Magician's Rod"));
    assert!(base_hits.contains(&"Magicians' Souls"));

    let except_hits: Vec<&str> = index
        .evaluate_query(&with_except)
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert!(!except_hits.contains(&"Magician's Rod"));
    assert!(except_hits.contains(&"Magicians' Souls"));

    // Verify `CardQuery::Stat` (e.g. monsters with 2500 ATK and 2100 DEF)
    let dm_stat_query = CardQuery::And(vec![
        CardQuery::Stat {
            kind: StatKind::Atk,
            op: CmpOp::Eq,
            value: 2500,
        },
        CardQuery::Stat {
            kind: StatKind::Def,
            op: CmpOp::Eq,
            value: 2100,
        },
    ]);
    let stat_hits: Vec<&str> = index
        .evaluate_query(&dm_stat_query)
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(stat_hits, vec!["Dark Magician"]);
}

#[test]
fn svg_card_renderer_supports_all_frame_types_and_link_arrows() {
    let index = CardIndex::builtin_demo_index();
    for card in index.cards() {
        let doc = compile_card(card, Some(&index));
        let layout = compute_card_svg_layout(card);
        assert_eq!(layout.card_id, card.id);
        assert_eq!(layout.passcode_str, format!("{:08}", card.id));
        assert!(!layout.frame.primary_hex.is_empty());
        assert!(!layout.orb.label.is_empty());

        if card.id == 86066372 {
            // Accesscode Talker: Link-4 with 4 active Link Arrow SVG polygons
            assert!(layout.frame.is_link);
            assert!(layout
                .footer_stat_line
                .as_deref()
                .unwrap_or("")
                .contains("LINK-4"));
            assert_eq!(layout.link_arrows.len(), 8);
            assert_eq!(layout.link_arrows.iter().filter(|a| a.active).count(), 4);
            // Also verify 4 extracted visual steps (Target, ChangeStat, Banish, Destroy)
            assert_eq!(doc.all_visual_steps().len(), 4);
        }
        if card.id == 76794549 {
            // Astrograph Sorcerer: Pendulum lore box & tall widened Pendulum artwork region (y=210..866)
            assert!(layout.frame.is_pendulum);
            assert!(!doc.pendulum_blocks.is_empty());
            assert_eq!(
                layout.artwork,
                ArtworkViewport {
                    x: 55,
                    y: 210,
                    width: 703,
                    height: 656,
                    center_y: 538,
                }
            );
        }
    }
}

#[test]
fn astrograph_sorcerer_conjoined_dragon_archetypes_and_card_references() {
    let index = CardIndex::builtin_demo_index();
    let astro = index
        .get_card(76794549)
        .expect("Astrograph Sorcerer exists");
    let doc = compile_card(astro, Some(&index));
    assert_eq!(doc.reconstruct(), astro.desc);

    let entities = doc.all_entities();
    let archetypes: Vec<(&str, Option<u16>, &str)> = entities
        .iter()
        .filter_map(|ann| match &ann.entity {
            EntitySpan::Archetype {
                name,
                setcode,
                category_suffix,
            } => Some((name.as_str(), *setcode, category_suffix.as_str())),
            _ => None,
        })
        .collect();

    assert_eq!(
        archetypes,
        vec![
            ("Pendulum Dragon", Some(0x10f2), "monsters"),
            ("Xyz Dragon", Some(0x2073), "monsters"),
            ("Synchro Dragon", Some(0x2017), "monsters"),
            ("Fusion Dragon", Some(0x1046), "monsters"),
        ]
    );

    let card_refs: Vec<(u32, &str)> = entities
        .iter()
        .filter_map(|ann| match &ann.entity {
            EntitySpan::Card { id, name } => Some((*id, name.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        card_refs,
        vec![
            (94415058, "Stargazer Magician"),
            (76794549, "Astrograph Sorcerer"),
            (13331639, "Supreme King Z-ARC"),
        ]
    );

    for (arch_name, setcode, expected_member) in [
        ("Pendulum Dragon", Some(0x10f2), "Odd-Eyes Pendulum Dragon"),
        ("Xyz Dragon", Some(0x2073), "Dark Rebellion Xyz Dragon"),
        ("Synchro Dragon", Some(0x2017), "Clear Wing Synchro Dragon"),
        (
            "Fusion Dragon",
            Some(0x1046),
            "Starving Venom Fusion Dragon",
        ),
    ] {
        let q = ygo_psct_core::query::build_archetype_query(arch_name, setcode, "monsters");
        let hits: Vec<&str> = index
            .evaluate_query(&q)
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        assert!(
            hits.contains(&expected_member),
            "Archetype query for {arch_name} must match {expected_member}, got {hits:?}"
        );
    }

    // Verify replacement effect quotes protect outer punctuation while tagging inner archetype entities
    let replacement_text = r#"When a monster effect is activated (Quick Effect): You can Tribute this card; the activated effect becomes "Destroy 1 "Dark Magician" monster on the field"."#;
    let rep_doc = compile_card_text(replacement_text, None, Some(&index));
    assert_eq!(rep_doc.reconstruct(), replacement_text);
    let rep_archetypes: Vec<&str> = rep_doc
        .all_entities()
        .into_iter()
        .filter_map(|ann| match &ann.entity {
            EntitySpan::Archetype { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(rep_archetypes, vec!["Dark Magician"]);
}
