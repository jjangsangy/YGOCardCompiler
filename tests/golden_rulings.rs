mod archetype_tests;
mod core_unit_tests;
mod gist_tests;
mod visual_similarity;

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
    let index = CardIndex::cached_corpus_index();
    let text = r#"If "D.D. Crow", "B.E.S. Big Core", or "Number 39: Utopia" is in your GY (Quick Effect): You can discard 1 "U.A. Mighty Slugger"; add 1 "!?" or "7" from your Deck to your hand. You can only use this effect of "D.D. Test" once per turn."#;

    let doc = compile_card_text(text, None, Some(index));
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
    let index = CardIndex::cached_corpus_index();
    let dm_id = 46986414; // Dark Magician

    // 1. Inspect The Eye of Timaeus AST directly
    let timaeus = index
        .get_card(1784686)
        .expect("The Eye of Timaeus in index");
    let timaeus_doc = compile_card(timaeus, Some(index));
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
    let index = CardIndex::cached_corpus_index();
    let text = r#"Special Summon 1 "Toon Dark Magician Girl", 1 "Dark Magician Girl", or 1 "Dark Magician" from your hand."#;
    let doc = compile_card_text(text, None, Some(index));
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
    let index = CardIndex::cached_corpus_index();

    // Twin Twisters: Discard is Cost (`;`), Target is Target (`;`), Destroy is Resolution
    let twin = index.get_card(43898403).unwrap();
    let twin_doc = compile_card(twin, Some(index));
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
    let dwd_doc = compile_card(dwd, Some(index));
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
    let index = CardIndex::cached_corpus_index();

    // Cyber Dragon: Inherent Summon (no `:` or `;`)
    let cydra = index.get_card(70095154).unwrap();
    let cydra_doc = compile_card(cydra, Some(index));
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
    let astro_doc = compile_card(astro, Some(index));
    assert_eq!(astro_doc.reconstruct(), astro.desc);
    assert!(!astro_doc.pendulum_blocks.is_empty());
    assert!(!astro_doc.monster_blocks.is_empty());
}

#[test]
fn requirement_query_engine_level_attribute_race_and_except() {
    let index = CardIndex::cached_corpus_index();

    // "1 Level 4 or lower DARK Spellcaster monster, except \"Magician's Rod\""
    let base = CardQuery::And(vec![
        CardQuery::LevelRankLink {
            kind: ygo_psct_core::lexer::LevelKind::Level,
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
    let stat_matches = index.evaluate_query(&dm_stat_query);
    assert!(!stat_matches.is_empty());
    assert!(stat_matches.iter().all(|c| c.atk == 2500 && c.def == 2100));
    assert!(stat_matches.iter().any(|c| c.name == "Dark Magician"));
}

#[test]
fn svg_card_renderer_supports_all_frame_types_and_link_arrows() {
    let index = CardIndex::cached_corpus_index();
    const FRAME_REPRESENTATIVE_IDS: &[u32] = &[
        46986414, // Normal
        38033121, // Effect
        5405694,  // Ritual
        37818794, // Fusion
        44508094, // Synchro
        84013237, // Xyz
        76794549, // Pendulum (Astrograph Sorcerer)
        86066372, // Link (Accesscode Talker)
        23020408, // Spell
        92714517, // Trap
        41420027, // Counter Trap
        90960358, // Toon
    ];
    for card in FRAME_REPRESENTATIVE_IDS
        .iter()
        .filter_map(|&id| index.get_card(id))
        .chain(index.cards().iter().take(48))
    {
        let layout = compute_card_svg_layout(card);
        assert_eq!(layout.card_id, card.id);
        assert_eq!(layout.passcode_str, format!("{:08}", card.id));
        assert!(!layout.frame.primary_hex.is_empty());
        assert!(!layout.orb.label.is_empty());

        if card.id == 86066372 {
            let doc = compile_card(card, Some(index));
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
            let doc = compile_card(card, Some(index));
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
    let index = CardIndex::cached_corpus_index();
    let astro = index
        .get_card(76794549)
        .expect("Astrograph Sorcerer exists");
    let doc = compile_card(astro, Some(index));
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
    let rep_doc = compile_card_text(replacement_text, None, Some(index));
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

pub(crate) fn verify_compositional_and_disjunctive_query_invariants(index: &CardIndex) {
    // 1. A.I.'s Show (`54374642`): `While you control a Link-3 or higher "@Ignister" monster`
    //    Must preserve `Link >= 3` conjoined with `Archetype("@Ignister")`.
    let ais_show_clause = r#"While you control a Link-3 or higher "@Ignister" monster"#;
    let ais_queries = ygo_psct_core::query::extract_queries_from_clause(ais_show_clause, index);
    assert_eq!(ais_queries.len(), 1);
    assert_eq!(
        ais_queries[0].1,
        CardQuery::And(vec![
            CardQuery::LevelRankLink {
                kind: ygo_psct_core::lexer::LevelKind::Link,
                op: CmpOp::Ge,
                value: 3,
            },
            CardQuery::Archetype {
                name: "@Ignister".to_string(),
                setcode: Some(0x0135),
            },
            CardQuery::Category(CardCategoryFilter::Monster),
        ])
    );
    let ais_hits = index.evaluate_query(&ais_queries[0].1);
    assert!(!ais_hits.is_empty());
    assert!(
        ais_hits.iter().all(|c| c.level_or_rank() >= 3),
        "All matches for A.I.'s Show query must have Level/Rank/Link >= 3"
    );
    assert!(
        ais_hits.iter().any(|c| c.name == "Dark Templar @Ignister"),
        "A.I.'s Show query must match Link-3 Dark Templar @Ignister"
    );
    assert!(
        !ais_hits.iter().any(|c| c.name == "Dark Infant @Ignister"),
        "A.I.'s Show query must exclude Link-1 Dark Infant @Ignister"
    );

    // 2. Gravekeeper's Trap (`98715423`): `add 1 "Gravekeeper's" or EARTH Fairy monster from your Deck to your hand`
    //    Must compile to `CardQuery::Or` between `"Gravekeeper's" monster` and `EARTH Fairy monster`.
    let gk_trap = index
        .get_card(98715423)
        .expect("Gravekeeper's Trap in corpus");
    let gk_doc = compile_card(gk_trap, Some(index));
    let gk_queries: Vec<&CardQuery> = gk_doc
        .monster_blocks
        .iter()
        .filter_map(|b| match b {
            Block::NumberedEffect { sentences, .. } => Some(sentences),
            _ => None,
        })
        .flatten()
        .flat_map(|s| &s.resolution.sub_clauses)
        .flat_map(|sub| &sub.queries)
        .collect();
    assert!(!gk_queries.is_empty());
    assert!(matches!(gk_queries[0], CardQuery::Or(_)));
    let gk_hits = index.evaluate_query(gk_queries[0]);
    // Must match DARK Spellcaster Gravekeeper's monsters AND non-Gravekeeper EARTH Fairy monsters
    assert!(
        gk_hits.iter().any(|c| c.name == "Gravekeeper's Spy"),
        "Gravekeeper's Trap query must match DARK Spellcaster 'Gravekeeper's Spy'"
    );
    assert!(
        gk_hits.iter().any(|c| c.attribute == Attribute::EARTH
            && c.race == Race::FAIRY
            && !c.has_setcode(0x2e)),
        "Gravekeeper's Trap query must match non-Gravekeeper EARTH Fairy monsters"
    );
    assert!(
        !gk_hits.iter().any(|c| c.name == "Dark Magician"),
        "Gravekeeper's Trap query must exclude non-Gravekeeper DARK Spellcasters"
    );

    // 3. Harr, Generaider Boss of Storms (`68199168`): `Tribute 2 "Generaider" and/or Spellcaster monsters`
    let harr_clause = r#"Tribute 2 "Generaider" and/or Spellcaster monsters"#;
    let harr_queries = ygo_psct_core::query::extract_queries_from_clause(harr_clause, index);
    assert_eq!(harr_queries.len(), 1);
    assert!(matches!(harr_queries[0].1, CardQuery::Or(_)));
    let harr_hits = index.evaluate_query(&harr_queries[0].1);
    assert!(
        harr_hits
            .iter()
            .any(|c| c.has_setcode(0x134) && c.race != Race::SPELLCASTER),
        "Harr query must match non-Spellcaster Generaider monsters"
    );
    assert!(
        harr_hits
            .iter()
            .any(|c| c.race == Race::SPELLCASTER && !c.has_setcode(0x134)),
        "Harr query must match non-Generaider Spellcaster monsters"
    );
    assert!(
        !harr_hits.iter().any(|c| c.name == "Blue-Eyes White Dragon"),
        "Harr query must exclude non-Generaider non-Spellcaster monsters"
    );

    // 4. Over Fusion (`52553471`): `reveal 1 "Elemental HERO", "Neo-Spacian", or Level 10 monster from your hand`
    let over_fusion = index.get_card(52553471).expect("Over Fusion in corpus");
    let of_doc = compile_card(over_fusion, Some(index));
    let Block::NumberedEffect { sentences, .. } = &of_doc.monster_blocks[0] else {
        panic!("Expected NumberedEffect on Over Fusion");
    };
    let of_queries = &sentences[0].resolution.sub_clauses[0].queries;
    assert_eq!(
        of_queries.len(),
        3,
        "Over Fusion must extract 3 disjunct queries (Elemental HERO, Neo-Spacian, Level 10 monster), got {of_queries:?}"
    );
    let ehero_hits = index.evaluate_query(&of_queries[0]);
    let neospacian_hits = index.evaluate_query(&of_queries[1]);
    let lv10_hits = index.evaluate_query(&of_queries[2]);
    assert!(
        ehero_hits
            .iter()
            .any(|c| c.name == "Elemental HERO Stratos"),
        "Over Fusion branch 1 must match Level 4 Elemental HERO Stratos"
    );
    assert!(
        neospacian_hits
            .iter()
            .any(|c| c.name == "Neo-Spacian Grand Mole"),
        "Over Fusion branch 2 must match Level 3 Neo-Spacian Grand Mole"
    );
    assert!(
        lv10_hits
            .iter()
            .any(|c| c.level_or_rank() == 10 && !c.has_setcode(0x3008) && !c.has_setcode(0x1f)),
        "Over Fusion branch 3 must match non-HERO/non-Neo-Spacian Level 10 monsters"
    );

    // 5. Accellight (`34838437`): `Special Summon 1 Level 4 or lower "Photon" or "Galaxy" monster from your Deck.`
    let accellight = index.get_card(34838437).expect("Accellight in corpus");
    let acc_doc = compile_card(accellight, Some(index));
    let Block::NumberedEffect {
        sentences: acc_sents,
        ..
    } = &acc_doc.monster_blocks[0]
    else {
        panic!("Expected NumberedEffect on Accellight");
    };
    let acc_queries = &acc_sents[0].resolution.sub_clauses[0].queries;
    assert_eq!(acc_queries.len(), 2);
    for q in acc_queries {
        let hits = index.evaluate_query(q);
        assert!(!hits.is_empty());
        assert!(
            hits.iter().all(|c| c.level_or_rank() <= 4),
            "Accellight query {q:?} must only match Level <= 4 monsters"
        );
    }

    // 6. Abyss Actor - Trendy Understudy (`39024589`):
    //    Both Pendulum Effect (`1 Level 1 or 8 "Abyss Actor" Pendulum Monster`) and Monster Effect
    //    (`1 face-up Level 1 or 8 "Abyss Actor" Pendulum Monster`) must preserve `Or([Level == 1, Level == 8])`.
    let understudy = index
        .get_card(39024589)
        .expect("Abyss Actor - Trendy Understudy in corpus");
    let und_doc = compile_card(understudy, Some(index));
    for blocks in [&und_doc.pendulum_blocks, &und_doc.monster_blocks] {
        let q = blocks
            .iter()
            .filter_map(|b| match b {
                Block::NumberedEffect { sentences, .. } => {
                    sentences[0].resolution.sub_clauses[0].queries.first()
                }
                _ => None,
            })
            .next()
            .expect("Understudy effect must have a query");
        let hits = index.evaluate_query(q);
        assert!(
            hits.iter().any(|c| c.level_or_rank() == 1)
                && hits.iter().any(|c| c.level_or_rank() == 8),
            "Understudy query must match both Level 1 and Level 8 Abyss Actor Pendulum Monsters"
        );
        assert!(
            hits.iter()
                .all(|c| c.level_or_rank() == 1 || c.level_or_rank() == 8),
            "Understudy query must exclude Level 2..7 Abyss Actor monsters"
        );
    }

    // 7. Draco Awakening (`66092596`) & Dark Magic Inheritance (`41735184`)
    let draco = index.get_card(66092596).expect("Draco Awakening in corpus");
    let draco_doc = compile_card(draco, Some(index));
    let Block::NumberedEffect {
        sentences: draco_sents,
        ..
    } = &draco_doc.monster_blocks[0]
    else {
        panic!("Expected NumberedEffect on Draco Awakening");
    };
    let draco_queries = &draco_sents[0].resolution.sub_clauses[0].queries;
    assert_eq!(
        draco_queries.len(),
        4,
        "Draco Awakening must extract all 4 parenthetical archetypes (True Draco, True King, Dracoslayer, Dracoverlord)"
    );

    let dmi = index
        .get_card(41735184)
        .expect("Dark Magic Inheritance in corpus");
    let dmi_doc = compile_card(dmi, Some(index));
    let Block::NumberedEffect {
        sentences: dmi_sents,
        ..
    } = &dmi_doc.monster_blocks[0]
    else {
        panic!("Expected NumberedEffect on Dark Magic Inheritance");
    };
    let dmi_queries = &dmi_sents[0].resolution.sub_clauses[0].queries;
    assert_eq!(
        dmi_queries.len(),
        2,
        "Dark Magic Inheritance must extract both Dark Magician and Dark Magician Girl mention queries"
    );
    let dmi_dm_hits = index.evaluate_query(&dmi_queries[0]);
    let dmi_dmg_hits = index.evaluate_query(&dmi_queries[1]);
    assert!(dmi_dm_hits.iter().any(|c| c.name == "Dark Magical Circle"));
    assert!(dmi_dmg_hits.iter().any(|c| c.name == "Soul Servant"));
    assert!(!dmi_dmg_hits.iter().any(|c| c.name == "Dark Burning Attack"));
    assert!(!dmi_dm_hits.iter().any(|c| c.id == 41735184));
    assert!(dmi_dm_hits.iter().all(|c| {
        c.card_type.intersects(
            ygo_psct_core::types::CardType::SPELL | ygo_psct_core::types::CardType::TRAP,
        )
    }));

    // 8. Disjunctive post-head Stat clause (`with 2000 ATK or 1500 DEF`) & Phase 4 Splitter/Visualizer invariants
    let disj_stat_queries = ygo_psct_core::query::extract_queries_from_clause(
        "add 1 monster with 2500 ATK or 2000 DEF from your Deck to your hand",
        index,
    );
    assert_eq!(disj_stat_queries.len(), 1);
    assert_eq!(
        disj_stat_queries[0].1,
        CardQuery::And(vec![
            CardQuery::Or(vec![
                CardQuery::Stat {
                    kind: StatKind::Atk,
                    op: CmpOp::Eq,
                    value: 2500,
                },
                CardQuery::Stat {
                    kind: StatKind::Def,
                    op: CmpOp::Eq,
                    value: 2000,
                },
            ]),
            CardQuery::Category(CardCategoryFilter::MainDeckMonster),
        ])
    );

    // Verify relative clause zone scoping (`Target 1 monster that was Special Summoned from the Extra Deck`)
    let rel_steps = ygo_psct_core::visualizer::extract_steps_from_clause(
        "Target 1 monster that was Special Summoned from the Extra Deck",
        StepTiming::Target,
        None,
        None,
    );
    assert_eq!(rel_steps.len(), 1);
    assert_eq!(rel_steps[0].from_zones, vec![DuelZone::Field]);

    // Verify Cyber Dragon Herz (`56364287`), `20073910`, Battlin' Boxer Sparrer (`32750341`), and `56252810`
    let herz = index.get_card(56364287).unwrap();
    let herz_doc = compile_card(herz, Some(index));
    assert!(herz_doc.monster_blocks.iter().any(|b| matches!(
        b,
        Block::RestrictionBlock {
            kind: RestrictionKind::HardOncePerTurnUse,
            ..
        }
    )));

    let card_20073910 = index.get_card(20073910).unwrap();
    let doc_20073910 = compile_card(card_20073910, Some(index));
    assert!(doc_20073910
        .monster_blocks
        .iter()
        .any(|b| matches!(b, Block::SummonCondition { .. })));

    let sparrer = index.get_card(32750341).unwrap();
    let sparrer_doc = compile_card(sparrer, Some(index));
    assert_eq!(
        sparrer_doc
            .monster_blocks
            .iter()
            .filter(|b| matches!(b, Block::NumberedEffect { .. }))
            .count(),
        0,
        "Battlin' Boxer Sparrer continuation after InherentSummon must not create a false NumberedEffect"
    );

    let card_56252810 = index.get_card(56252810).unwrap();
    let doc_56252810 = compile_card(card_56252810, Some(index));
    let Block::NumberedEffect {
        sentences: sents_56252810,
        ..
    } = &doc_56252810.monster_blocks[1]
    else {
        panic!("Expected NumberedEffect on 56252810");
    };
    assert_eq!(
        sents_56252810.len(),
        3,
        "56252810 'Its effect(s)...' and 'If it is...' sentences must attach as continuations"
    );
}
