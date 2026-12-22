pub mod lexer_tests {
    use ygo_psct_core::lexer::*;

    #[test]
    fn protects_punctuation_inside_quotes_and_parens() {
        let text = r#"If "D.D. Crow" or "Number 39: Utopia" is in your GY (Quick Effect): Target 1 "B.E.S. Big Core"; destroy it."#;
        let map = ProtectionMap::build(text);

        // The colon in "Number 39: Utopia" must be protected
        let utopia_colon = text.find("39:").unwrap() + 2;
        assert!(map.is_protected(utopia_colon));

        // The top-level colon after (Quick Effect) must NOT be protected
        let top_colon = find_top_level_byte(text, &map, b':').unwrap();
        assert_eq!(&text[top_colon..top_colon + 1], ":");
        assert!(top_colon > utopia_colon);

        // The top-level semicolon must NOT be protected
        let top_semi = find_top_level_byte(text, &map, b';').unwrap();
        assert_eq!(&text[top_semi..top_semi + 1], ";");
    }

    #[test]
    fn logos_lexer_handles_doubled_and_embedded_card_name_quotes() {
        let k9 = r#"You can only activate 1 ""A Case for K9"" per turn."#;
        let map_k9 = ProtectionMap::build(k9);
        assert_eq!(map_k9.quoted_regions().len(), 1);
        assert_eq!(
            map_k9.quoted_regions()[0].inner.slice(k9),
            r#""A Case for K9""#
        );

        let regulus = r#"You can only use each effect of "Therion "King" Regulus" once per turn."#;
        let map_reg = ProtectionMap::build(regulus);
        assert_eq!(map_reg.quoted_regions().len(), 1);
        assert_eq!(
            map_reg.quoted_regions()[0].inner.slice(regulus),
            r#"Therion "King" Regulus"#
        );

        let maxx_c = r#"You can only use this effect of "Maxx "C"" once per turn."#;
        let map_maxx = ProtectionMap::build(maxx_c);
        assert_eq!(map_maxx.quoted_regions().len(), 1);
        assert_eq!(
            map_maxx.quoted_regions()[0].inner.slice(maxx_c),
            r#"Maxx "C""#
        );

        let tokens = tokenize_psct(regulus);
        let quoted_tok = tokens.iter().find(|t| t.tok == Token::Quoted).unwrap();
        assert_eq!(quoted_tok.unquoted_inner(), r#"Therion "King" Regulus"#);
    }
}

pub mod splitter_tests {
    use ygo_psct_core::splitter::*;
    use ygo_psct_core::types::{Block, CardType, RestrictionKind};

    #[test]
    fn splits_periods_inside_quotes_without_false_breaks() {
        let text = r#"If "D.D. Crow" or "B.E.S. Big Core" is on the field: You can add 1 "U.A. Stadium" from your Deck to your hand. You can only use this effect of "D.D. Test" once per turn."#;
        let (_, blocks) = split_card_text(text, Some(CardType::MONSTER | CardType::EFFECT));
        assert_eq!(blocks.len(), 2);
        assert!(matches!(blocks[0], Block::NumberedEffect { index: 1, .. }));
        assert!(matches!(
            blocks[1],
            Block::RestrictionBlock {
                kind: RestrictionKind::HardOncePerTurnUse,
                ..
            }
        ));
    }

    #[test]
    fn distinguishes_inherent_vs_activated_summon() {
        let cyber_dragon =
            "If only your opponent controls a monster, you can Special Summon this card (from your hand).";
        let (_, blocks) = split_card_text(cyber_dragon, Some(CardType::MONSTER | CardType::EFFECT));
        assert_eq!(blocks.len(), 1);
        assert!(matches!(blocks[0], Block::InherentSummon { .. }));
    }

    #[test]
    fn groups_continuation_sentences_and_bullets() {
        let text = "Activate 1 of these effects;\n● Special Summon 1 monster from your GY. Its effects are negated.\n● Draw 1 card.";
        let (_, blocks) = split_card_text(text, Some(CardType::SPELL));
        assert_eq!(blocks.len(), 1);
        if let Block::NumberedEffect { index, bullets, .. } = &blocks[0] {
            assert_eq!(*index, 1);
            assert_eq!(bullets.len(), 2);
        } else {
            panic!("Expected NumberedEffect");
        }
    }

    #[test]
    fn classifies_restrictions_and_footnotes_on_fenrir_ash_branded_prosperity() {
        // 1. Kashtira Fenrir: InherentSummon + OPT RestrictionBlock + ① + ②
        let fenrir = "If you control no monsters, you can Special Summon this card (from your hand). You can only use each of the following effects of \"Kashtira Fenrir\" once per turn. During your Main Phase: You can add 1 \"Kashtira\" monster from your Deck to your hand. When this card declares an attack, or if your opponent activates a monster effect (except during the Damage Step): You can target 1 face-up card your opponent controls; banish it, face-down.";
        let (_, fenrir_blocks) =
            split_card_text(fenrir, Some(CardType::MONSTER | CardType::EFFECT));
        assert_eq!(fenrir_blocks.len(), 4);
        assert!(matches!(fenrir_blocks[0], Block::InherentSummon { .. }));
        assert!(matches!(
            fenrir_blocks[1],
            Block::RestrictionBlock {
                kind: RestrictionKind::HardOncePerTurnUse,
                ..
            }
        ));
        assert!(matches!(
            fenrir_blocks[2],
            Block::NumberedEffect { index: 1, .. }
        ));
        assert!(matches!(
            fenrir_blocks[3],
            Block::NumberedEffect { index: 2, .. }
        ));

        // 2. Ash Blossom & Joyous Spring: ① with 3 bullets + OPT RestrictionBlock + TriviaGap + FlavorOrReminder footnote
        let ash = "When a card or effect is activated that includes any of these effects (Quick Effect): You can discard this card; negate that effect.\n● Add a card(s) from the Deck to the hand.\n● Special Summon a Monster Card(s) from the Deck.\n● Send a card(s) from the Deck to the GY.\nYou can only use this effect of \"Ash Blossom & Joyous Spring\" once per turn.\n\n* The above text is unofficial and describes the card's functionality in the OCG.";
        let (_, ash_blocks) = split_card_text(
            ash,
            Some(CardType::MONSTER | CardType::EFFECT | CardType::TUNER),
        );
        let ash_numbered: Vec<_> = ash_blocks
            .iter()
            .filter(|b| matches!(b, Block::NumberedEffect { .. }))
            .collect();
        assert_eq!(ash_numbered.len(), 1);
        assert!(matches!(
            ash_blocks.last(),
            Some(Block::FlavorOrReminder { .. })
        ));

        // 3. Branded Fusion: ① + turn-wide lock RestrictionBlock + OPT RestrictionBlock
        let branded = "Fusion Summon 1 Fusion Monster that mentions \"Fallen of Albaz\" as material from your Extra Deck, using 2 monsters from your hand, Deck, or field as Fusion Material. You cannot Special Summon monsters from the Extra Deck, except Fusion Monsters, the turn you activate this card. You can only activate 1 \"Branded Fusion\" per turn.";
        let (_, branded_blocks) = split_card_text(branded, Some(CardType::SPELL));
        assert_eq!(branded_blocks.len(), 3);
        assert!(matches!(
            branded_blocks[0],
            Block::NumberedEffect { index: 1, .. }
        ));
        assert!(matches!(
            branded_blocks[1],
            Block::RestrictionBlock {
                kind: RestrictionKind::OtherRestriction,
                ..
            }
        ));
        assert!(matches!(
            branded_blocks[2],
            Block::RestrictionBlock {
                kind: RestrictionKind::HardOncePerTurnActivate,
                ..
            }
        ));

        // 4. Pot of Prosperity: ① + OPT RestrictionBlock + turn-wide draw lock RestrictionBlock
        let prosperity = "Banish 3 or 6 cards of your choice from your Extra Deck, face-down; for the rest of this turn after this card resolves, any damage your opponent takes is halved, also excavate cards from the top of your Deck equal to the number of cards banished, add 1 excavated card to your hand, place the rest on the bottom of your Deck in any order. You can only activate 1 \"Pot of Prosperity\" per turn. You cannot draw cards by card effects the turn you activate this card.";
        let (_, prosp_blocks) = split_card_text(prosperity, Some(CardType::SPELL));
        assert_eq!(prosp_blocks.len(), 3);
        assert!(matches!(
            prosp_blocks[0],
            Block::NumberedEffect { index: 1, .. }
        ));
        assert!(matches!(
            prosp_blocks[1],
            Block::RestrictionBlock {
                kind: RestrictionKind::HardOncePerTurnActivate,
                ..
            }
        ));
        assert!(matches!(
            prosp_blocks[2],
            Block::RestrictionBlock {
                kind: RestrictionKind::OtherRestriction,
                ..
            }
        ));

        // 5. Qliphort Scout (Pendulum Normal Monster): Pendulum box has ① NumberedEffect,
        //    Monster box with "C:\\sophia\\zefra.exe" flavor text has zero NumberedEffect blocks
        let qliphort_scout = "[ Pendulum Effect ]\nOnce per turn: You can pay 800 LP; add 1 \"Qli\" card from your Deck to your hand, except \"Qliphort Scout\".\n----------------------------------------\n[ Flavor Text ]\nBooting up in Replica Mode…\nAn error has occurred when executing C:\\sophia\\zefra.exe\nUnknown publisher.\nAllow C:\\tierra\\qliphort.exe ? <Y/N>...[Y]\nBooting in Autonomy Mode…";
        let (pend_blocks, monster_blocks) = split_card_text(
            qliphort_scout,
            Some(CardType::MONSTER | CardType::NORMAL | CardType::PENDULUM),
        );
        assert!(pend_blocks
            .iter()
            .any(|b| matches!(b, Block::NumberedEffect { index: 1, .. })));
        assert!(!monster_blocks
            .iter()
            .any(|b| matches!(b, Block::NumberedEffect { .. })));
        assert!(monster_blocks
            .iter()
            .filter(|b| !matches!(b, Block::HeaderMarker { .. } | Block::TriviaGap { .. }))
            .all(|b| matches!(b, Block::FlavorOrReminder { .. })));
    }
}

pub mod parser_tests {
    use ygo_psct_core::parser::*;
    use ygo_psct_core::types::{ConjunctionKind, Span};

    #[test]
    fn parses_condition_cost_and_conjunctions_losslessly() {
        let text = r#"If this card is Normal or Special Summoned: You can discard 1 card; destroy 1 card on the field, and if you do, draw 1 card, then banish 1 card from your GY."#;
        let sent = parse_sentence(text, Span::new(0, text.len()));
        assert!(sent.condition.is_some());
        assert!(sent.cost_or_target.is_some());
        assert_eq!(sent.resolution.sub_clauses.len(), 3);
        assert_eq!(sent.resolution.sub_clauses[0].leading_conjunction, None);
        assert_eq!(
            sent.resolution.sub_clauses[1]
                .leading_conjunction
                .as_ref()
                .unwrap()
                .kind,
            ConjunctionKind::AndIfYouDo
        );
        assert_eq!(
            sent.resolution.sub_clauses[2]
                .leading_conjunction
                .as_ref()
                .unwrap()
                .kind,
            ConjunctionKind::Then
        );

        // Verify lossless leaf reconstruction
        let mut leaves = Vec::new();
        sent.collect_leaf_spans(&mut leaves);
        let reconstructed: String = leaves.iter().map(|s| s.slice(text)).collect();
        assert_eq!(reconstructed, text);
    }

    #[test]
    fn parses_rokket_loader_and_clause_queries_across_condition_cost_and_resolution() {
        use ygo_psct_core::compile_card_text;
        use ygo_psct_core::db::CardIndex;
        use ygo_psct_core::lexer::LevelKind;
        use ygo_psct_core::query::{CardCategoryFilter, CardQuery, CmpOp};
        use ygo_psct_core::types::{Attribute, Block, Race};

        let index = CardIndex::cached_corpus_index();
        let rokket_loader_text = "If this card is Normal or Special Summoned: You can add 1 Level 7 DARK Dragon monster from your Deck to your hand, also you cannot Special Summon from the Extra Deck for the rest of this turn, except DARK monsters. You can target 1 face-up monster on the field and declare 1 Attribute; that monster becomes that Attribute until the end of this turn. You can only use each effect of \"Rokket Loader\" once per turn.";
        let doc = compile_card_text(rokket_loader_text, None, Some(index));
        assert_eq!(doc.reconstruct(), rokket_loader_text);

        let Block::NumberedEffect { sentences, .. } = &doc.monster_blocks[0] else {
            panic!("Expected NumberedEffect on Rokket Loader");
        };
        let sent = &sentences[0];
        assert_eq!(sent.resolution.sub_clauses.len(), 2);
        let expected_lv7_dark_dragon = CardQuery::And(vec![
            CardQuery::LevelRankLink {
                kind: LevelKind::Level,
                op: CmpOp::Eq,
                value: 7,
            },
            CardQuery::Attribute(Attribute::DARK.bits()),
            CardQuery::Race(Race::DRAGON.bits()),
            CardQuery::Category(CardCategoryFilter::MainDeckMonster),
        ]);
        assert!(
            sent.all_queries().contains(&&expected_lv7_dark_dragon),
            "Rokket Loader parsed sentence must include Level 7 DARK Dragon monster query"
        );
    }
}

pub mod ner_tests {
    use ygo_psct_core::db::CardIndex;
    use ygo_psct_core::ner::*;
    use ygo_psct_core::types::{EntitySpan, Span};

    #[test]
    fn longest_match_prefers_toon_dark_magician_girl() {
        let ner = NerEngine::new(vec![
            GazetteerEntry {
                canonical_name: "Toon".to_string(),
                card_id: None,
                setcode: Some(0x62),
                is_counter: false,
            },
            GazetteerEntry {
                canonical_name: "Dark Magician".to_string(),
                card_id: Some(46986414),
                setcode: Some(0x10a2),
                is_counter: false,
            },
            GazetteerEntry {
                canonical_name: "Dark Magician Girl".to_string(),
                card_id: Some(38033121),
                setcode: Some(0x20a2),
                is_counter: false,
            },
            GazetteerEntry {
                canonical_name: "Toon Dark Magician Girl".to_string(),
                card_id: Some(90960358),
                setcode: Some(0x62),
                is_counter: false,
            },
        ]);

        let hits =
            ner.find_longest_matches("Special Summon 1 Toon Dark Magician Girl from your hand");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].1.canonical_name, "Toon Dark Magician Girl");
        assert_eq!(hits[0].1.card_id, Some(90960358));
    }

    #[test]
    fn disambiguates_eye_of_timaeus_archetype_vs_card() {
        let ner = NerEngine::new(vec![GazetteerEntry {
            canonical_name: "Dark Magician".to_string(),
            card_id: Some(46986414),
            setcode: Some(0x10a2),
            is_counter: false,
        }]);

        let timaeus = r#"Target 1 "Dark Magician" monster you control"#;
        let leaves = annotate_clause_span(timaeus, Span::new(0, timaeus.len()), &ner, None);
        let entities: Vec<_> = leaves
            .iter()
            .filter(|l| !matches!(l.entity, EntitySpan::PlainText))
            .collect();
        assert_eq!(entities.len(), 1);
        assert!(matches!(
            &entities[0].entity,
            EntitySpan::Archetype { name, .. } if name == "Dark Magician"
        ));

        let circle = r#"Add 1 "Dark Magician" from your Deck to your hand"#;
        let leaves2 = annotate_clause_span(circle, Span::new(0, circle.len()), &ner, None);
        let entities2: Vec<_> = leaves2
            .iter()
            .filter(|l| !matches!(l.entity, EntitySpan::PlainText))
            .collect();
        assert_eq!(entities2.len(), 1);
        assert!(matches!(
            &entities2[0].entity,
            EntitySpan::Card { id: 46986414, name } if name == "Dark Magician"
        ));
    }

    #[test]
    fn winnow_archetype_grammar_handles_compositional_modifiers_and_in_its_text_card_mentions() {
        // 1. Compositional post-quote modifiers: `"Number" Dragon Xyz Monster`, `"Amazoness" Warrior monster`, `"Qli" Tributes`
        assert_eq!(
            detect_archetype_category_suffix(" Dragon Xyz Monster from your Extra Deck", false),
            Some("Xyz Monster".to_string())
        );
        assert_eq!(
            detect_archetype_category_suffix(" Warrior monster in your GY", false),
            Some("monster".to_string())
        );
        assert_eq!(
            detect_archetype_category_suffix(" or \"Shiranui\" Synchro or Link Monster", false),
            Some("monster".to_string())
        );
        assert_eq!(
            detect_archetype_category_suffix(" Tributes to Normal Summon", false),
            Some("monsters".to_string())
        );
        assert_eq!(
            detect_archetype_category_suffix(" / \"Fire Formation\" cards", false),
            Some("cards".to_string())
        );
        assert_eq!(
            detect_archetype_category_suffix(" and/or 1 \"Constellar\" card", false),
            Some("card".to_string())
        );
        assert_eq!(
            detect_archetype_category_suffix(" or 1 \"Branded\" Spell/Trap", true),
            None
        );
        assert_eq!(
            detect_archetype_category_suffix(
                " or Level 4 or higher Machine-Type \"Morphtronic\" monster",
                true
            ),
            None
        );

        // 2. `"specifically lists the card 'X' in its text"` must classify as EntitySpan::Card, NOT Archetype!
        let ner = NerEngine::new(vec![GazetteerEntry {
            canonical_name: "Elemental HERO Neos".to_string(),
            card_id: Some(89943723),
            setcode: Some(0x3008),
            is_counter: false,
        }]);
        let brave_neos = r#"Add 1 Spell/Trap that specifically lists the card "Elemental HERO Neos" in its text from your Deck to your hand."#;
        let leaves = annotate_clause_span(brave_neos, Span::new(0, brave_neos.len()), &ner, None);
        let card_entities: Vec<_> = leaves
            .iter()
            .filter(|l| matches!(l.entity, EntitySpan::Card { id: 89943723, .. }))
            .collect();
        assert_eq!(card_entities.len(), 1);
    }

    #[test]
    fn lookup_single_card_id_and_annotate_clause_do_not_initialize_full_automaton() {
        let full = CardIndex::cached_corpus_index();
        let sample_cards: Vec<_> = [46986414u32, 38033121, 92714517, 23020408, 47222536]
            .into_iter()
            .filter_map(|id| full.get_card(id).cloned())
            .collect();
        let index = CardIndex::from_cards_and_archetypes(
            sample_cards,
            vec![
                ygo_psct_core::archetype::ArchetypeEntry {
                    setcode: 0x17f,
                    name: "Labrynth".to_string(),
                },
                ygo_psct_core::archetype::ArchetypeEntry {
                    setcode: 0x182,
                    name: "Tearlaments".to_string(),
                },
            ],
        );
        let ner = index.ner();
        assert!(
            !ner.is_automaton_initialized(),
            "CardIndex construction must not eagerly initialize full AhoCorasick automaton"
        );

        // 1. Exact card lookups (case-insensitive) resolve in O(1) without building the automaton
        assert_eq!(
            lookup_single_card_id("Dark Magician", ner, Some(&index)),
            Some(46986414)
        );
        assert_eq!(
            lookup_single_card_id("dark magician", ner, Some(&index)),
            Some(46986414)
        );
        assert_eq!(
            lookup_single_card_id("DARK MAGICIAN GIRL", ner, None),
            Some(38033121)
        );
        assert!(!ner.is_automaton_initialized());

        // 2. Non-exact / archetype / substring misses return None without building the automaton
        for miss in [
            "Labrynth",
            "Tearlaments",
            "Dark Magician monster",
            "Nonexistent Card Name",
            "Special Summon 1 Dark Magician",
        ] {
            assert_eq!(lookup_single_card_id(miss, ner, Some(&index)), None);
            assert_eq!(lookup_single_card_id(miss, ner, None), None);
        }
        assert!(
            !ner.is_automaton_initialized(),
            "lookup_single_card_id misses must never trigger lazy AhoCorasick compilation"
        );

        // 3. Full clause annotation with quoted archetypes and cards also keeps the automaton uninitialized
        let clause = r#"Special Summon 1 "Labrynth" monster from your hand or Deck, then add 1 "Dark Magician" from your GY to your hand."#;
        let leaves = annotate_clause_span(clause, Span::new(0, clause.len()), ner, Some(&index));
        assert!(leaves.iter().any(
            |l| matches!(&l.entity, EntitySpan::Archetype { name, .. } if name == "Labrynth")
        ));
        assert!(leaves.iter().any(
            |l| matches!(&l.entity, EntitySpan::Card { id: 46986414, name } if name == "Dark Magician")
        ));
        assert!(!ner.is_automaton_initialized());
    }
}

pub mod visualizer_tests {
    use ygo_psct_core::types::ConjunctionKind;
    use ygo_psct_core::visualizer::*;

    #[test]
    fn twin_twisters_cost_vs_dark_world_dealings_effect_discard() {
        let twin_cost = "Discard 1 card, then target up to 2 Spells/Traps on the field";
        let steps = extract_steps_from_clause(twin_cost, StepTiming::Cost, None, None);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].timing, StepTiming::Cost);
        assert_eq!(steps[0].move_reason, Some(MoveReason::Discard));
        assert_eq!(steps[0].from_zones, vec![DuelZone::Hand]);
        assert_eq!(steps[0].to_zone, Some(DuelZone::GY));

        let dwd_res2 = "each player discards 1 card.";
        let steps2 = extract_steps_from_clause(
            dwd_res2,
            StepTiming::Resolution,
            Some(ConjunctionKind::Then),
            None,
        );
        assert_eq!(steps2.len(), 1);
        assert_eq!(steps2[0].timing, StepTiming::Resolution);
        assert_eq!(steps2[0].conjunction, Some(ConjunctionKind::Then));
        assert_eq!(steps2[0].move_reason, Some(MoveReason::Discard));
    }

    #[test]
    fn infers_accurate_zones_for_branded_fusion_and_tearlaments_kitkallos() {
        // Branded Fusion: SpecialSummon from ExtraDeck only (ignoring "using 2 monsters from your hand, Deck, or field")
        let branded = "Fusion Summon 1 Fusion Monster that mentions \"Fallen of Albaz\" as material from your Extra Deck, using 2 monsters from your hand, Deck, or field as Fusion Material.";
        let branded_steps = extract_steps_from_clause(branded, StepTiming::Resolution, None, None);
        assert_eq!(branded_steps.len(), 1);
        assert_eq!(
            branded_steps[0].move_reason,
            Some(MoveReason::SpecialSummon)
        );
        assert_eq!(branded_steps[0].from_zones, vec![DuelZone::ExtraDeck]);
        assert_eq!(branded_steps[0].to_zone, Some(DuelZone::MonsterZone));

        // Tearlaments Kitkallos Effect ②: Special Summon from Hand or GY -> MonsterZone, then send targeted monster from MonsterZone -> GY
        let kit_ss = "Special Summon 1 \"Tearlaments\" monster from your hand or GY";
        let kit_ss_steps = extract_steps_from_clause(kit_ss, StepTiming::Resolution, None, None);
        assert_eq!(kit_ss_steps.len(), 1);
        assert_eq!(
            kit_ss_steps[0].from_zones,
            vec![DuelZone::Hand, DuelZone::GY]
        );
        assert_eq!(kit_ss_steps[0].to_zone, Some(DuelZone::MonsterZone));

        let kit_send = "send the targeted monster to the GY.";
        let kit_send_steps = extract_steps_from_clause(
            kit_send,
            StepTiming::Resolution,
            Some(ConjunctionKind::AndIfYouDo),
            None,
        );
        assert_eq!(kit_send_steps.len(), 1);
        assert_eq!(kit_send_steps[0].from_zones, vec![DuelZone::MonsterZone]);
        assert_eq!(kit_send_steps[0].to_zone, Some(DuelZone::GY));
    }
}

pub mod svg_card_tests {
    use ygo_psct_core::db::CardIndex;
    use ygo_psct_core::svg_card::*;

    #[test]
    fn lore_typography_maintains_screen_readable_font_sizes_across_all_lengths() {
        // Short Normal Monster flavor text (e.g. Dark Magician, 51 chars)
        let (dm_px, dm_lh) = compute_lore_typography(51, true);
        assert!(
            dm_px >= 32.0,
            "Expected >= 32px for short monster flavor text, got {dm_px}"
        );
        assert!(dm_lh >= 1.24);

        // Medium Normal Monster flavor text (e.g. Blue-Eyes White Dragon, 150 chars)
        let (bewd_px, bewd_lh) = compute_lore_typography(150, true);
        assert!(
            bewd_px >= 29.5,
            "Expected >= 29.5px for medium monster flavor text, got {bewd_px}"
        );
        assert!(bewd_lh >= 1.22);

        // Long Effect Monster text (e.g. Relinquished / Nirvana High Paladin / Dragoon, 450+ chars)
        let (long_px, long_lh) = compute_lore_typography(550, true);
        assert!(
            long_px >= 26.5,
            "Expected >= 26.5px minimum SVG font size for long monster text so it remains readable and scrolls, got {long_px}"
        );
        assert!(long_lh >= 1.20);

        // Spells and Traps
        let (short_spell_px, _) = compute_lore_typography(100, false);
        let (long_spell_px, _) = compute_lore_typography(620, false);
        assert!(short_spell_px >= 31.0);
        assert!(long_spell_px >= 26.5);

        // Verify across a bounded representative slice of the cached corpus index
        let index = CardIndex::cached_corpus_index();
        const SAMPLE_IDS: &[u32] = &[
            46986414, 38033121, 23020408, 47222536, 1784686, 43898403, 70095154, 84013237,
            76794549, 86066372, 92714517, 37818794, 44508094, 84815190, 29301450, 14558127,
        ];
        for card in SAMPLE_IDS
            .iter()
            .filter_map(|&id| index.get_card(id))
            .chain(index.cards().iter().take(48))
        {
            let layout = compute_card_svg_layout(card);
            assert!(
                layout.lore_box.font_size_px >= 26.5,
                "Card {} (#{}) lore_box.font_size_px too small: {}",
                card.name,
                card.id,
                layout.lore_box.font_size_px
            );
        }
    }
}

pub mod fuzzy_tests {
    use ygo_psct_core::db::CardIndex;
    use ygo_psct_core::fuzzy::*;

    const TORTURE_QUERIES: &[(&str, &str)] = &[
        // Exact / ambiguous base
        ("dark magician", "Dark Magician"),
        ("utopia", "Number 39: Utopia"),
        // Missing / joined punctuation
        ("sp little knight", "S:P Little Knight"),
        ("dd crow", "D.D. Crow"),
        ("ddd wave high king caesar", "D/D/D Wave High King Caesar"),
        ("blue eyes white dragon", "Blue-Eyes White Dragon"),
        ("blueeyes white dragon", "Blue-Eyes White Dragon"),
        ("magicians rod", "Magician's Rod"),
        ("magician's souls", "Magicians' Souls"),
        ("evil twin ki sikil", "Evil★Twin Ki-sikil"),
        ("eviltwin kisikil", "Evil★Twin Ki-sikil"),
        ("maliss p march hare", "Maliss <P> March Hare"),
        ("k9 00 lupis", "K9-ØØ Lupis"),
        // Typos & transpositions
        ("barone de fluer", "Baronne de Fleur"),
        ("tearlament kitkalos", "Tearlaments Kitkallos"),
        ("solem judgement", "Solemn Judgment"),
        ("infinte impermanance", "Infinite Impermanence"),
        ("pot of prospertiy", "Pot of Prosperity"),
        // Incomplete / dropped / reordered / initialisms
        ("ash blos", "Ash Blossom & Joyous Spring"),
        ("chaos max", "Blue-Eyes Chaos MAX Dragon"),
        ("aa zeus", "Divine Arsenal AA-ZEUS - Sky Thunder"),
        ("blue eyes dragon", "Blue-Eyes White Dragon"),
        ("fleur baronne", "Baronne de Fleur"),
        ("bewd", "Blue-Eyes White Dragon"),
        ("dmg", "Dark Magician Girl"),
    ];

    #[test]
    fn torture_queries_rank_top_1_on_candidate_set() {
        let candidate_names = [
            "Dark Magician",
            "Dark Magician Girl",
            "Toon Dark Magician",
            "Skilled Dark Magician",
            "Number 39: Utopia",
            "Number 39: Utopia Double",
            "Number 39: Utopia Rising",
            "Number S39: Utopia the Lightning",
            "S:P Little Knight",
            "I:P Masquerena",
            "D.D. Crow",
            "D.D. Warrior Lady",
            "D/D/D Wave High King Caesar",
            "D/D/D Wave King Caesar",
            "Blue-Eyes White Dragon",
            "Blue-Eyes Alternative White Dragon",
            "Blue-Eyes Jet Dragon",
            "Blue-Eyes Chaos MAX Dragon",
            "Magician's Rod",
            "Magicians' Souls",
            "Evil★Twin Ki-sikil",
            "Evil★Twin Lil-la",
            "Evil★Twins Ki-sikil & Lil-la",
            "Maliss <P> March Hare",
            "Maliss <P> White Rabbit",
            "K9-ØØ Lupis",
            "Baronne de Fleur",
            "Chevalier de Fleur",
            "Tearlaments Kitkallos",
            "Tearlaments Reinoheart",
            "Solemn Judgment",
            "Solemn Warning",
            "Infinite Impermanence",
            "Pot of Prosperity",
            "Pot of Desires",
            "Ash Blossom & Joyous Spring",
            "Divine Arsenal AA-ZEUS - Sky Thunder",
        ];

        let entries: Vec<(&str, SearchEntry)> = candidate_names
            .iter()
            .map(|&name| {
                let mentions = match name {
                    "Dark Magician" => 40,
                    "Blue-Eyes White Dragon" => 35,
                    "Number 39: Utopia" => 20,
                    _ => 0,
                };
                (name, SearchEntry::new(name, mentions))
            })
            .collect();

        for &(query_str, expected_top) in TORTURE_QUERIES {
            let pq = PreparedQuery::new(query_str);
            let mut scored: Vec<(i32, &str)> = entries
                .iter()
                .filter_map(|(name, entry)| entry.score(&pq).map(|s| (s, *name)))
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
            assert!(
                !scored.is_empty(),
                "Query '{query_str}' returned no matches"
            );
            assert_eq!(
                scored[0].1,
                expected_top,
                "Query '{query_str}' expected Top-1 '{expected_top}', got '{}' (top 3: {:?})",
                scored[0].1,
                &scored[..scored.len().min(3)]
            );
        }
    }

    pub fn verify_torture_queries_against_full_14k_corpus(index: &CardIndex) {
        for &(query_str, expected_top) in TORTURE_QUERIES.iter().step_by(5) {
            let (total, results) = index.search_cards_by_name(query_str, None, 5);
            assert!(total > 0, "Query '{query_str}' returned 0 results");
            assert_eq!(
                results[0].name, expected_top,
                "Full corpus query '{query_str}' expected Top-1 '{expected_top}', got '{}'",
                results[0].name
            );
        }

        // Verify description-only words do NOT match cards whose names do not match
        let (_, excavate_hits) = index.search_cards_by_name("excavate", None, 20);
        assert!(
            !excavate_hits.iter().any(|c| c.name == "Pot of Prosperity"),
            "Description-only word 'excavate' must not match 'Pot of Prosperity' in name-only search"
        );
    }

    #[test]
    fn packed_search_entry_and_ordered_query_preserve_tokens_and_cutoff_invariants() {
        let entry = SearchEntry::new("Blue-Eyes White Dragon", 35);
        assert_eq!(entry.spaced(), "blue eyes white dragon");
        assert_eq!(entry.initials(), "bewd");
        let collected_tokens: Vec<&str> = entry.tokens().collect();
        assert_eq!(
            collected_tokens,
            vec!["blue", "eyes", "white", "dragon", "blueeyes"]
        );

        // Multi-word queries with short exact/prefix tokens (`qlen <= 2`, `max_dist == 0`) must evaluate
        // the `max_dist == 0` tokens before fuzzy OSA tokens (`max_dist > 0`), while preserving `query.spaced`.
        let pq_short_last = PreparedQuery::new("dark m");
        assert_eq!(pq_short_last.spaced, "dark m");
        assert_eq!(pq_short_last.tokens[0].0, "m");
        assert_eq!(pq_short_last.tokens[1].0, "dark");

        let pq_two_char_last = PreparedQuery::new("magician da");
        assert_eq!(pq_two_char_last.spaced, "magician da");
        assert_eq!(pq_two_char_last.tokens[0].0, "da");
        assert_eq!(pq_two_char_last.tokens[1].0, "magician");

        // Verify score parity across prefix + fuzzy combinations where earlier card tokens hit `best >= 205` or `best >= 110`
        let dm = SearchEntry::new("Dark Magician", 40);
        let dmg = SearchEntry::new("Dark Magician Girl", 10);
        assert!(dm.score(&pq_short_last).unwrap() > dmg.score(&pq_short_last).unwrap());
        assert!(dm.score(&pq_two_char_last).is_some());
    }

    #[test]
    fn match_tier_classifies_all_six_tiers_compound_tokens_apostrophes_and_initialism_precedence() {
        // Strict best-to-worst enum ordering across all 6 tiers
        assert!(MatchTier::ExactName < MatchTier::ExactTokens);
        assert!(MatchTier::ExactTokens < MatchTier::PrefixTokens);
        assert!(MatchTier::PrefixTokens < MatchTier::Initialism);
        assert!(MatchTier::Initialism < MatchTier::FuzzyDist1);
        assert!(MatchTier::FuzzyDist1 < MatchTier::FuzzyDist2);

        // Empty query classifies as ExactName
        let empty = PreparedQuery::new("   ");
        assert_eq!(
            match_tier_name("Dark Magician", &empty),
            Some(MatchTier::ExactName)
        );

        // ExactName (including apostrophe elision and punctuation folding)
        assert_eq!(
            match_tier_name("Rainbow Bridge", &PreparedQuery::new("Rainbow Bridge")),
            Some(MatchTier::ExactName)
        );
        assert_eq!(
            match_tier_name("Magician's Rod", &PreparedQuery::new("magicians rod")),
            Some(MatchTier::ExactName)
        );
        assert_eq!(
            match_tier_name("Magicians' Souls", &PreparedQuery::new("magician's souls")),
            Some(MatchTier::ExactName)
        );
        assert_eq!(
            match_tier_name("Maxx \"C\"", &PreparedQuery::new("maxx c")),
            Some(MatchTier::ExactName)
        );

        // ExactTokens (single-token, multi-token subset, and joined compound tokens like "S:P" -> "sp")
        let q_rainbow = PreparedQuery::new("Rainbow");
        assert_eq!(
            match_tier_name("Rainbow Bridge Bifrost", &q_rainbow),
            Some(MatchTier::ExactTokens)
        );
        assert_eq!(
            match_tier_name("Rainbow Dragon", &q_rainbow),
            Some(MatchTier::ExactTokens)
        );
        assert_eq!(
            match_tier_name(
                "Rainbow Bridge Bifrost",
                &PreparedQuery::new("Rainbow Bridge")
            ),
            Some(MatchTier::ExactTokens)
        );

        // Compound token "sp" ranks S:P Little Knight (ExactTokens) ahead of prefix matches like Spring (PrefixTokens)
        let q_sp = PreparedQuery::new("sp");
        assert_eq!(
            match_tier_name("S:P Little Knight", &q_sp),
            Some(MatchTier::ExactTokens)
        );
        assert_eq!(
            match_tier_name("Ash Blossom & Joyous Spring", &q_sp),
            Some(MatchTier::PrefixTokens)
        );
        assert_eq!(
            match_tier_name("S:P Little Knight", &PreparedQuery::new("sp little knight")),
            Some(MatchTier::ExactTokens)
        );

        // PrefixTokens (zero typos, at least one prefix token)
        assert_eq!(
            match_tier_name("Dark Magician", &PreparedQuery::new("dark mag")),
            Some(MatchTier::PrefixTokens)
        );
        assert_eq!(
            match_tier_name("Rainbow Bridge", &PreparedQuery::new("rain")),
            Some(MatchTier::PrefixTokens)
        );

        // Initialism vs ExactTokens / PrefixTokens / FuzzyDist1 precedence:
        // "ash": ExactTokens > PrefixTokens > Initialism > FuzzyDist1
        let q_ash = PreparedQuery::new("ash");
        assert_eq!(
            match_tier_name("Ash Blossom & Joyous Spring", &q_ash),
            Some(MatchTier::ExactTokens)
        );
        assert_eq!(
            match_tier_name("Ash Storm Hurricane", &q_ash),
            Some(MatchTier::ExactTokens)
        );
        assert_eq!(
            match_tier_name("Ashen Storm Hurricane", &q_ash),
            Some(MatchTier::PrefixTokens)
        );
        assert_eq!(
            match_tier_name("Armed Sea Hunter", &q_ash),
            Some(MatchTier::Initialism)
        );
        assert_eq!(
            match_tier_name("Ask Storm Hurricane", &q_ash),
            Some(MatchTier::Initialism)
        );

        // "pot": ExactTokens ("Pot of Prosperity") > Initialism ("Princess of Tsurugi") > FuzzyDist1 ("Hot Red Dragon")
        let q_pot = PreparedQuery::new("pot");
        assert_eq!(
            match_tier_name("Pot of Prosperity", &q_pot),
            Some(MatchTier::ExactTokens)
        );
        assert_eq!(
            match_tier_name("Princess of Tsurugi", &q_pot),
            Some(MatchTier::Initialism)
        );
        assert_eq!(
            match_tier_name("Hot Red Dragon Archfiend", &q_pot),
            Some(MatchTier::FuzzyDist1)
        );

        // "dmg": Initialism ("Dark Magician Girl") > FuzzyDist1 ("Fossil Dig")
        let q_dmg = PreparedQuery::new("dmg");
        assert_eq!(
            match_tier_name("Dark Magician Girl", &q_dmg),
            Some(MatchTier::Initialism)
        );
        assert_eq!(
            match_tier_name("Fossil Dig", &q_dmg),
            Some(MatchTier::FuzzyDist1)
        );

        // 2-char query does NOT trigger Initialism
        assert_eq!(
            match_tier_name("Dark Magician", &PreparedQuery::new("dm")),
            None
        );

        // FuzzyDist1 (worst token OSA distance == 1) and FuzzyDist2 (worst token OSA distance == 2)
        assert_eq!(
            match_tier_name("Baronne de Fleur", &PreparedQuery::new("barone de fluer")),
            Some(MatchTier::FuzzyDist1)
        );
        assert_eq!(
            match_tier_name("Solemn Judgment", &PreparedQuery::new("solem judgement")),
            Some(MatchTier::FuzzyDist1)
        );
        assert_eq!(
            match_tier_name("Battlewasp - Twinbow the Attacker", &q_rainbow),
            Some(MatchTier::FuzzyDist2)
        );

        // Non-matching queries return None
        assert_eq!(
            match_tier_name("Pot of Prosperity", &PreparedQuery::new("excavate")),
            None
        );
        assert_eq!(
            match_tier_name("Dark Magician", &PreparedQuery::new("zzzzzz")),
            None
        );

        // SearchEntry::match_tier matches match_tier_name and is independent of centrality/mentions_count
        let low_cent = SearchEntry::new("Rainbow Bridge Bifrost", 0);
        let high_cent = SearchEntry::new("Rainbow Bridge Bifrost", 500);
        assert_eq!(
            low_cent.match_tier(&q_rainbow),
            high_cent.match_tier(&q_rainbow)
        );
        assert_eq!(
            low_cent.match_tier(&q_rainbow),
            match_tier_name("Rainbow Bridge Bifrost", &q_rainbow)
        );
    }
}

pub mod yugilife_tests {
    use ygo_psct_core::yugilife::*;

    #[test]
    fn yugilife_polynomial_color_grading_evaluates_all_series_10_presets() {
        let base_effect_orange = [190u8, 100, 40];
        assert_eq!(
            apply_yugilife_polynomial_rgb(
                base_effect_orange,
                YugilifePresetName::EffectFrameIdentityS10
            ),
            base_effect_orange
        );

        let normal_yellow =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::NormalFrameS10);
        let spell_teal =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::SpellFrameS10);
        let trap_magenta =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::TrapFrameS10);
        let fusion_purple =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::FusionFrameS10);
        let synchro_white =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::SynchroFrameS10);
        let ritual_blue =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::RitualFrameS10);
        let token_grey =
            apply_yugilife_polynomial_rgb(base_effect_orange, YugilifePresetName::TokenFrameS10);

        // Verify distinct chromatic identities produced by yugilife's Series 10 polynomials
        assert_ne!(normal_yellow, base_effect_orange);
        assert!(
            spell_teal[1] > spell_teal[0],
            "Spell frame must shift toward teal/green"
        );
        assert!(
            trap_magenta[0] > trap_magenta[1],
            "Trap frame must shift toward magenta"
        );
        assert!(
            fusion_purple[2] > base_effect_orange[2],
            "Fusion frame must increase blue channel"
        );
        assert!(
            synchro_white[0] > 170 && synchro_white[1] > 160,
            "Synchro frame must be bright silver-white"
        );
        assert!(
            ritual_blue[2] > ritual_blue[0],
            "Ritual frame must shift toward blue"
        );
        assert_ne!(token_grey, base_effect_orange);
    }

    #[test]
    fn yugilife_generated_svg_data_uris_cover_all_12_frames_and_sprites() {
        let assets = yugilife_assets();
        for uri in [
            &assets.frame_normal,
            &assets.frame_effect,
            &assets.frame_ritual,
            &assets.frame_fusion,
            &assets.frame_synchro,
            &assets.frame_xyz,
            &assets.frame_pendulum_normal,
            &assets.frame_pendulum_effect,
            &assets.frame_link,
            &assets.frame_token,
            &assets.frame_spell,
            &assets.frame_trap,
        ] {
            assert!(uri.starts_with("data:image/svg+xml;utf8,"));
            assert!(uri.contains("data-yugilife-series='10'"));
        }

        // Verify all 9 attribute/spell/trap orb Data URIs preserve intact UTF-8 kanji without Latin-1 mojibake
        for (orb_uri, expected_kanji) in [
            (&assets.orb_spell, "魔"),
            (&assets.orb_trap, "罠"),
            (&assets.orb_dark, "闇"),
            (&assets.orb_light, "光"),
            (&assets.orb_earth, "地"),
            (&assets.orb_water, "水"),
            (&assets.orb_fire, "炎"),
            (&assets.orb_wind, "風"),
            (&assets.orb_divine, "神"),
        ] {
            assert!(
                orb_uri.contains(expected_kanji),
                "Expected orb Data URI to contain intact UTF-8 kanji '{expected_kanji}', got {orb_uri}"
            );
            assert!(
                !orb_uri.contains('ç') && !orb_uri.contains('é'),
                "Orb Data URI must not contain Latin-1 mojibake: {orb_uri}"
            );
        }
    }
}

pub mod db_tests {
    use ygo_psct_core::db::*;
    use ygo_psct_core::fuzzy::PreparedQuery;
    use ygo_psct_core::query::CardSearchFilter;

    fn sample_small_corpus_index() -> CardIndex {
        let full = CardIndex::cached_corpus_index();
        const SAMPLE_IDS: &[u32] = &[
            46986414, // Dark Magician
            38033121, // Dark Magician Girl
            90960358, // Toon Dark Magician Girl
            7084129,  // Magician's Rod
            23020408, // Soul Servant
            47222536, // Dark Magical Circle
            1784686,  // The Eye of Timaeus
            89631139, // Blue-Eyes White Dragon
            86066372, // Accesscode Talker
            92714517, // Big Welcome Labrynth
            76794549, // Astrograph Sorcerer
            84013237, // Number 39: Utopia
            43898403, // Twin Twisters
            70095154, // Cyber Dragon
            23893227, // Cyber Dragon Core
            29301450, // S:P Little Knight
            14558127, // Ash Blossom & Joyous Spring
            37818794, // Red-Eyes Dark Dragoon
            44508094, // Stardust Dragon
            84815190, // Baronne de Fleur
        ];
        let cards: Vec<CardData> = SAMPLE_IDS
            .iter()
            .filter_map(|&id| full.get_card(id).cloned())
            .collect();
        let archetypes = vec![
            ArchetypeEntry {
                setcode: 0x10a2,
                name: "Dark Magician".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x30a2,
                name: "Dark Magician Girl".to_string(),
            },
            ArchetypeEntry {
                setcode: 0xdd,
                name: "Blue-Eyes".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x17f,
                name: "Labrynth".to_string(),
            },
        ];
        CardIndex::from_cards_and_archetypes(cards, archetypes)
    }

    #[test]
    fn cached_corpus_index_returns_same_static_pointer_and_loads_full_corpus() {
        let first = CardIndex::cached_corpus_index();
        let second = CardIndex::cached_corpus_index();
        assert!(
            std::ptr::eq(first, second),
            "CardIndex::cached_corpus_index() must return the exact same OnceLock-cached &'static reference"
        );
        assert!(
            first.cards().len() > 14_000,
            "Full corpus index must contain >14,000 cards, got {}",
            first.cards().len()
        );
    }

    #[test]
    fn bincode_snapshot_enforces_version_header_and_rejects_stale_v1_bytes() {
        let index = sample_small_corpus_index();
        let mut bytes = index.to_bincode_bytes().expect("serialize v3 snapshot");
        assert!(bytes.len() > 64);
        assert_eq!(
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            CARD_INDEX_SNAPSHOT_VERSION
        );
        assert_eq!(CARD_INDEX_SNAPSHOT_VERSION, 3);

        let restored = CardIndex::from_bincode_bytes(&bytes).expect("deserialize v3 snapshot");
        assert_eq!(restored.cards(), index.cards());
        assert_eq!(restored.archetypes(), index.archetypes());
        assert_eq!(
            restored.archetype_registry().resolved_archetypes(),
            index.archetype_registry().resolved_archetypes()
        );

        // Simulating a stale v1 or v2 cached IndexedDB blob must immediately fail
        for stale_ver in [1u32, 2u32] {
            bytes[0..4].copy_from_slice(&stale_ver.to_le_bytes());
            assert!(
                CardIndex::from_bincode_bytes(&bytes).is_err(),
                "from_bincode_bytes must reject stale v{stale_ver} snapshot header"
            );
        }

        // Truncated bytes must also fail cleanly
        assert!(CardIndex::from_bincode_bytes(&[3, 0]).is_err());
    }

    /// Removes `//` line comments and `/* ... */` block comments from TypeScript source while
    /// preserving line structure and string/template literal contents.
    fn strip_ts_comments(src: &str) -> String {
        #[derive(Clone, Copy, PartialEq)]
        enum State {
            Code,
            Single,
            Double,
            Template,
            LineComment,
            BlockComment,
        }
        let chars: Vec<char> = src.chars().collect();
        let mut out = String::with_capacity(src.len());
        let mut state = State::Code;
        let mut i = 0usize;
        while i < chars.len() {
            let c = chars[i];
            let next = chars.get(i + 1).copied();
            match state {
                State::Code => {
                    if c == '/' && next == Some('/') {
                        state = State::LineComment;
                        out.push_str("  ");
                        i += 2;
                        continue;
                    }
                    if c == '/' && next == Some('*') {
                        state = State::BlockComment;
                        out.push_str("  ");
                        i += 2;
                        continue;
                    }
                    match c {
                        '\'' => state = State::Single,
                        '"' => state = State::Double,
                        '`' => state = State::Template,
                        _ => {}
                    }
                    out.push(c);
                }
                State::Single | State::Double | State::Template => {
                    let quote = match state {
                        State::Single => '\'',
                        State::Double => '"',
                        _ => '`',
                    };
                    if c == '\\' {
                        out.push(c);
                        if let Some(&escaped) = chars.get(i + 1) {
                            out.push(escaped);
                            i += 2;
                            continue;
                        }
                    } else if c == quote {
                        state = State::Code;
                    }
                    out.push(c);
                }
                State::LineComment => {
                    if c == '\n' {
                        state = State::Code;
                        out.push('\n');
                    } else {
                        out.push(' ');
                    }
                }
                State::BlockComment => {
                    if c == '*' && next == Some('/') {
                        state = State::Code;
                        out.push_str("  ");
                        i += 2;
                        continue;
                    }
                    if c == '\n' {
                        out.push('\n');
                    } else {
                        out.push(' ');
                    }
                }
            }
            i += 1;
        }
        out
    }

    /// Extracts the right-hand side of a unique top-level `[export] const <NAME> = <expr>;`
    /// declaration from TS source. Comments are stripped first, indented/local declarations are
    /// ignored, the identifier must match exactly, and duplicate top-level declarations fail.
    fn ts_const_rhs(src: &str, const_name: &str) -> Result<String, String> {
        let stripped = strip_ts_comments(src);
        let mut found: Vec<(usize, String)> = Vec::new();
        for (line_idx, line) in stripped.lines().enumerate() {
            // Top-level declarations start in column 0; indented declarations live inside a
            // namespace, function, class, or other nested scope.
            if line.starts_with(|c: char| c.is_whitespace()) {
                continue;
            }
            let mut rest = line;
            if let Some(after_export) = rest.strip_prefix("export ") {
                rest = after_export.trim_start();
            }
            let Some(after_const) = rest.strip_prefix("const ") else {
                continue;
            };
            let after_const = after_const.trim_start();
            let ident_len = after_const
                .char_indices()
                .take_while(|&(_, c)| c == '_' || c == '$' || c.is_alphanumeric())
                .last()
                .map(|(idx, c)| idx + c.len_utf8())
                .unwrap_or(0);
            if ident_len == 0 || &after_const[..ident_len] != const_name {
                continue;
            }
            let after_ident = after_const[ident_len..].trim_start();
            let Some(rhs) = after_ident.strip_prefix('=') else {
                return Err(format!(
                    "line {}: top-level `const {const_name}` has no initializer",
                    line_idx + 1
                ));
            };
            if rhs.starts_with(['=', '>']) {
                continue;
            }
            found.push((
                line_idx + 1,
                rhs.trim().trim_end_matches(';').trim().to_string(),
            ));
        }
        match found.len() {
            0 => Err(format!(
                "no top-level `const {const_name}` declaration found"
            )),
            1 => Ok(found.remove(0).1),
            n => Err(format!(
                "expected a unique top-level `const {const_name}` declaration, found {n} at lines {}",
                found
                    .iter()
                    .map(|(line, _)| line.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    #[test]
    fn ts_const_rhs_ignores_comments_and_nested_scopes_and_requires_unique_match() {
        let src = r#"
// const VERSION = 99;
/* const VERSION = 98; */
const VERSION_EXTRA = 97;
export const VERSION = 3;
function nested() {
  const VERSION = 96;
}
const URL = "http://example.com/*not a comment*/";
"#;
        assert_eq!(ts_const_rhs(src, "VERSION").unwrap(), "3");
        assert_eq!(ts_const_rhs(src, "VERSION_EXTRA").unwrap(), "97");
        assert_eq!(
            ts_const_rhs(src, "URL").unwrap(),
            "\"http://example.com/*not a comment*/\""
        );
        assert!(ts_const_rhs(src, "MISSING").is_err());
        assert!(ts_const_rhs(src, "VERSIO").is_err());

        let block_commented = "/*\nconst VERSION = 99;\n*/\nexport const VERSION = 3;\n";
        assert_eq!(ts_const_rhs(block_commented, "VERSION").unwrap(), "3");

        let duplicate = "export const VERSION = 3;\nexport const VERSION = 4;\n";
        assert!(ts_const_rhs(duplicate, "VERSION").is_err());
    }

    #[test]
    fn snapshot_version_is_consistent_across_rust_ts_binary_and_build_artifacts() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");

        // 1. TypeScript `PWA_INDEX_SNAPSHOT_VERSION` (single source of truth),
        //    `EXPECTED_INDEX_SNAPSHOT_VERSION`, and `INDEX_CACHE_KEY` must match Rust's
        //    `CARD_INDEX_SNAPSHOT_VERSION`.
        let protocol_ts_path = root.join("web/src/sw/protocol.ts");
        let protocol_ts =
            std::fs::read_to_string(&protocol_ts_path).expect("read web/src/sw/protocol.ts");
        let protocol_version_rhs = ts_const_rhs(&protocol_ts, "PWA_INDEX_SNAPSHOT_VERSION")
            .unwrap_or_else(|err| {
                panic!("resolve PWA_INDEX_SNAPSHOT_VERSION in web/src/sw/protocol.ts: {err}")
            });
        let protocol_version: u32 = protocol_version_rhs.parse::<u32>().unwrap_or_else(|err| {
            panic!(
                "parse PWA_INDEX_SNAPSHOT_VERSION as u32 from web/src/sw/protocol.ts (`{protocol_version_rhs}`): {err}"
            )
        });
        assert_eq!(
            protocol_version, CARD_INDEX_SNAPSHOT_VERSION,
            "web/src/sw/protocol.ts PWA_INDEX_SNAPSHOT_VERSION ({protocol_version}) must match Rust CARD_INDEX_SNAPSHOT_VERSION ({CARD_INDEX_SNAPSHOT_VERSION})"
        );

        let idb_ts_path = root.join("web/src/index-idb-cache.ts");
        let idb_ts =
            std::fs::read_to_string(&idb_ts_path).expect("read web/src/index-idb-cache.ts");
        let idb_version_rhs = ts_const_rhs(&idb_ts, "EXPECTED_INDEX_SNAPSHOT_VERSION")
            .unwrap_or_else(|err| {
                panic!(
                    "resolve EXPECTED_INDEX_SNAPSHOT_VERSION in web/src/index-idb-cache.ts: {err}"
                )
            });
        let ts_version: u32 = match idb_version_rhs.parse::<u32>() {
            Ok(version) => version,
            Err(_) if idb_version_rhs == "PWA_INDEX_SNAPSHOT_VERSION" => protocol_version,
            Err(_) => panic!(
                "EXPECTED_INDEX_SNAPSHOT_VERSION must be a numeric literal or the `PWA_INDEX_SNAPSHOT_VERSION` alias, found `{idb_version_rhs}`"
            ),
        };
        assert_eq!(
            ts_version, CARD_INDEX_SNAPSHOT_VERSION,
            "web/src/index-idb-cache.ts EXPECTED_INDEX_SNAPSHOT_VERSION ({ts_version}) must match Rust CARD_INDEX_SNAPSHOT_VERSION ({CARD_INDEX_SNAPSHOT_VERSION})"
        );

        let cache_key_rhs = ts_const_rhs(&idb_ts, "INDEX_CACHE_KEY").unwrap_or_else(|err| {
            panic!("resolve INDEX_CACHE_KEY in web/src/index-idb-cache.ts: {err}")
        });
        let cache_key = cache_key_rhs.trim_matches('"');
        let (_, suffix) = cache_key.rsplit_once("-v").expect(
            "parse -v<N> version suffix from INDEX_CACHE_KEY in web/src/index-idb-cache.ts",
        );
        let cache_key_version: u32 = suffix.parse::<u32>().expect(
            "parse -v<N> version suffix from INDEX_CACHE_KEY in web/src/index-idb-cache.ts",
        );
        assert_eq!(
            cache_key_version, CARD_INDEX_SNAPSHOT_VERSION,
            "INDEX_CACHE_KEY version suffix (-v{cache_key_version}) must match Rust CARD_INDEX_SNAPSHOT_VERSION ({CARD_INDEX_SNAPSHOT_VERSION})"
        );

        // 2. Canonical `web/public/data/cards-index.bin` header must match `CARD_INDEX_SNAPSHOT_VERSION`
        //    and deserialize into the full >14,000-card corpus.
        let public_bin_path = root.join("web/public/data/cards-index.bin");
        let public_bytes =
            std::fs::read(&public_bin_path).expect("read web/public/data/cards-index.bin");
        assert!(public_bytes.len() >= 8);
        let public_header = u32::from_le_bytes([
            public_bytes[0],
            public_bytes[1],
            public_bytes[2],
            public_bytes[3],
        ]);
        assert_eq!(
            public_header, CARD_INDEX_SNAPSHOT_VERSION,
            "web/public/data/cards-index.bin header v{public_header} != CARD_INDEX_SNAPSHOT_VERSION v{CARD_INDEX_SNAPSHOT_VERSION}"
        );
        let full = CardIndex::cached_corpus_index();
        assert!(
            full.cards().len() > 14_000,
            "Expected >14,000 cards in full corpus index, got {}",
            full.cards().len()
        );

        // 3. If `web/dist/data/cards-index.bin` exists, it must not lag behind `CARD_INDEX_SNAPSHOT_VERSION`.
        let dist_bin_path = root.join("web/dist/data/cards-index.bin");
        if dist_bin_path.exists() {
            let dist_bytes =
                std::fs::read(&dist_bin_path).expect("read web/dist/data/cards-index.bin");
            assert!(dist_bytes.len() >= 8);
            let dist_header =
                u32::from_le_bytes([dist_bytes[0], dist_bytes[1], dist_bytes[2], dist_bytes[3]]);
            assert_eq!(
                dist_header, CARD_INDEX_SNAPSHOT_VERSION,
                "Stale web/dist/data/cards-index.bin header v{dist_header} != CARD_INDEX_SNAPSHOT_VERSION v{CARD_INDEX_SNAPSHOT_VERSION} — run `cd web && bun run build`"
            );
        }

        // 4. If `web/src/pkg/ygo_psct_wasm_bg.wasm` exists, fail loudly unless:
        //    - `web/src/pkg/ygo_psct_wasm.js` exports `card_index_snapshot_version`
        //    - the compiled WASM export `card_index_snapshot_version` actually returns
        //      `CARD_INDEX_SNAPSHOT_VERSION`.
        let wasm_path = root.join("web/src/pkg/ygo_psct_wasm_bg.wasm");
        let pkg_wasm_bytes = if wasm_path.exists() {
            let js_path = root.join("web/src/pkg/ygo_psct_wasm.js");
            let js_src = std::fs::read_to_string(&js_path)
                .expect("read web/src/pkg/ygo_psct_wasm.js alongside ygo_psct_wasm_bg.wasm");
            assert!(
                js_src
                    .lines()
                    .any(|l| l.trim_start().starts_with("export function card_index_snapshot_version(")),
                "web/src/pkg/ygo_psct_wasm.js must export `card_index_snapshot_version` — run `cd web && bun run build:wasm`"
            );
            assert!(
                js_src.contains("wasm.card_index_snapshot_version()"),
                "web/src/pkg/ygo_psct_wasm.js must delegate `card_index_snapshot_version()` to `wasm.card_index_snapshot_version()`"
            );

            let wasm_bytes =
                std::fs::read(&wasm_path).expect("read web/src/pkg/ygo_psct_wasm_bg.wasm");
            let wasm_version =
                decode_wasm_exported_const_u32(&wasm_bytes, "card_index_snapshot_version")
                    .unwrap_or_else(|err| {
                        panic!(
                            "Failed to verify compiled `card_index_snapshot_version` in web/src/pkg/ygo_psct_wasm_bg.wasm: {err} — run `cd web && bun run build:wasm`"
                        )
                    });
            assert_eq!(
                wasm_version, CARD_INDEX_SNAPSHOT_VERSION,
                "Stale web/src/pkg/ygo_psct_wasm_bg.wasm returns card_index_snapshot_version() = v{wasm_version} != Rust CARD_INDEX_SNAPSHOT_VERSION v{CARD_INDEX_SNAPSHOT_VERSION} — run `cd web && bun run build:wasm`"
            );
            Some(wasm_bytes)
        } else {
            None
        };

        // 5. If `web/dist/assets` contains built WASM artifacts, verify they stay consistent with
        //    `web/src/pkg/ygo_psct_wasm_bg.wasm` and `CARD_INDEX_SNAPSHOT_VERSION`. Production
        //    builds strip the raw `.wasm` payload and ship the hashed zstd sidecar
        //    `ygo_psct_wasm_bg.wasm-<hash>.zst` instead (see `stripRedundantRawWasmAssets` in
        //    `web/vite.config.ts`).
        const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
        let dist_assets_dir = root.join("web/dist/assets");
        if dist_assets_dir.is_dir() {
            let mut dist_wasm_paths: Vec<std::path::PathBuf> = Vec::new();
            let mut dist_wasm_zst_paths: Vec<std::path::PathBuf> = Vec::new();
            for entry in std::fs::read_dir(&dist_assets_dir).expect("read web/dist/assets") {
                let path = entry.expect("read web/dist/assets entry").path();
                let file_name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default();
                if file_name.ends_with(".zst") && file_name.contains(".wasm") {
                    dist_wasm_zst_paths.push(path);
                } else if path.extension().and_then(|e| e.to_str()) == Some("wasm") {
                    dist_wasm_paths.push(path);
                }
            }
            dist_wasm_paths.sort();
            dist_wasm_zst_paths.sort();
            if dist_bin_path.exists() {
                assert!(
                    !dist_wasm_paths.is_empty() || !dist_wasm_zst_paths.is_empty(),
                    "web/dist/data/cards-index.bin exists but web/dist/assets contains no WASM binary or `.wasm*.zst` sidecar — run `cd web && bun run build`"
                );
            }
            for dist_wasm_path in dist_wasm_paths {
                let dist_wasm_bytes = std::fs::read(&dist_wasm_path)
                    .unwrap_or_else(|e| panic!("read {}: {e}", dist_wasm_path.display()));
                let dist_wasm_version =
                    decode_wasm_exported_const_u32(&dist_wasm_bytes, "card_index_snapshot_version")
                        .unwrap_or_else(|err| {
                            panic!(
                                "Failed to verify compiled `card_index_snapshot_version` in {}: {err} — run `cd web && bun run build`",
                                dist_wasm_path.display()
                            )
                        });
                assert_eq!(
                    dist_wasm_version, CARD_INDEX_SNAPSHOT_VERSION,
                    "Stale {} returns card_index_snapshot_version() = v{dist_wasm_version} != CARD_INDEX_SNAPSHOT_VERSION v{CARD_INDEX_SNAPSHOT_VERSION} — run `cd web && bun run build`",
                    dist_wasm_path.display()
                );
                if let Some(ref pkg_bytes) = pkg_wasm_bytes {
                    assert!(
                        dist_wasm_bytes == *pkg_bytes,
                        "Stale {} ({} bytes) differs from web/src/pkg/ygo_psct_wasm_bg.wasm ({} bytes) — run `cd web && bun run build`",
                        dist_wasm_path.display(),
                        dist_wasm_bytes.len(),
                        pkg_bytes.len(),
                    );
                }
            }
            if !dist_wasm_zst_paths.is_empty() {
                let pkg_wasm_zst_path = root.join("web/src/pkg/ygo_psct_wasm_bg.wasm.zst");
                let pkg_wasm_zst = std::fs::read(&pkg_wasm_zst_path).unwrap_or_else(|e| {
                    panic!(
                        "web/dist/assets contains zstd WASM sidecars but failed to read {}: {e} — run `cd web && bun run build:wasm`",
                        pkg_wasm_zst_path.display()
                    )
                });
                assert!(
                    pkg_wasm_zst.starts_with(&ZSTD_MAGIC),
                    "web/src/pkg/ygo_psct_wasm_bg.wasm.zst must start with the Zstandard magic bytes — run `cd web && bun run build:wasm`"
                );
                let pkg_wasm_zst_raw = decompress_zstd_wasm_sidecar(
                    &pkg_wasm_zst_path,
                    &pkg_wasm_zst,
                    "run `cd web && bun run build:wasm`",
                );
                let pkg_zst_version = decode_wasm_exported_const_u32(
                    &pkg_wasm_zst_raw,
                    "card_index_snapshot_version",
                )
                .unwrap_or_else(|err| {
                    panic!(
                        "Failed to verify compiled `card_index_snapshot_version` in decompressed {}: {err} — run `cd web && bun run build:wasm`",
                        pkg_wasm_zst_path.display()
                    )
                });
                assert_eq!(
                    pkg_zst_version, CARD_INDEX_SNAPSHOT_VERSION,
                    "Stale decompressed {} returns card_index_snapshot_version() = v{pkg_zst_version} != CARD_INDEX_SNAPSHOT_VERSION v{CARD_INDEX_SNAPSHOT_VERSION} — run `cd web && bun run build:wasm`",
                    pkg_wasm_zst_path.display()
                );
                if let Some(ref pkg_bytes) = pkg_wasm_bytes {
                    assert!(
                        pkg_wasm_zst_raw == *pkg_bytes,
                        "Decompressed {} ({} bytes) differs from web/src/pkg/ygo_psct_wasm_bg.wasm ({} bytes) — run `cd web && bun run build:wasm`",
                        pkg_wasm_zst_path.display(),
                        pkg_wasm_zst_raw.len(),
                        pkg_bytes.len(),
                    );
                }
                for dist_wasm_zst_path in dist_wasm_zst_paths {
                    let dist_wasm_zst_bytes = std::fs::read(&dist_wasm_zst_path)
                        .unwrap_or_else(|e| panic!("read {}: {e}", dist_wasm_zst_path.display()));
                    assert!(
                        dist_wasm_zst_bytes.starts_with(&ZSTD_MAGIC),
                        "{} must start with the Zstandard magic bytes — run `cd web && bun run build`",
                        dist_wasm_zst_path.display()
                    );
                    let dist_wasm_raw = decompress_zstd_wasm_sidecar(
                        &dist_wasm_zst_path,
                        &dist_wasm_zst_bytes,
                        "run `cd web && bun run build`",
                    );
                    let dist_zst_version = decode_wasm_exported_const_u32(
                        &dist_wasm_raw,
                        "card_index_snapshot_version",
                    )
                    .unwrap_or_else(|err| {
                        panic!(
                            "Failed to verify compiled `card_index_snapshot_version` in decompressed {}: {err} — run `cd web && bun run build`",
                            dist_wasm_zst_path.display()
                        )
                    });
                    assert_eq!(
                        dist_zst_version, CARD_INDEX_SNAPSHOT_VERSION,
                        "Stale decompressed {} returns card_index_snapshot_version() = v{dist_zst_version} != CARD_INDEX_SNAPSHOT_VERSION v{CARD_INDEX_SNAPSHOT_VERSION} — run `cd web && bun run build`",
                        dist_wasm_zst_path.display()
                    );
                    assert!(
                        dist_wasm_raw == pkg_wasm_zst_raw,
                        "Stale decompressed {} ({} bytes) differs from decompressed web/src/pkg/ygo_psct_wasm_bg.wasm.zst ({} bytes) — run `cd web && bun run build`",
                        dist_wasm_zst_path.display(),
                        dist_wasm_raw.len(),
                        pkg_wasm_zst_raw.len(),
                    );
                    if let Some(ref pkg_bytes) = pkg_wasm_bytes {
                        assert!(
                            dist_wasm_raw == *pkg_bytes,
                            "Stale decompressed {} ({} bytes) differs from web/src/pkg/ygo_psct_wasm_bg.wasm ({} bytes) — run `cd web && bun run build`",
                            dist_wasm_zst_path.display(),
                            dist_wasm_raw.len(),
                            pkg_bytes.len(),
                        );
                    }
                }
            }
        }
    }

    /// Decompresses a Zstandard-encoded WASM sidecar and fails loudly with the rebuild hint on
    /// malformed streams so a corrupt/stale sidecar can never pass on magic bytes alone.
    fn decompress_zstd_wasm_sidecar(
        path: &std::path::Path,
        compressed: &[u8],
        rebuild_hint: &str,
    ) -> Vec<u8> {
        let mut decoder = ruzstd::decoding::StreamingDecoder::new(compressed).unwrap_or_else(|e| {
            panic!(
                "{} is not a valid Zstandard stream: {e:?} — {rebuild_hint}",
                path.display()
            )
        });
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut decoder, &mut out).unwrap_or_else(|e| {
            panic!(
                "failed to decompress {}: {e:?} — {rebuild_hint}",
                path.display()
            )
        });
        out
    }

    /// Decodes a WebAssembly 1.0/2.0 binary's Import, Export, and Code sections to read the
    /// constant `i32.const` return value of a zero-argument exported function.
    fn decode_wasm_exported_const_u32(bytes: &[u8], export_name: &str) -> Result<u32, String> {
        fn read_u8(bytes: &[u8], pos: &mut usize) -> Result<u8, String> {
            let b = *bytes
                .get(*pos)
                .ok_or_else(|| format!("unexpected EOF at byte {}", *pos))?;
            *pos += 1;
            Ok(b)
        }

        fn read_uleb128(bytes: &[u8], pos: &mut usize) -> Result<u64, String> {
            let mut result = 0u64;
            let mut shift = 0u32;
            loop {
                let byte = read_u8(bytes, pos)?;
                result |= u64::from(byte & 0x7f)
                    .checked_shl(shift)
                    .ok_or_else(|| "uleb128 overflow".to_string())?;
                if (byte & 0x80) == 0 {
                    return Ok(result);
                }
                shift += 7;
                if shift >= 64 {
                    return Err("uleb128 exceeds 64 bits".to_string());
                }
            }
        }

        fn read_sleb128_i32(bytes: &[u8], pos: &mut usize) -> Result<i32, String> {
            let mut result = 0i64;
            let mut shift = 0u32;
            loop {
                let byte = read_u8(bytes, pos)?;
                result |= i64::from(byte & 0x7f) << shift;
                shift += 7;
                if (byte & 0x80) == 0 {
                    if shift < 64 && (byte & 0x40) != 0 {
                        result |= !0i64 << shift;
                    }
                    return i32::try_from(result)
                        .map_err(|_| format!("sleb128 value {result} overflows i32"));
                }
                if shift >= 35 {
                    return Err("sleb128 exceeds 32-bit encoding".to_string());
                }
            }
        }

        fn skip_limits(bytes: &[u8], pos: &mut usize) -> Result<(), String> {
            let flags = read_u8(bytes, pos)?;
            let _min = read_uleb128(bytes, pos)?;
            if (flags & 0x01) != 0 {
                let _max = read_uleb128(bytes, pos)?;
            }
            Ok(())
        }

        if bytes.len() < 8 || &bytes[0..4] != b"\0asm" || bytes[4..8] != [1, 0, 0, 0] {
            return Err("invalid WebAssembly binary header".to_string());
        }

        let mut pos = 8usize;
        let mut num_imported_funcs = 0usize;
        let mut exported_func_idx: Option<usize> = None;

        while pos < bytes.len() {
            let section_id = read_u8(bytes, &mut pos)?;
            let section_len = usize::try_from(read_uleb128(bytes, &mut pos)?)
                .map_err(|_| "section length overflow".to_string())?;
            let section_end = pos
                .checked_add(section_len)
                .filter(|&end| end <= bytes.len())
                .ok_or_else(|| format!("section {section_id} extends past EOF"))?;
            let payload = &bytes[pos..section_end];
            pos = section_end;

            match section_id {
                // Import section: count imported functions so export func indices map to Code entries.
                2 => {
                    let mut p = 0usize;
                    let count = read_uleb128(payload, &mut p)?;
                    for _ in 0..count {
                        let mod_len = read_uleb128(payload, &mut p)? as usize;
                        p = p
                            .checked_add(mod_len)
                            .filter(|&e| e <= payload.len())
                            .ok_or_else(|| "import module name out of bounds".to_string())?;
                        let name_len = read_uleb128(payload, &mut p)? as usize;
                        p = p
                            .checked_add(name_len)
                            .filter(|&e| e <= payload.len())
                            .ok_or_else(|| "import field name out of bounds".to_string())?;
                        let kind = read_u8(payload, &mut p)?;
                        match kind {
                            0x00 => {
                                let _type_idx = read_uleb128(payload, &mut p)?;
                                num_imported_funcs += 1;
                            }
                            0x01 => {
                                let _reftype = read_u8(payload, &mut p)?;
                                skip_limits(payload, &mut p)?;
                            }
                            0x02 => skip_limits(payload, &mut p)?,
                            0x03 => {
                                let _valtype = read_u8(payload, &mut p)?;
                                let _mutability = read_u8(payload, &mut p)?;
                            }
                            0x04 => {
                                let _attr = read_u8(payload, &mut p)?;
                                let _type_idx = read_uleb128(payload, &mut p)?;
                            }
                            other => {
                                return Err(format!("unsupported WASM import kind 0x{other:02x}"));
                            }
                        }
                    }
                }
                // Export section: locate the exported function index by name.
                7 => {
                    let mut p = 0usize;
                    let count = read_uleb128(payload, &mut p)?;
                    for _ in 0..count {
                        let name_len = read_uleb128(payload, &mut p)? as usize;
                        let name_end = p
                            .checked_add(name_len)
                            .filter(|&e| e <= payload.len())
                            .ok_or_else(|| "export name out of bounds".to_string())?;
                        let name = &payload[p..name_end];
                        p = name_end;
                        let kind = read_u8(payload, &mut p)?;
                        let index = read_uleb128(payload, &mut p)? as usize;
                        if kind == 0x00 && name == export_name.as_bytes() {
                            exported_func_idx = Some(index);
                        }
                    }
                }
                // Code section: inspect the body of the exported defined function.
                10 => {
                    let func_idx = exported_func_idx.ok_or_else(|| {
                        format!("WASM binary does not export function `{export_name}`")
                    })?;
                    let defined_idx = func_idx.checked_sub(num_imported_funcs).ok_or_else(|| {
                        format!(
                            "exported function `{export_name}` (idx {func_idx}) is an import, not a defined function"
                        )
                    })?;
                    let mut p = 0usize;
                    let code_count = read_uleb128(payload, &mut p)? as usize;
                    if defined_idx >= code_count {
                        return Err(format!(
                            "defined function index {defined_idx} out of range (code_count={code_count})"
                        ));
                    }
                    for i in 0..code_count {
                        let body_len = read_uleb128(payload, &mut p)? as usize;
                        let body_end = p
                            .checked_add(body_len)
                            .filter(|&e| e <= payload.len())
                            .ok_or_else(|| "function body out of bounds".to_string())?;
                        let body = &payload[p..body_end];
                        p = body_end;
                        if i == defined_idx {
                            let mut bp = 0usize;
                            let local_decl_count = read_uleb128(body, &mut bp)?;
                            for _ in 0..local_decl_count {
                                let _n = read_uleb128(body, &mut bp)?;
                                let _valtype = read_u8(body, &mut bp)?;
                            }
                            let opcode = read_u8(body, &mut bp)?;
                            if opcode != 0x41 {
                                return Err(format!(
                                    "expected `i32.const` (0x41) in `{export_name}`, found opcode 0x{opcode:02x}"
                                ));
                            }
                            let value = read_sleb128_i32(body, &mut bp)?;
                            let tail = &body[bp..];
                            if tail != [0x0b] && tail != [0x0f, 0x0b] {
                                return Err(format!(
                                    "unexpected trailing instructions in `{export_name}`: {tail:02x?}"
                                ));
                            }
                            return Ok(value as u32);
                        }
                    }
                }
                _ => {}
            }
        }

        Err(format!(
            "WASM binary missing Code section or exported function `{export_name}`"
        ))
    }

    #[test]
    fn wasm_const_u32_decoder_extracts_constant_and_fails_loudly_on_missing_export() {
        // Minimal valid WASM module: 1 imported func (idx 0), 1 defined func (idx 1)
        // exported as "card_index_snapshot_version" returning `i32.const 42; end`.
        let mut wasm = Vec::new();
        wasm.extend_from_slice(b"\0asm");
        wasm.extend_from_slice(&[1, 0, 0, 0]);
        // Import section (id=2): 1 imported func ("env"."f", kind=0, type=0)
        wasm.extend_from_slice(&[2, 9, 1, 3, b'e', b'n', b'v', 1, b'f', 0x00, 0x00]);
        // Export section (id=7): 1 export ("card_index_snapshot_version", kind=0, func_idx=1)
        let export_name = b"card_index_snapshot_version";
        let mut export_sec = Vec::new();
        export_sec.push(1);
        export_sec.push(export_name.len() as u8);
        export_sec.extend_from_slice(export_name);
        export_sec.push(0x00);
        export_sec.push(1);
        wasm.push(7);
        wasm.push(export_sec.len() as u8);
        wasm.extend_from_slice(&export_sec);
        // Code section (id=10): 1 body: 0 locals, i32.const 42 (0x41 0x2a), end (0x0b)
        wasm.extend_from_slice(&[10, 6, 1, 4, 0x00, 0x41, 42, 0x0b]);

        assert_eq!(
            decode_wasm_exported_const_u32(&wasm, "card_index_snapshot_version"),
            Ok(42)
        );
        assert!(
            decode_wasm_exported_const_u32(&wasm, "nonexistent_export").is_err(),
            "missing export must return Err rather than silently passing"
        );
    }

    #[test]
    fn from_snapshot_handles_mismatched_column_lengths_and_invalid_utf8_boundaries_without_panicking(
    ) {
        let index = sample_small_corpus_index();
        let mut snap = index.to_snapshot();
        // Truncate one column and corrupt UTF-8 slice boundaries with a multi-byte character
        snap.atks.truncate(2);
        snap.names_utf8 = "①②③".to_string(); // 3-byte UTF-8 chars
        snap.name_lengths = vec![1, 2]; // mid-codepoint byte offsets
        snap.descs_utf8 = "★".to_string();
        snap.desc_lengths = vec![200, 500]; // out-of-bounds byte offsets

        let recovered = CardIndex::from_snapshot(snap);
        assert_eq!(recovered.cards().len(), 2);
        assert_eq!(recovered.cards()[0].name, "");
        assert_eq!(recovered.cards()[0].desc, "");
    }

    #[test]
    fn card_sort_metrics_and_score_card_fuzzy_use_precomputed_index_tables() {
        let mut index = sample_small_corpus_index();
        index.set_popularity_ranks(&[(46986414, 5), (89631139, 12)]);

        let (dm_pop, dm_cent, dm_rel) = index.card_sort_metrics(46986414);
        assert_eq!(dm_pop, index.card_popularity_score(46986414));
        assert_eq!(dm_cent, index.card_centrality_score(46986414));
        assert_eq!(dm_rel, index.get_card(46986414).unwrap().release_date);
        assert!(dm_rel > 0);

        let q = PreparedQuery::new("dark magician");
        let dm_score = index
            .score_card_fuzzy(46986414, "Dark Magician", &q)
            .expect("Dark Magician matches fuzzy query");
        let dmg_score = index
            .score_card_fuzzy(38033121, "Dark Magician Girl", &q)
            .expect("Dark Magician Girl matches fuzzy query");
        assert!(dm_score > dmg_score);
    }

    #[test]
    fn popularity_score_uses_pure_pop_ranks_without_centrality_mixing_and_falls_back_when_unranked()
    {
        let mut index = sample_small_corpus_index();
        // Before loading popularity ranks, unranked cards fall back to PSCT centrality
        let dm_cent = index.card_centrality_score(46986414) as u64;
        assert!(dm_cent > 0);
        assert_eq!(index.card_popularity_score(46986414), dm_cent);

        // Once pop_ranks are set, ranked cards use pure `(100_000 - rank) * 100_000_000` with zero centrality mixed in
        index.set_popularity_ranks(&[(86066372, 1), (46986414, 2), (89631139, 5)]);
        assert_eq!(
            index.card_popularity_score(86066372),
            (100_000 - 1) * 100_000_000
        );
        assert_eq!(
            index.card_popularity_score(46986414),
            (100_000 - 2) * 100_000_000
        );
        assert_eq!(
            index.card_popularity_score(89631139),
            (100_000 - 5) * 100_000_000
        );
        // Unranked cards still fall back to centrality_scores
        assert_eq!(index.card_pop_rank(38033121), None);
        assert_eq!(
            index.card_popularity_score(38033121),
            index.card_centrality_score(38033121) as u64
        );
    }

    #[test]
    fn rc_make_mut_popularity_sidecar_mutates_in_place_without_deep_cloning() {
        use std::rc::Rc;

        let mut idx_rc = Rc::new(sample_small_corpus_index());
        assert_eq!(Rc::strong_count(&idx_rc), 1);
        let rc_ptr_before = Rc::as_ptr(&idx_rc);
        let cards_ptr_before = idx_rc.cards().as_ptr();

        let sidecar = encode_popularity_sidecar(&[(46986414, 1), (89631139, 2)]);
        let updated_sidecar = Rc::make_mut(&mut idx_rc)
            .apply_popularity_sidecar_bytes(&sidecar)
            .expect("apply sidecar in place");
        assert_eq!(updated_sidecar, 2);

        assert_eq!(
            Rc::as_ptr(&idx_rc),
            rc_ptr_before,
            "Rc::make_mut with strong_count == 1 must mutate CardIndex in place without reallocating Rc"
        );
        assert_eq!(
            idx_rc.cards().as_ptr(),
            cards_ptr_before,
            "Rc::make_mut with strong_count == 1 must not deep-clone cards vector"
        );
    }

    #[test]
    fn fuzzy_entries_are_lazily_initialized_only_on_non_empty_fuzzy_queries() {
        let index = sample_small_corpus_index();
        assert!(
            !index.is_fuzzy_entries_initialized(),
            "CardIndex construction must not eagerly build fuzzy_entries during mount"
        );

        let snap_bytes = index.to_bincode_bytes().expect("serialize snapshot");
        let from_snap = CardIndex::from_bincode_bytes(&snap_bytes).expect("deserialize snapshot");
        assert!(
            !from_snap.is_fuzzy_entries_initialized(),
            "from_snapshot must not eagerly build fuzzy_entries during cold load"
        );

        // Empty-query filtering and sorting must NOT initialize fuzzy_entries
        let (total_all, top_all) = from_snap.filter_cards("", &CardSearchFilter::default(), 10);
        assert!(total_all >= 18);
        assert_eq!(top_all.len(), 10);
        assert!(
            !from_snap.is_fuzzy_entries_initialized(),
            "Empty search queries must not initialize fuzzy_entries"
        );

        // Non-empty fuzzy query initializes fuzzy_entries on demand and returns ranked results
        let (total_dm, top_dm) =
            from_snap.filter_cards("dark magician", &CardSearchFilter::default(), 5);
        assert!(from_snap.is_fuzzy_entries_initialized());
        assert!(total_dm >= 2);
        assert_eq!(top_dm[0].id, 46986414);

        // Background pre-warming explicitly initializes fuzzy_entries ahead of the first keystroke
        let warm_snap = CardIndex::from_bincode_bytes(&snap_bytes).expect("deserialize snapshot");
        assert!(!warm_snap.is_fuzzy_entries_initialized());
        warm_snap.warm_fuzzy_entries();
        assert!(warm_snap.is_fuzzy_entries_initialized());
    }

    #[test]
    fn shared_lookup_table_and_ner_pipeline_preserves_deduplication_and_setcodes() {
        let cards = vec![
            CardData {
                id: 46986414,
                alias: 0,
                conditional_alias: None,
                name: "Dark Magician".to_string(),
                card_type: CardType::MONSTER,
                atk: 2500,
                def: 2100,
                level: 7,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0x10a2,
                desc: "The ultimate wizard.".to_string(),
                art: None,
                release_date: 1,
            },
            // Duplicate card name (e.g. alternate artwork / duplicate entry) must preserve first card_id
            CardData {
                id: 46986415,
                alias: 46986414,
                conditional_alias: None,
                name: "Dark Magician".to_string(),
                card_type: CardType::MONSTER,
                atk: 2500,
                def: 2100,
                level: 7,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0x10a2,
                desc: "The ultimate wizard.".to_string(),
                art: None,
                release_date: 2,
            },
        ];
        let archetypes = vec![
            ArchetypeEntry {
                setcode: 0x10a2,
                name: "Dark Magician".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x05a2,
                name: "Dark Magician".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x017e,
                name: "Labrynth".to_string(),
            },
        ];

        let (by_id, name_to_id, archetype_by_name, _, ner) =
            build_lookup_tables(&cards, &archetypes);
        assert_eq!(by_id.get(&46986414), Some(&0));
        assert_eq!(by_id.get(&46986415), Some(&1));
        assert_eq!(name_to_id.get("dark magician"), Some(&46986414));
        assert_eq!(archetype_by_name.get("dark magician"), Some(&0x10a2));

        let dm_entry = ner
            .lookup_exact("DARK MAGICIAN")
            .expect("Dark Magician in NER gazetteer");
        assert_eq!(dm_entry.card_id, Some(46986414));
        assert_eq!(dm_entry.setcode, Some(0x10a2));

        let lab_entry = ner
            .lookup_exact("labrynth")
            .expect("Labrynth in NER gazetteer");
        assert_eq!(lab_entry.card_id, None);
        assert_eq!(lab_entry.setcode, Some(0x017e));
    }

    #[test]
    fn corpus_capabilities_cache_is_scoped_per_card_index_instance() {
        use ygo_psct_core::pool_filter::PoolCapabilities;
        use ygo_psct_core::query::CorpusCategoryFilter;

        fn make_card(
            id: u32,
            name: &str,
            card_type: CardType,
            attribute: Attribute,
            race: Race,
            level: u32,
        ) -> CardData {
            CardData {
                id,
                alias: 0,
                conditional_alias: None,
                name: name.to_string(),
                card_type,
                atk: if card_type.contains(CardType::MONSTER) {
                    2000
                } else {
                    0
                },
                def: if card_type.contains(CardType::MONSTER) && !card_type.contains(CardType::LINK)
                {
                    1500
                } else {
                    0
                },
                level,
                race,
                attribute,
                setcode: 0,
                desc: String::new(),
                art: None,
                release_date: 1,
            }
        }

        const ALL_CATS: [CorpusCategoryFilter; 7] = [
            CorpusCategoryFilter::All,
            CorpusCategoryFilter::Monster,
            CorpusCategoryFilter::MainDeckMonster,
            CorpusCategoryFilter::ExtraDeck,
            CorpusCategoryFilter::Pendulum,
            CorpusCategoryFilter::Spell,
            CorpusCategoryFilter::Trap,
        ];

        // Repeatedly construct and drop distinct CardIndex instances that share identical
        // `(len, first_id, last_id)` to exercise allocator heap-address reuse (ABA).
        for round in 0..32u32 {
            // Variant A: Identical boundary IDs (1001, 1003) and length (3), all DARK/LIGHT
            // Main Deck Effect Spellcasters/Dragons + a Normal Spell in the middle.
            {
                let idx_a = CardIndex::from_cards_and_archetypes(
                    vec![
                        make_card(
                            1001,
                            "Boundary Alpha",
                            CardType::MONSTER | CardType::EFFECT,
                            Attribute::DARK,
                            Race::SPELLCASTER,
                            4,
                        ),
                        make_card(
                            1002,
                            "Middle Spell",
                            CardType::SPELL,
                            Attribute::empty(),
                            Race::empty(),
                            0,
                        ),
                        make_card(
                            1003,
                            "Boundary Omega",
                            CardType::MONSTER | CardType::EFFECT,
                            Attribute::LIGHT,
                            Race::DRAGON,
                            8,
                        ),
                    ],
                    Vec::new(),
                );
                let caps_all = PoolCapabilities::corpus_capabilities_for_category(
                    &idx_a,
                    CorpusCategoryFilter::All,
                );
                assert!(
                    caps_all.has_monsters,
                    "round {round} variant A has_monsters"
                );
                assert!(caps_all.has_spells, "round {round} variant A has_spells");
                assert!(!caps_all.has_traps, "round {round} variant A !has_traps");
                assert!(
                    !caps_all.has_extra_deck,
                    "round {round} variant A !has_extra_deck"
                );
                assert_eq!(caps_all.attribute_mask, Attribute::DARK | Attribute::LIGHT);
                assert_eq!(caps_all.race_mask, Race::SPELLCASTER | Race::DRAGON);

                let caps_ed = PoolCapabilities::corpus_capabilities_for_category(
                    &idx_a,
                    CorpusCategoryFilter::ExtraDeck,
                );
                assert!(!caps_ed.has_extra_deck);
                assert!(caps_ed.attribute_mask.is_empty());
                assert!(caps_ed.race_mask.is_empty());

                let caps_trap = PoolCapabilities::corpus_capabilities_for_category(
                    &idx_a,
                    CorpusCategoryFilter::Trap,
                );
                assert!(!caps_trap.has_traps);
                assert_eq!(caps_trap.trap_sub_mask, 0);
            }

            // Variant B: Same `(len = 3, first_id = 1001, last_id = 1003)`, completely different
            // card types, attributes, and races (FIRE Pyro Fusion, WATER Aqua Xyz, Counter Trap).
            {
                let idx_b = CardIndex::from_cards_and_archetypes(
                    vec![
                        make_card(
                            1001,
                            "Boundary Alpha",
                            CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                            Attribute::FIRE,
                            Race::PYRO,
                            6,
                        ),
                        make_card(
                            1002,
                            "Middle Xyz",
                            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
                            Attribute::WATER,
                            Race::AQUA,
                            4,
                        ),
                        make_card(
                            1003,
                            "Boundary Omega",
                            CardType::TRAP | CardType::COUNTER,
                            Attribute::empty(),
                            Race::empty(),
                            0,
                        ),
                    ],
                    Vec::new(),
                );
                let caps_all = PoolCapabilities::corpus_capabilities_for_category(
                    &idx_b,
                    CorpusCategoryFilter::All,
                );
                assert!(
                    caps_all.has_monsters,
                    "round {round} variant B has_monsters"
                );
                assert!(
                    caps_all.has_extra_deck,
                    "round {round} variant B has_extra_deck"
                );
                assert!(
                    !caps_all.has_main_deck_monsters,
                    "round {round} variant B !has_main_deck_monsters"
                );
                assert!(!caps_all.has_spells, "round {round} variant B !has_spells");
                assert!(caps_all.has_traps, "round {round} variant B has_traps");
                assert!(
                    caps_all.has_xyz_monster,
                    "round {round} variant B has_xyz_monster"
                );
                assert_eq!(caps_all.attribute_mask, Attribute::FIRE | Attribute::WATER);
                assert_eq!(caps_all.race_mask, Race::PYRO | Race::AQUA);

                // Calling every category slot remains consistent across repeated queries on idx_b.
                for cat in ALL_CATS {
                    let first = PoolCapabilities::corpus_capabilities_for_category(&idx_b, cat);
                    let second = PoolCapabilities::corpus_capabilities_for_category(&idx_b, cat);
                    assert_eq!(
                        first, second,
                        "round {round} variant B slot {cat:?} must be stable"
                    );
                }
            }

            // Variant C: Identical boundary cards (1001 and 1003 byte-for-byte identical to Variant A),
            // differing ONLY in the middle card (EARTH Machine Pendulum Monster instead of Spell).
            {
                let idx_c = CardIndex::from_cards_and_archetypes(
                    vec![
                        make_card(
                            1001,
                            "Boundary Alpha",
                            CardType::MONSTER | CardType::EFFECT,
                            Attribute::DARK,
                            Race::SPELLCASTER,
                            4,
                        ),
                        make_card(
                            1002,
                            "Middle Pendulum",
                            CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
                            Attribute::EARTH,
                            Race::MACHINE,
                            5,
                        ),
                        make_card(
                            1003,
                            "Boundary Omega",
                            CardType::MONSTER | CardType::EFFECT,
                            Attribute::LIGHT,
                            Race::DRAGON,
                            8,
                        ),
                    ],
                    Vec::new(),
                );
                let caps_all = PoolCapabilities::corpus_capabilities_for_category(
                    &idx_c,
                    CorpusCategoryFilter::All,
                );
                assert!(
                    !caps_all.has_spells,
                    "round {round} variant C must not see Variant A's Spell"
                );
                assert!(
                    caps_all.has_pendulum,
                    "round {round} variant C must reflect middle Pendulum"
                );
                assert_eq!(
                    caps_all.attribute_mask,
                    Attribute::DARK | Attribute::EARTH | Attribute::LIGHT
                );
                assert_eq!(
                    caps_all.race_mask,
                    Race::SPELLCASTER | Race::MACHINE | Race::DRAGON
                );

                let caps_pend = PoolCapabilities::corpus_capabilities_for_category(
                    &idx_c,
                    CorpusCategoryFilter::Pendulum,
                );
                assert!(caps_pend.has_pendulum);
                assert_eq!(caps_pend.attribute_mask, Attribute::EARTH);
                assert_eq!(caps_pend.race_mask, Race::MACHINE);
            }
        }
    }
}

pub mod rate_limiter_tests {
    use ygo_psct_core::rate_limiter::*;

    #[test]
    fn rate_limiter_throttles_bursts_to_at_most_15_cards_per_second() {
        let mut limiter = ArtworkRateLimiter::default();
        let card_ids: Vec<u32> = (1..=45).map(|i| 10000000 + i).collect();
        let schedule = limiter.schedule_burst(&card_ids, 0);

        assert_eq!(schedule.len(), 45);
        assert!(limiter.max_observed_in_window() <= 15);

        // Verify that in EVERY 1000ms sliding window `[t_start, t_start + 1000)`, at most 15 requests occur
        for &(_, t_start) in &schedule {
            let count_in_1s_window = schedule
                .iter()
                .filter(|&&(_, t)| t >= t_start && t < t_start + 1000)
                .count();
            assert!(
                count_in_1s_window <= 15,
                "Rate limit violated: {count_in_1s_window} requests in 1s window starting at {t_start}ms"
            );
        }

        // Verify minimum spacing >= 67ms between consecutive requests
        for pair in schedule.windows(2) {
            let delta = pair[1].1 - pair[0].1;
            assert!(
                delta >= MIN_REQUEST_SPACING_MS,
                "Expected >= {}ms between requests, got {}ms",
                MIN_REQUEST_SPACING_MS,
                delta
            );
        }
    }

    #[test]
    fn rate_limiter_cancels_queued_requests_on_navigation_or_page_change() {
        let mut limiter = ArtworkRateLimiter::default();
        for cid in 1..=10 {
            assert!(limiter.enqueue(cid, "similar-page-1", 100));
        }
        assert_eq!(limiter.pending_count(), 10);

        // First request at t=100ms is dispatched immediately
        let first_batch = limiter.drain_ready(100);
        assert_eq!(first_batch.len(), 1);
        assert_eq!(first_batch[0].card_id, 1);
        assert_eq!(limiter.pending_count(), 9);

        // User navigates to page 2 at t=110ms -> cancel all remaining "similar-page-1" requests
        let cancelled = limiter.cancel_context("similar-page-1");
        assert_eq!(cancelled, 9);
        assert_eq!(limiter.pending_count(), 0);
        assert_eq!(limiter.total_cancelled(), 9);
    }

    #[test]
    fn pagination_enforces_hard_20_card_limit_and_section_budgets() {
        let cards: Vec<u32> = (1..=600).collect();

        // Even if caller asks for page_size = 500, paginate_items clamps to MAX_PAGE_DOWNLOAD_CARDS (256)
        let page0 = paginate_items(&cards, 0, 500);
        assert_eq!(page0.page_size, MAX_PAGE_DOWNLOAD_CARDS);
        assert_eq!(page0.items.len(), 256);
        assert_eq!(page0.total_pages, 3);
        assert!(!page0.has_prev);
        assert!(page0.has_next);

        let page2 = paginate_items(&cards, 2, MAX_PAGE_DOWNLOAD_CARDS);
        assert_eq!(page2.items.len(), 88);
        assert_eq!(page2.display_start, 513);
        assert_eq!(page2.display_end, 600);
        assert!(page2.has_prev);
        assert!(!page2.has_next);

        // Explorer modal page size (30) paginates cleanly into 30-card pages
        let explorer_p0 = paginate_items(&cards, 0, EXPLORER_MODAL_PAGE_SIZE);
        assert_eq!(explorer_p0.page_size, 30);
        assert_eq!(explorer_p0.items.len(), 30);
        assert_eq!(explorer_p0.total_pages, 20);

        // Up to 6 active sections in the Related & Similar Cards drawer each receive a full 24 cards/page
        for num_sections in 1..=6 {
            let per_sec = compute_section_page_size(num_sections, MAX_DRAWER_TOTAL_CARDS);
            assert_eq!(per_sec, DEFAULT_SIMILAR_CARDS_PAGE_SIZE);
            assert_eq!(per_sec, 24);
        }

        // Multi-section budget calculation keeps total drawer cards <= 144 (so 1 hero + 144 drawer = 145 <= 256)
        for num_sections in 1..=8 {
            let per_sec = compute_section_page_size(num_sections, MAX_DRAWER_TOTAL_CARDS);
            assert!(per_sec * num_sections <= MAX_DRAWER_TOTAL_CARDS);
            assert!(per_sec * num_sections < MAX_PAGE_DOWNLOAD_CARDS);
        }
    }

    #[test]
    fn cached_cards_bypass_rate_limiter_with_zero_wait_even_when_window_is_saturated() {
        let mut limiter = ArtworkRateLimiter::default();

        // Pre-cache Odd-Eyes Pendulum Dragon (#16178681) and Dark Magician (#46986414)
        limiter.mark_cached(16178681);
        limiter.mark_cached(46986414);
        assert!(limiter.is_cached(16178681));
        assert!(limiter.is_cached(46986414));

        // Saturate the 1-second window with 15 actual network requests (1000..1015)
        let network_ids: Vec<u32> = (1..=15).map(|i| 50000000 + i).collect();
        let net_schedule = limiter.schedule_burst(&network_ids, 0);
        assert_eq!(net_schedule.len(), 15);
        let saturated_time_ms = net_schedule.last().unwrap().1; // 14 * 67 = 938ms
        assert_eq!(limiter.active_in_window(saturated_time_ms), 15);
        assert_eq!(limiter.total_dispatched(), 15);

        // An uncached 16th network card at `saturated_time_ms` MUST wait for the 1000ms window to open
        let uncached_wait_ms = limiter.wait_ms_for_card(89631139, saturated_time_ms);
        assert!(
            uncached_wait_ms > 0,
            "Uncached card must be rate-limited when 15 requests are in the active 1s window"
        );
        assert_eq!(
            limiter.try_acquire_for_card(89631139, saturated_time_ms),
            Err(uncached_wait_ms)
        );

        // Meanwhile, cached cards MUST return wait_ms == 0 and resolve immediately at `saturated_time_ms`
        // without consuming any rate-limiter window slots or advancing total_dispatched!
        assert_eq!(limiter.wait_ms_for_card(16178681, saturated_time_ms), 0);
        assert_eq!(limiter.wait_ms_for_card(46986414, saturated_time_ms), 0);
        assert_eq!(
            limiter.try_acquire_for_card(16178681, saturated_time_ms),
            Ok(true)
        );
        assert_eq!(
            limiter.try_acquire_for_card(46986414, saturated_time_ms),
            Ok(true)
        );
        assert!(!limiter.enqueue(16178681, "hero-stage", saturated_time_ms));
        assert_eq!(limiter.pending_count(), 0);
        assert_eq!(limiter.total_dispatched(), 15);
        assert_eq!(limiter.active_in_window(saturated_time_ms), 15);
        assert_eq!(limiter.total_cache_hits(), 3);

        // Re-requesting all 15 now-cached network cards in a burst at `saturated_time_ms`
        // resolves every single one at `saturated_time_ms` (0ms wait) and consumes 0 network slots!
        let cached_burst = limiter.schedule_burst(&network_ids, saturated_time_ms);
        assert_eq!(cached_burst.len(), 15);
        for &(cid, dispatch_ms) in &cached_burst {
            assert_eq!(
                dispatch_ms, saturated_time_ms,
                "Cached card {cid} should resolve immediately with 0ms wait"
            );
        }
        assert_eq!(limiter.total_dispatched(), 15);
        assert_eq!(limiter.total_cache_hits(), 3 + 15);
    }

    #[test]
    fn grid_tiling_invariants_hold_across_all_viewport_and_container_dimensions() {
        // 1. Verify exact CSS Grid column math (`repeat(auto-fill, minmax(156px, 1fr))` with `gap: 14.4px`)
        let min_w = CARD_GRID_MIN_TILE_WIDTH_PX;
        let gap = CARD_GRID_GAP_PX;
        for expected_cols in 1..=12usize {
            let exact_min_width =
                (expected_cols as f64) * min_w + ((expected_cols - 1) as f64) * gap;
            assert_eq!(
                compute_grid_columns(exact_min_width, min_w, gap),
                expected_cols,
                "Exact boundary width {exact_min_width}px must fit {expected_cols} columns"
            );
            if expected_cols > 1 {
                assert_eq!(
                    compute_grid_columns(exact_min_width - 0.5, min_w, gap),
                    expected_cols - 1,
                    "Just below boundary width ({:.1}px) must fit {} columns",
                    exact_min_width - 0.5,
                    expected_cols - 1
                );
            }
        }

        // 2. Degenerate / non-positive / non-finite dimensions safely clamp to >= 1
        for bad_dim in [-500.0, 0.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let cols = compute_grid_columns(bad_dim, min_w, gap);
            let rows = compute_grid_rows(bad_dim, CARD_GRID_ROW_HEIGHT_PX, gap);
            assert!((1..=MAX_PAGE_DOWNLOAD_CARDS).contains(&cols));
            assert!((1..=MAX_PAGE_DOWNLOAD_CARDS).contains(&rows));
            let tiling = compute_explorer_grid_tiling(bad_dim, bad_dim);
            assert!(tiling.cols >= 1);
            assert!(tiling.rows >= 1);
            assert_eq!(tiling.per_page, tiling.cols * tiling.rows);
            assert_eq!(tiling.per_page % tiling.cols, 0);
        }

        // 3. Sweep across mobile, tablet, laptop, desktop, and ultrawide container dimensions
        let widths = [
            120.0, 280.0, 326.4, 375.0, 480.0, 496.8, 667.2, 768.0, 837.6, 874.0, 1008.0, 1178.4,
            1225.0, 1440.0, 1920.0, 2560.0, 3840.0,
        ];
        let heights = [
            180.0, 360.0, 520.0, 667.0, 768.0, 800.0, 900.0, 1080.0, 1440.0,
        ];
        for &w in &widths {
            for &h in &heights {
                let generic = compute_grid_tiling(
                    w,
                    h,
                    CARD_GRID_MIN_TILE_WIDTH_PX,
                    CARD_GRID_ROW_HEIGHT_PX,
                    CARD_GRID_GAP_PX,
                );
                assert!(generic.cols >= 1);
                assert!(generic.rows >= 1);
                assert_eq!(generic.per_page, generic.cols * generic.rows);
                assert_eq!(generic.per_page % generic.cols, 0);
                assert!(generic.per_page <= MAX_PAGE_DOWNLOAD_CARDS);

                let explorer = compute_explorer_grid_tiling(w, h);
                assert!(explorer.cols >= 1);
                assert!(explorer.rows >= 1);
                assert_eq!(explorer.per_page, explorer.cols * explorer.rows);
                assert_eq!(explorer.per_page % explorer.cols, 0);
                assert!(explorer.per_page <= MAX_PAGE_DOWNLOAD_CARDS);
                if explorer.rows > 1 {
                    let required_h = (explorer.rows as f64) * CARD_GRID_ROW_HEIGHT_PX
                        + ((explorer.rows - 1) as f64) * CARD_GRID_GAP_PX;
                    assert!(
                        required_h <= h + 1e-6,
                        "Explorer grid with {} rows requires {:.1}px but container height is {:.1}px",
                        explorer.rows,
                        required_h,
                        h
                    );
                }
            }

            // Drawer section tiling across 1..=20 sections must always be an exact multiple of `cols`
            for sections in 1..=20 {
                let drawer = compute_drawer_section_tiling(w, sections, MAX_DRAWER_TOTAL_CARDS);
                assert!(drawer.cols >= 1);
                assert!(drawer.rows >= 1);
                assert_eq!(drawer.per_page, drawer.cols * drawer.rows);
                assert_eq!(drawer.per_page % drawer.cols, 0);
                assert!(drawer.per_page <= MAX_PAGE_DOWNLOAD_CARDS);
            }
        }
    }

    #[test]
    fn retiling_preserves_anchor_place_and_survives_back_and_forth_resizes() {
        let total_items = 500usize;
        let cards: Vec<u32> = (1..=total_items as u32).collect();

        // 1. Invariant: for any anchor_idx and new_per_page, new_page * new_per_page <= anchor_idx < (new_page + 1) * new_per_page
        for anchor_idx in [0usize, 1, 5, 19, 20, 27, 28, 35, 56, 99, 143, 255, 499] {
            for cols in 1..=8usize {
                for rows in 1..=6usize {
                    let new_per_page = cols * rows;
                    let new_page = compute_retiled_page(anchor_idx, new_per_page, total_items);
                    let page_start = new_page * new_per_page;
                    let page_end = (new_page + 1) * new_per_page;
                    assert!(
                        page_start <= anchor_idx && anchor_idx < page_end,
                        "Anchor {anchor_idx} must fall within page {new_page} [{page_start}..{page_end}) for per_page={new_per_page}"
                    );
                    let slice = paginate_items(&cards, new_page, new_per_page);
                    let anchor_card_id = cards[anchor_idx];
                    assert!(
                        slice.items.contains(&anchor_card_id),
                        "Paginated slice on retiled page {new_page} must contain the anchor card #{anchor_card_id}"
                    );
                }
            }
        }

        // 2. Back-and-forth resize sequence (wide -> medium -> narrow -> mobile -> wide)
        // Start on a wide 7x4=28 grid, navigate to page 2 (0-based, anchor_idx = 56, card #57)
        let mut state = TiledPaginationState::new(28);
        assert_eq!(state.navigate_to_page(2, total_items), 2);
        assert_eq!(state.anchor_idx, 56);

        // Resize to 5x4=20 -> lands on page 2 (indices 40..60, containing 56), anchor_idx stays 56
        assert_eq!(state.retile(20, total_items), 2);
        assert_eq!(state.anchor_idx, 56);
        assert!(state.page * state.per_page <= 56 && 56 < (state.page + 1) * state.per_page);

        // Resize to 4x3=12 -> lands on page 4 (indices 48..60, containing 56), anchor_idx stays 56
        assert_eq!(state.retile(12, total_items), 4);
        assert_eq!(state.anchor_idx, 56);
        assert!(state.page * state.per_page <= 56 && 56 < (state.page + 1) * state.per_page);

        // Resize to 2x3=6 (mobile) -> lands on page 9 (indices 54..60, containing 56), anchor_idx stays 56
        assert_eq!(state.retile(6, total_items), 9);
        assert_eq!(state.anchor_idx, 56);
        assert!(state.page * state.per_page <= 56 && 56 < (state.page + 1) * state.per_page);

        // Resize back to wide 7x4=28 -> returns to exact original page 2 (indices 56..84)!
        assert_eq!(state.retile(28, total_items), 2);
        assert_eq!(state.anchor_idx, 56);

        // Explicit navigation on narrow 4x3=12 updates anchor_idx to the new page start
        assert_eq!(state.retile(12, total_items), 4);
        assert_eq!(state.navigate_to_page(5, total_items), 5);
        assert_eq!(state.anchor_idx, 60);
        assert_eq!(state.retile(28, total_items), 2); // 60 / 28 == 2 (indices 56..84)

        // Filter/search reset intentionally resets both page and anchor_idx to 0
        state.reset();
        assert_eq!(state.page, 0);
        assert_eq!(state.anchor_idx, 0);

        // 3. Out-of-bounds and empty result set boundary conditions
        assert_eq!(compute_retiled_page(100, 20, 0), 0);
        assert_eq!(compute_retiled_page(999, 20, 45), 2); // clamped to 44 -> page 2 (40..45)
        let (clamped_page, clamped_anchor) = retile_page_from_current(10, 28, 12, 50);
        assert_eq!(clamped_anchor, 49);
        assert_eq!(clamped_page, 4); // 49 / 12 == 4 (indices 48..50)
    }

    #[test]
    fn dynamic_per_page_pagination_fills_all_non_final_pages_and_bounds_final_page() {
        let cards: Vec<u32> = (1..=95).collect();
        for cols in 1..=7usize {
            for rows in 1..=5usize {
                let tiling = GridTiling::new(cols, rows);
                let per_page = tiling.per_page;
                let total_pages = cards.len().div_ceil(per_page);

                for page in 0..total_pages {
                    let slice = paginate_items(&cards, page, per_page);
                    assert_eq!(slice.page, page);
                    assert_eq!(slice.page_size, per_page);
                    assert_eq!(slice.total_pages, total_pages);
                    assert_eq!(slice.has_prev, page > 0);
                    assert_eq!(slice.has_next, page + 1 < total_pages);

                    if page + 1 < total_pages {
                        // Every non-final page MUST have exactly `per_page` cards (`cols * rows`),
                        // so every row has `cols` cards with zero partially-filled last row!
                        assert_eq!(slice.items.len(), per_page);
                        assert_eq!(slice.items.len() % tiling.cols, 0);
                    } else {
                        // Final page has the remaining 1..=per_page items
                        let expected_rem = cards.len() - page * per_page;
                        assert_eq!(slice.items.len(), expected_rem);
                        assert!(!slice.items.is_empty() && slice.items.len() <= per_page);
                    }
                }
            }
        }
    }

    #[test]
    fn section_tiling_caps_rows_on_narrow_screens_and_prevents_row_explosion() {
        // 1. Verify exact CSS Grid column math across both responsive mobile breakpoints:
        //    - Compact tablet & mobile landscape (`<= 860px` or `max-height: 520px`): `minmax(112px, 1fr)` with `gap: 8.0px`
        //    - Small mobile portrait (`<= 480px`): `minmax(98px, 1fr)` with `gap: 6.4px`
        for &(min_w, gap) in &[
            (
                COMPACT_CARD_GRID_MIN_TILE_WIDTH_PX,
                COMPACT_CARD_GRID_GAP_PX,
            ),
            (
                SMALL_MOBILE_CARD_GRID_MIN_TILE_WIDTH_PX,
                SMALL_MOBILE_CARD_GRID_GAP_PX,
            ),
        ] {
            for expected_cols in 1..=8usize {
                let exact_min_w =
                    (expected_cols as f64) * min_w + ((expected_cols - 1) as f64) * gap;
                assert_eq!(compute_grid_columns(exact_min_w, min_w, gap), expected_cols);
                if expected_cols > 1 {
                    assert_eq!(
                        compute_grid_columns(exact_min_w - 0.5, min_w, gap),
                        expected_cols - 1
                    );
                }
            }
        }

        // Standard 360px..430px portrait phone drawer widths (311.2px..381.2px) must fit 3 card columns per row
        for phone_drawer_w in [311.2, 326.2, 341.2, 365.2, 381.2] {
            let cols = compute_grid_columns(
                phone_drawer_w,
                SMALL_MOBILE_CARD_GRID_MIN_TILE_WIDTH_PX,
                SMALL_MOBILE_CARD_GRID_GAP_PX,
            );
            assert_eq!(
                cols, 3,
                "Portrait phone drawer width {phone_drawer_w}px must fit 3 columns under small-mobile grid rules"
            );
        }

        // Landscape mobile widths (`667px..844px` -> `600px..780px` inner width) must fit 5..6 card columns per row
        for (landscape_w, expected_cols) in [(600.0, 5usize), (625.0, 5), (712.0, 6), (802.0, 6)] {
            let cols = compute_grid_columns(
                landscape_w,
                COMPACT_CARD_GRID_MIN_TILE_WIDTH_PX,
                COMPACT_CARD_GRID_GAP_PX,
            );
            assert_eq!(
                cols, expected_cols,
                "Landscape mobile width {landscape_w}px must fit {expected_cols} columns under compact grid rules"
            );
        }

        // 2. Across 1..=6 columns and 1..=6 active sections, rows per section is capped at 4
        let expected_for_cols = [
            (1usize, 4usize, 4usize),
            (2, 4, 8),
            (3, 4, 12),
            (4, 4, 16),
            (5, 4, 20),
            (6, 4, 24),
        ];
        for &(cols, exp_rows, exp_per_page) in &expected_for_cols {
            for active_sections in 1..=6usize {
                let tiling =
                    compute_tiled_section_page_size(cols, active_sections, MAX_DRAWER_TOTAL_CARDS);
                assert_eq!(tiling.cols, cols);
                assert_eq!(tiling.rows, exp_rows);
                assert_eq!(tiling.per_page, exp_per_page);
                assert!(tiling.rows <= MAX_SECTION_GRID_ROWS);
                assert_eq!(tiling.per_page % tiling.cols, 0);
                assert!(active_sections * tiling.per_page <= MAX_DRAWER_TOTAL_CARDS);
            }
        }

        // 3. Across all column counts (1..=12) and section counts (1..=20), invariants hold
        for cols in 1..=12usize {
            for active_sections in 1..=20usize {
                let tiling =
                    compute_tiled_section_page_size(cols, active_sections, MAX_DRAWER_TOTAL_CARDS);
                assert_eq!(tiling.cols, cols);
                assert!((1..=MAX_SECTION_GRID_ROWS).contains(&tiling.rows));
                assert_eq!(tiling.per_page, tiling.cols * tiling.rows);
                assert_eq!(tiling.per_page % tiling.cols, 0);
                if active_sections * cols <= MAX_DRAWER_TOTAL_CARDS {
                    assert!(
                        active_sections * tiling.per_page <= MAX_DRAWER_TOTAL_CARDS,
                        "cols={cols}, sections={active_sections}: total cards {} exceeded budget {}",
                        active_sections * tiling.per_page,
                        MAX_DRAWER_TOTAL_CARDS
                    );
                }
            }
        }
    }

    #[test]
    fn unmounted_explorer_width_fallback_matches_mounted_dom_column_counts_across_viewports() {
        // Verifies that the pre-mount / hidden `#card-list` fallback formula in `measureGridLayoutMetrics()`
        // resolves to the exact same `cols` and `GridTiling` as the mounted `#card-list` DOM element,
        // and that all `rows` card tiles plus gaps always fit inside the available height without clipping.
        let cases = [
            (1920.0, 1080.0, 7usize, 4usize),
            (1440.0, 900.0, 7, 3),
            (1280.0, 800.0, 7, 2),
            (940.0, 800.0, 5, 2),
            (844.0, 390.0, 6, 3),
            (667.0, 375.0, 5, 3),
            (568.0, 320.0, 4, 2),
            (768.0, 1024.0, 5, 6),
            (768.0, 600.0, 5, 3),
            (600.0, 550.0, 4, 3),
            (390.0, 844.0, 3, 5),
            (375.0, 667.0, 3, 4),
            (320.0, 568.0, 2, 3),
        ];

        for &(vw, vh, expected_cols, expected_rows) in &cases {
            for &scrollbar_w in &[0.0f64, 15.0f64] {
                let client_w = if vw <= 860.0 || vh <= 520.0 {
                    vw
                } else {
                    vw - scrollbar_w
                };
                let is_short_overlay = vh <= 520.0;
                let is_narrow_mobile = vw <= 400.0;
                let is_mobile_overlay = vw <= 680.0;
                let is_compact_overlay =
                    is_short_overlay || is_mobile_overlay || vh <= 720.0 || vw <= 860.0;
                let raw_explorer_w = if is_short_overlay {
                    client_w - 42.0
                } else if is_narrow_mobile {
                    client_w - 30.8
                } else if is_mobile_overlay {
                    client_w - 38.8
                } else {
                    let dialog_outer_w = 1280.0f64.min(vw * 0.96).min((client_w - 48.0).max(200.0));
                    dialog_outer_w - 34.0
                };
                let fallback_explorer_w = resolve_responsive_grid_width(raw_explorer_w, vw, vh);
                let chrome_h: f64 = if is_short_overlay {
                    93.0
                } else if vw <= 480.0 {
                    130.4
                } else if is_mobile_overlay {
                    135.2
                } else if is_compact_overlay {
                    126.0
                } else {
                    225.0
                };
                let raw_avail_h = vh - chrome_h;
                let fallback_explorer_h = resolve_responsive_grid_height(raw_avail_h, vw, vh);
                let tiling = compute_explorer_grid_tiling(fallback_explorer_w, fallback_explorer_h);
                assert_eq!(
                    tiling.cols, expected_cols,
                    "Viewport {vw}x{vh} (scrollbar {scrollbar_w}px, raw width {raw_explorer_w:.1}px) must resolve to {expected_cols} cols"
                );
                assert_eq!(
                    tiling.rows, expected_rows,
                    "Viewport {vw}x{vh} (raw height {raw_avail_h:.1}px) must resolve to {expected_rows} rows"
                );
                assert_eq!(tiling.per_page, expected_cols * expected_rows);
                assert!(
                    tiling.per_page >= 6,
                    "Viewport {vw}x{vh} must never degrade to 3 cards per page (got {})",
                    tiling.per_page
                );

                // Verify that `tiling.rows` actually fits inside `raw_avail_h` under responsive tile metrics
                let (_min_w, row_h, gap) = responsive_grid_tile_metrics(vw, vh);
                let actual_grid_h = (tiling.rows as f64) * row_h + ((tiling.rows - 1) as f64) * gap;
                assert!(
                    actual_grid_h <= raw_avail_h + 1e-6,
                    "Viewport {vw}x{vh}: {} rows ({actual_grid_h:.1}px) must fit inside available height ({raw_avail_h:.1}px)",
                    tiling.rows
                );
            }
        }
    }

    #[test]
    fn auto_height_dialog_budget_fits_viewport_across_collapsed_and_expanded_filter_states() {
        // Verifies that across desktop, tablet, mobile landscape, and mobile portrait viewports:
        // 1. `compute_explorer_grid_tiling` fits complete unclipped rows inside `max_dialog_h - chrome`
        //    both when filters are collapsed and when `Monsters` sub-facets are expanded.
        // 2. Landscape mobile (`844x390`, `667x375`) fits 3 rows (`18` and `15` cards) when collapsed
        //    and 2 rows (`12` and `10` cards) when expanded; `568x320` fits 2 rows (`8` cards) collapsed
        //    and 1 row (`4` cards) expanded; `320x568` fits 3 rows (`6` cards) collapsed and 2 rows (`4` cards) expanded.
        // 3. Toggling filters open -> closed preserves `anchor_idx` without losing the user's place.
        let viewports: [(f64, f64, f64, f64, usize, usize, usize); 9] = [
            // (vw, vh, collapsed_chrome, expanded_chrome, expected_cols, expected_collapsed_rows, expected_expanded_rows)
            (1920.0, 1080.0, 130.6, 185.4, 7usize, 4usize, 4usize),
            (1440.0, 900.0, 130.6, 185.4, 7, 3, 3),
            (1280.0, 800.0, 130.6, 214.6, 7, 2, 2),
            (844.0, 390.0, 81.8, 152.0, 6, 3, 2),
            (667.0, 375.0, 81.8, 172.0, 5, 3, 2),
            (568.0, 320.0, 81.8, 172.0, 4, 2, 1),
            (390.0, 844.0, 119.2, 248.0, 3, 5, 4),
            (375.0, 667.0, 119.2, 248.0, 3, 4, 3),
            (320.0, 568.0, 119.2, 241.0, 2, 3, 2),
        ];

        for &(
            vw,
            vh,
            collapsed_chrome,
            expanded_chrome,
            exp_cols,
            exp_collapsed_rows,
            exp_expanded_rows,
        ) in &viewports
        {
            let is_short = vh <= 520.0;
            let is_narrow = vw <= 400.0;
            let is_mobile = vw <= 680.0;
            let is_compact = is_short || is_mobile || vh <= 720.0 || vw <= 860.0;
            let max_dialog_h = vh
                - if is_short || is_narrow {
                    11.2
                } else if is_mobile {
                    16.0
                } else if is_compact {
                    24.0
                } else {
                    94.4
                };
            let raw_explorer_w = if is_short {
                vw - 42.0
            } else if is_narrow {
                vw - 30.8
            } else if is_mobile {
                vw - 38.8
            } else {
                let dialog_outer_w = 1280.0f64.min(vw * 0.96).min((vw - 48.0).max(200.0));
                dialog_outer_w - 34.0
            };
            let explorer_w = resolve_responsive_grid_width(raw_explorer_w, vw, vh);
            let (_min_w, row_h, gap) = responsive_grid_tile_metrics(vw, vh);

            let raw_collapsed_h = max_dialog_h - collapsed_chrome;
            let avail_collapsed_h = resolve_responsive_grid_height(raw_collapsed_h, vw, vh);
            let collapsed_tiling = compute_explorer_grid_tiling(explorer_w, avail_collapsed_h);
            assert_eq!(collapsed_tiling.cols, exp_cols);
            assert_eq!(collapsed_tiling.rows, exp_collapsed_rows);
            let collapsed_req_h =
                (collapsed_tiling.rows as f64) * row_h + ((collapsed_tiling.rows - 1) as f64) * gap;
            assert!(
                collapsed_req_h <= raw_collapsed_h + 1e-6,
                "{vw}x{vh} collapsed: {collapsed_req_h:.1}px > {raw_collapsed_h:.1}px"
            );

            let raw_expanded_h = max_dialog_h - expanded_chrome;
            let avail_expanded_h = resolve_responsive_grid_height(raw_expanded_h, vw, vh);
            let expanded_tiling = compute_explorer_grid_tiling(explorer_w, avail_expanded_h);
            assert_eq!(expanded_tiling.cols, exp_cols);
            assert_eq!(expanded_tiling.rows, exp_expanded_rows);
            let expanded_req_h =
                (expanded_tiling.rows as f64) * row_h + ((expanded_tiling.rows - 1) as f64) * gap;
            assert!(
                expanded_req_h <= raw_expanded_h + 1e-6,
                "{vw}x{vh} expanded: {expanded_req_h:.1}px > {raw_expanded_h:.1}px"
            );

            // Verify toggling filters open -> closed preserves anchor_idx
            let total_items = 14139usize;
            let mut pag = TiledPaginationState::new(collapsed_tiling.per_page);
            pag.navigate_to_page(3, total_items);
            let anchor = pag.anchor_idx;
            pag.retile(expanded_tiling.per_page, total_items);
            assert_eq!(pag.anchor_idx, anchor);
            assert!(pag.page * pag.per_page <= anchor && anchor < (pag.page + 1) * pag.per_page);
            pag.retile(collapsed_tiling.per_page, total_items);
            assert_eq!(pag.anchor_idx, anchor);
            assert_eq!(pag.page, 3);
        }
    }
}

pub mod query_tests {
    use ygo_psct_core::db::CardIndex;
    use ygo_psct_core::lexer::LevelKind;
    use ygo_psct_core::query::*;
    use ygo_psct_core::types::{Attribute, CardData, CardType, Race};

    #[test]
    fn winnow_extracts_compound_archetype_stat_and_disjunctive_queries() {
        let index = CardIndex::cached_corpus_index();

        // 1. Compound Archetype + Race + SubType (`"Number" Dragon Xyz Monster`)
        let numeron = r#"Special Summon 1 "Number" Dragon Xyz Monster from your Extra Deck"#;
        let num_queries = extract_queries_from_clause(numeron, index);
        assert_eq!(num_queries.len(), 1);
        assert_eq!(
            num_queries[0].1,
            CardQuery::And(vec![
                CardQuery::Archetype {
                    name: "Number".to_string(),
                    setcode: Some(0x48),
                },
                CardQuery::Race(Race::DRAGON.bits()),
                CardQuery::Category(CardCategoryFilter::XyzMonster),
            ])
        );

        // 2. Pre-quote Level + Archetype (`1 Level 4 or lower "Dark Magician" monster`)
        let pre_level =
            r#"Special Summon 1 Level 4 or lower "Dark Magician" monster from your Deck"#;
        let pre_queries = extract_queries_from_clause(pre_level, index);
        assert_eq!(pre_queries.len(), 1);
        assert_eq!(
            pre_queries[0].1,
            CardQuery::And(vec![
                CardQuery::LevelRankLink {
                    kind: LevelKind::Level,
                    op: CmpOp::Le,
                    value: 4,
                },
                CardQuery::Archetype {
                    name: "Dark Magician".to_string(),
                    setcode: Some(0x10a2),
                },
                CardQuery::Category(CardCategoryFilter::MainDeckMonster),
            ])
        );

        // 3. Post-head Stat requirement (`1 Pendulum Monster with 1500 or less ATK`)
        let odd_eyes = "add 1 Pendulum Monster with 1500 or less ATK from your Deck to your hand";
        let stat_queries = extract_queries_from_clause(odd_eyes, index);
        assert_eq!(stat_queries.len(), 1);
        assert_eq!(
            stat_queries[0].1,
            CardQuery::And(vec![
                CardQuery::Stat {
                    kind: StatKind::Atk,
                    op: CmpOp::Le,
                    value: 1500,
                },
                CardQuery::Category(CardCategoryFilter::PendulumMonster),
                CardQuery::Category(CardCategoryFilter::MainDeckMonster),
            ])
        );

        // 4. Disjunctive Attributes & Races (`1 LIGHT or DARK Dragon or Spellcaster monster`)
        let chaos = "add 1 LIGHT or DARK Dragon or Spellcaster monster from your Deck to your hand";
        let chaos_queries = extract_queries_from_clause(chaos, index);
        assert_eq!(chaos_queries.len(), 1);
        assert_eq!(
            chaos_queries[0].1,
            CardQuery::And(vec![
                CardQuery::Attribute((Attribute::LIGHT | Attribute::DARK).bits()),
                CardQuery::Race((Race::DRAGON | Race::SPELLCASTER).bits()),
                CardQuery::Category(CardCategoryFilter::MainDeckMonster),
            ])
        );
    }

    fn query_contains_mentions(q: &CardQuery) -> bool {
        match q {
            CardQuery::MentionsCard(_) => true,
            CardQuery::And(items) | CardQuery::Or(items) => {
                items.iter().any(query_contains_mentions)
            }
            CardQuery::Except(base, _) => query_contains_mentions(base),
            _ => false,
        }
    }

    #[test]
    fn extract_queries_never_fabricates_mentions_card_without_mentions_marker() {
        let index = CardIndex::cached_corpus_index();

        // Dark Magician Girl (`38033121`) references "Dark Magician" and "Magician of Black Chaos",
        // but does NOT ask for cards that mention them.
        let dmg = index.get_card(38033121).expect("Dark Magician Girl");
        let dmg_queries = extract_queries_from_clause(&dmg.desc, index);
        assert!(
            dmg_queries.is_empty(),
            "Dark Magician Girl must not extract any MentionsCard or Archetype clause query, got {dmg_queries:?}"
        );

        // Magician's Rod (`7084129`) explicitly asks for `1 Spell/Trap ... that mentions "Dark Magician"`
        let rod = index.get_card(7084129).expect("Magician's Rod");
        let rod_queries = extract_queries_from_clause(&rod.desc, index);
        assert!(rod_queries.iter().any(|(label, q)| {
            label == "Spell/Trap that mentions \"Dark Magician\""
                && *q
                    == CardQuery::And(vec![
                        CardQuery::Category(CardCategoryFilter::SpellOrTrap),
                        CardQuery::MentionsCard(46986414),
                    ])
        }));

        // Dark Magic Inheritance (`41735184`) explicitly asks for `1 Spell/Trap ... that specifically lists the card "Dark Magician" or "Dark Magician Girl" in its text, except "Dark Magic Inheritance"`
        let dmi = index.get_card(41735184).expect("Dark Magic Inheritance");
        let dmi_queries = extract_queries_from_clause(&dmi.desc, index);
        assert_eq!(dmi_queries.len(), 2);
        assert_eq!(
            dmi_queries[0].0,
            "Spell/Trap that mentions \"Dark Magician\""
        );
        assert_eq!(
            dmi_queries[1].0,
            "Spell/Trap that mentions \"Dark Magician Girl\""
        );

        // Elemental HERO Brave Neos (`64655485`) explicitly asks for `1 Spell/Trap ... that specifically lists the card "Elemental HERO Neos" in its text`
        let brave_neos = index.get_card(64655485).expect("Elemental HERO Brave Neos");
        let bn_queries = extract_queries_from_clause(&brave_neos.desc, index);
        assert!(bn_queries.iter().any(|(label, q)| {
            label == "Spell/Trap that mentions \"Elemental HERO Neos\""
                && *q
                    == CardQuery::And(vec![
                        CardQuery::Category(CardCategoryFilter::SpellOrTrap),
                        CardQuery::MentionsCard(89943723),
                    ])
        }));

        // Bounded representative corpus invariant: any card whose extracted queries contain `MentionsCard`
        // must have a mentions-marker (`mention` / `list` / `in its text`) in its description.
        for card in index.cards().iter().step_by(200) {
            let extracted = extract_queries_from_clause(&card.desc, index);
            let has_mentions_q = extracted.iter().any(|(_, q)| query_contains_mentions(q));
            if has_mentions_q {
                let lower = card.desc.to_ascii_lowercase();
                assert!(
                    lower.contains("mention")
                        || lower.contains("list")
                        || lower.contains("in its text"),
                    "Card {} ({}) produced a MentionsCard query without a mentions-marker in text: {:?}",
                    card.id,
                    card.name,
                    extracted
                );
            }
        }
    }

    #[test]
    fn card_search_filter_state_transitions_prevent_invalid_combinations() {
        let index = CardIndex::cached_corpus_index();

        // 0. Default `All` state keeps category-specific facet rows collapsed
        let default_filter = CardSearchFilter::default();
        assert!(!default_filter.shows_monster_facets());
        assert!(!default_filter.shows_spell_subtypes());
        assert!(!default_filter.shows_trap_subtypes());

        // 1. Selecting Spells clears Trap subtypes and all Monster-only facets
        let mut f = CardSearchFilter::default();
        f.toggle_attribute(Attribute::DARK);
        f.toggle_race(Race::DRAGON);
        f.toggle_card_type(CardType::SYNCHRO);
        f.set_level_rank_link(Some(8));
        f.set_scale(Some(4));
        f.set_min_atk(Some(2500));
        f.set_max_atk(Some(3000));
        f.set_min_def(Some(2000));
        f.set_max_def(Some(2500));
        f.sub_categories.push(CardCategoryFilter::ContinuousTrap);
        f.sub_categories.push(CardCategoryFilter::QuickPlaySpell);
        f.sanitize_for_category(CorpusCategoryFilter::Spell);
        assert_eq!(f.category, CorpusCategoryFilter::Spell);
        assert!(!f.has_monster_facets());
        assert!(!f.shows_monster_facets());
        assert!(f.shows_spell_subtypes());
        assert!(!f.shows_trap_subtypes());
        assert_eq!(f.sub_categories, vec![CardCategoryFilter::QuickPlaySpell]);

        // 2. Selecting Traps clears Spell subtypes and all Monster-only facets
        f.toggle_attribute(Attribute::LIGHT);
        f.sub_categories.push(CardCategoryFilter::NormalSpell);
        f.sub_categories.push(CardCategoryFilter::CounterTrap);
        f.sanitize_for_category(CorpusCategoryFilter::Trap);
        assert_eq!(f.category, CorpusCategoryFilter::Trap);
        assert!(!f.has_monster_facets());
        assert!(!f.shows_monster_facets());
        assert!(!f.shows_spell_subtypes());
        assert!(f.shows_trap_subtypes());
        assert_eq!(f.sub_categories, vec![CardCategoryFilter::CounterTrap]);

        // 3. Selecting a Spell subtype automatically transitions category to Spells and clears Trap/Monster facets
        let mut f_spell_sub = CardSearchFilter::default();
        f_spell_sub.toggle_attribute(Attribute::DARK);
        f_spell_sub.toggle_race(Race::SPELLCASTER);
        f_spell_sub.set_level_rank_link(Some(7));
        assert_eq!(f_spell_sub.category, CorpusCategoryFilter::Monster);
        f_spell_sub.toggle_sub_category(CardCategoryFilter::QuickPlaySpell);
        assert_eq!(f_spell_sub.category, CorpusCategoryFilter::Spell);
        assert!(!f_spell_sub.has_monster_facets());
        assert_eq!(
            f_spell_sub.sub_categories,
            vec![CardCategoryFilter::QuickPlaySpell]
        );
        let (qp_cnt, _) = index.filter_cards("", &f_spell_sub, 50);
        assert!(qp_cnt > 0);

        // 4. Selecting a Trap subtype automatically transitions category to Traps and clears Spell/Monster facets
        f_spell_sub.toggle_sub_category(CardCategoryFilter::ContinuousTrap);
        assert_eq!(f_spell_sub.category, CorpusCategoryFilter::Trap);
        assert!(!f_spell_sub.has_monster_facets());
        assert_eq!(
            f_spell_sub.sub_categories,
            vec![CardCategoryFilter::ContinuousTrap]
        );

        // 5. Selecting any Monster-only facet (Attribute, Race, Frame, Ability, Lv/Rk/Link, Scale, ATK, DEF)
        // clears Spell/Trap subtypes and transitions category to Monsters
        for action in 0..8 {
            let mut m = CardSearchFilter::default();
            m.toggle_sub_category(CardCategoryFilter::ContinuousTrap);
            assert_eq!(m.category, CorpusCategoryFilter::Trap);
            assert!(!m.sub_categories.is_empty());

            match action {
                0 => m.toggle_attribute(Attribute::DARK),
                1 => m.set_race(Some(Race::DRAGON)),
                2 => m.toggle_card_type(CardType::SYNCHRO),
                3 => m.toggle_card_type(CardType::TUNER),
                4 => m.set_level_rank_link(Some(4)),
                5 => m.set_scale(Some(4)),
                6 => m.set_min_atk(Some(1500)),
                _ => m.set_min_def(Some(1000)),
            }
            assert_eq!(
                m.category,
                CorpusCategoryFilter::Monster,
                "Monster facet action {action} must transition category to Monster"
            );
            assert!(
                m.sub_categories.is_empty(),
                "Monster facet action {action} must clear Spell/Trap sub_categories"
            );
            assert!(m.shows_monster_facets());
            assert!(!m.shows_spell_subtypes());
            assert!(!m.shows_trap_subtypes());
        }

        // 6. Intra-monster rules: ExtraDeck scopes visible frames and strips incompatible frames/abilities;
        // LINK/XYZ strip all abilities; NORMAL/SYNCHRO only allow TUNER;
        // LINK hides DEF & Scale and bounds Link Rating to 1..=6
        let mut ed = CardSearchFilter::default();
        ed.toggle_card_type(CardType::RITUAL);
        ed.toggle_card_type(CardType::FUSION);
        ed.toggle_card_type(CardType::FLIP);
        ed.sanitize_for_category(CorpusCategoryFilter::ExtraDeck);
        assert_eq!(ed.card_type_mask, CardType::FUSION);
        assert_eq!(
            ed.visible_monster_frame_options(),
            CardSearchFilter::EXTRA_DECK_FRAME_OPTIONS
        );
        assert_eq!(
            ed.visible_monster_ability_options(),
            CardSearchFilter::TUNER_TOON_ABILITY_OPTIONS
        );

        let mut link_filter = CardSearchFilter::default();
        link_filter.set_scale(Some(4));
        link_filter.set_min_def(Some(2000));
        link_filter.set_ability(Some(CardType::TUNER));
        link_filter.set_level_rank_link(Some(8));
        link_filter.set_frame(Some(CardType::LINK));
        assert_eq!(link_filter.card_type_mask, CardType::LINK);
        assert!(link_filter.visible_monster_ability_options().is_empty());
        assert!(!link_filter.shows_scale_input());
        assert!(!link_filter.shows_def_inputs());
        assert_eq!(link_filter.scale, None);
        assert_eq!(link_filter.min_def, None);
        assert_eq!(link_filter.level_rank_link, None);
        assert_eq!(link_filter.level_rank_link_bounds(), (1, 6));
        link_filter.set_level_rank_link(Some(0));
        assert_eq!(link_filter.level_rank_link, None);
        link_filter.set_level_rank_link(Some(2));
        assert_eq!(link_filter.level_rank_link, Some(2));

        // 7. Effect + Fusion in Monster Frame unions both frames
        let mut effect_or_fusion = CardSearchFilter::default();
        effect_or_fusion.toggle_card_type(CardType::EFFECT);
        effect_or_fusion.toggle_card_type(CardType::FUSION);
        let (ef_cnt, ef_cards) = index.filter_cards("", &effect_or_fusion, 100);
        assert!(ef_cnt > 10);
        assert!(ef_cards
            .iter()
            .any(|c| c.card_type.contains(CardType::EFFECT)
                && !c.card_type.contains(CardType::FUSION)));

        // 8. Transient min_atk > max_atk while typing does not yield 0 results
        let mut typing_atk = CardSearchFilter::default();
        typing_atk.set_min_atk(Some(2500));
        typing_atk.set_max_atk(Some(3));
        let (atk_cnt, _) = index.filter_cards("", &typing_atk, 50);
        assert!(atk_cnt > 0);
    }

    #[test]
    fn all_eight_sort_fields_and_boundary_conditions_work_in_both_directions() {
        use ygo_psct_core::db::{
            decode_popularity_sidecar, encode_popularity_sidecar, ArchetypeEntry, CardIndex,
        };
        use ygo_psct_core::types::{
            min_nonzero_release_days, parse_iso_date_days_since_1999, LinkMarkers,
            PRERELEASE_DATE_DAYS,
        };

        // Verify ISO date parsing and min_nonzero_release_days
        let d_1999 = parse_iso_date_days_since_1999("1999-02-04T00:00:00.000Z").unwrap();
        let d_2002 = parse_iso_date_days_since_1999("2002-03-08T00:00:00.000Z").unwrap();
        let d_2022 = parse_iso_date_days_since_1999("2022-01-19T06:00:00.000Z").unwrap();
        assert!(d_1999 < d_2002 && d_2002 < d_2022);
        assert_eq!(
            min_nonzero_release_days(
                Some("2002-03-08T00:00:00.000Z"),
                Some("1999-02-04T00:00:00.000Z"),
                Some("2022-01-19T06:00:00.000Z"),
            ),
            Some(d_1999)
        );

        // Verify default direction per sort field and toggle behavior
        assert_eq!(
            CardSortField::Popularity.default_direction(),
            SortDirection::Desc
        );
        assert_eq!(
            CardSortField::ReleaseDate.default_direction(),
            SortDirection::Desc
        );
        assert_eq!(CardSortField::Name.default_direction(), SortDirection::Asc);
        assert_eq!(CardSortField::Atk.default_direction(), SortDirection::Desc);
        assert_eq!(CardSortField::Def.default_direction(), SortDirection::Desc);
        assert_eq!(
            CardSortField::LevelRankLink.default_direction(),
            SortDirection::Desc
        );
        assert_eq!(
            CardSortField::Scale.default_direction(),
            SortDirection::Desc
        );
        assert_eq!(
            CardSortField::Centrality.default_direction(),
            SortDirection::Desc
        );

        let mut f_sort = CardSearchFilter::default();
        assert!(!f_sort.has_explicit_sort());
        assert_eq!(
            f_sort.effective_sort(),
            (CardSortField::Popularity, SortDirection::Desc)
        );
        f_sort.set_sort_field(CardSortField::Name);
        assert!(f_sort.has_explicit_sort());
        assert_eq!(
            f_sort.effective_sort(),
            (CardSortField::Name, SortDirection::Asc)
        );
        f_sort.toggle_sort_direction();
        assert_eq!(
            f_sort.effective_sort(),
            (CardSortField::Name, SortDirection::Desc)
        );

        // Build a synthetic corpus covering all boundary conditions:
        // - High-ATK / High-DEF monster ("Alpha Boss Dragon", 3000 ATK / 2500 DEF, Lv 8, 2002)
        // - Zero-ATK / Zero-DEF monster mentioning Alpha ("Beta Support Mage", 0 ATK / 0 DEF, Lv 1, 2020)
        // - Question-mark `?` ATK/DEF monster ("Gamma Mystery Avatar", -2 ATK / -2 DEF, Lv 10, 2010)
        // - Link Monster with Link Marker bitmask in `def` ("Delta Link Knight", 1600 ATK, def=bitmask, Link-2, 2023)
        // - Pendulum Scale 0 monster ("Epsilon Gate Zero", 0 ATK / 0 DEF, Lv 7, Scale 0, 2017)
        // - Pendulum Scale 8 monster ("Zeta Pendulum Magician", 1500 ATK / 1200 DEF, Lv 4, Scale 8, 2016)
        // - 9-digit pre-release Spell mentioning Alpha ("Eta Spoiler Spell", id=101305001, release_date=0)
        // - Classic Trap ("Theta Counter Trap", 1999)
        let cards = vec![
            CardData {
                id: 10001,
                alias: 0,
                conditional_alias: None,
                name: "Alpha Boss Dragon".to_string(),
                card_type: CardType::MONSTER | CardType::NORMAL,
                atk: 3000,
                def: 2500,
                level: 8,
                race: Race::DRAGON,
                attribute: Attribute::LIGHT,
                setcode: 0,
                desc: "A legendary boss dragon.".to_string(),
                art: None,
                release_date: d_2002,
            },
            CardData {
                id: 10002,
                alias: 0,
                conditional_alias: None,
                name: "Beta Support Mage".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 0,
                def: 0,
                level: 1,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "Special Summon 1 \"Alpha Boss Dragon\" from your hand or GY.".to_string(),
                art: None,
                release_date: 7500,
            },
            CardData {
                id: 10003,
                alias: 0,
                conditional_alias: None,
                name: "Gamma Mystery Avatar".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: -2,
                def: -2,
                level: 10,
                race: Race::FIEND,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "This card's ATK/DEF become the highest ATK on the field + 100.".to_string(),
                art: None,
                release_date: 4000,
            },
            CardData {
                id: 10004,
                alias: 0,
                conditional_alias: None,
                name: "Delta Link Knight".to_string(),
                card_type: CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                atk: 1600,
                def: (LinkMarkers::TOP | LinkMarkers::BOTTOM_LEFT | LinkMarkers::BOTTOM_RIGHT)
                    .bits() as i32,
                level: 2,
                race: Race::WARRIOR,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "2 Effect Monsters".to_string(),
                art: None,
                release_date: 8900,
            },
            CardData {
                id: 10005,
                alias: 0,
                conditional_alias: None,
                name: "Epsilon Gate Zero".to_string(),
                card_type: CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
                atk: 0,
                def: 0,
                level: 7, // Scale 0 in bits 16..32
                race: Race::FIEND,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "Pendulum Scale 0 monster.".to_string(),
                art: None,
                release_date: 6600,
            },
            CardData {
                id: 10006,
                alias: 0,
                conditional_alias: None,
                name: "Zeta Pendulum Magician".to_string(),
                card_type: CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
                atk: 1500,
                def: 1200,
                level: 4 | (8 << 24) | (8 << 16),
                race: Race::SPELLCASTER,
                attribute: Attribute::LIGHT,
                setcode: 0,
                desc: "Pendulum Scale 8 monster.".to_string(),
                art: None,
                release_date: 6200,
            },
            CardData {
                id: 101305001,
                alias: 0,
                conditional_alias: None,
                name: "Eta Spoiler Spell".to_string(),
                card_type: CardType::SPELL | CardType::QUICKPLAY,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "Add 1 \"Alpha Boss Dragon\" from your Deck to your hand.".to_string(),
                art: None,
                release_date: 0, // 9-digit pre-release ID -> treated as PRERELEASE_DATE_DAYS
            },
            CardData {
                id: 10008,
                alias: 0,
                conditional_alias: None,
                name: "Theta Counter Trap".to_string(),
                card_type: CardType::TRAP | CardType::COUNTER,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "When a Spell/Trap is activated: Negate the activation.".to_string(),
                art: None,
                release_date: d_1999,
            },
        ];

        let mut idx = CardIndex::from_cards_and_archetypes(cards, Vec::<ArchetypeEntry>::new());

        // 1. Centrality sort (Desc & Asc):
        // Alpha Boss Dragon (10001) is mentioned by 2 cards (Beta & Eta) -> centrality = 200
        // Beta (10002) and Eta (101305001) each mention 1 card -> centrality = 1
        // All other cards have 0 mentions -> centrality = 0
        assert_eq!(idx.card_centrality_score(10001), 200);
        assert_eq!(idx.card_centrality_score(10002), 1);
        assert_eq!(idx.card_centrality_score(101305001), 1);
        assert_eq!(idx.card_centrality_score(10004), 0);

        let mut filter = CardSearchFilter::default();
        filter.set_sort_field(CardSortField::Centrality);
        let (_, cent_desc) = idx.filter_cards("", &filter, 20);
        assert_eq!(cent_desc[0].id, 10001);
        assert!(cent_desc[1].id == 10002 || cent_desc[1].id == 101305001);

        filter.toggle_sort_direction();
        let (_, cent_asc) = idx.filter_cards("", &filter, 20);
        assert_eq!(cent_asc.last().unwrap().id, 10001);

        // 2. Popularity (popularity.bin sidecar + centrality fallback when unranked):
        // Before popularity.bin is loaded, Popularity falls back to PSCT centrality, so 10001 is #1
        let default_filter = CardSearchFilter::default();
        let (_, pop_fallback) = idx.filter_cards("", &default_filter, 20);
        assert_eq!(pop_fallback[0].id, 10001);

        // Encode and decode popularity.bin sidecar with Delta Link Knight (#1), Theta Counter Trap (#2), and Eta Spoiler Spell (#3)
        let sidecar_bytes = encode_popularity_sidecar(&[(10004, 1), (10008, 2), (101305001, 3)]);
        let decoded_pairs = decode_popularity_sidecar(&sidecar_bytes).expect("decode sidecar");
        assert_eq!(decoded_pairs, vec![(10004, 1), (10008, 2), (101305001, 3)]);
        idx.apply_popularity_sidecar_bytes(&sidecar_bytes)
            .expect("apply sidecar");
        assert_eq!(idx.card_pop_rank(10004), Some(1));
        assert_eq!(idx.card_pop_rank(10008), Some(2));
        assert_eq!(idx.card_pop_rank(101305001), Some(3));
        assert_eq!(idx.card_pop_rank(10001), None);

        let (_, pop_desc) = idx.filter_cards("", &default_filter, 20);
        // Order: #1 Delta (rank 1) -> #2 Theta (rank 2) -> #3 Eta (rank 3) -> #4 Alpha (centrality fallback when unranked)
        assert_eq!(pop_desc[0].id, 10004);
        assert_eq!(pop_desc[1].id, 10008);
        assert_eq!(pop_desc[2].id, 101305001);
        assert_eq!(pop_desc[3].id, 10001);

        let mut pop_asc_filter = CardSearchFilter::default();
        pop_asc_filter.set_sort_field(CardSortField::Popularity);
        pop_asc_filter.toggle_sort_direction();
        let (_, pop_asc) = idx.filter_cards("", &pop_asc_filter, 20);
        assert_eq!(pop_asc.last().unwrap().id, 10004);

        // 3. ReleaseDate sort (Desc & Asc) including 9-digit pre-release ID (101305001):
        let mut rel_filter = CardSearchFilter::default();
        rel_filter.set_sort_field(CardSortField::ReleaseDate);
        let (_, rel_desc) = idx.filter_cards("", &rel_filter, 20);
        assert_eq!(
            rel_desc[0].id, 101305001,
            "9-digit pre-release card must sort as newest in ReleaseDate Desc"
        );
        assert_eq!(
            rel_desc[0].effective_release_date(),
            Some(PRERELEASE_DATE_DAYS)
        );
        assert_eq!(rel_desc[1].id, 10004); // 8900
        assert_eq!(rel_desc.last().unwrap().id, 10008); // d_1999

        rel_filter.toggle_sort_direction();
        let (_, rel_asc) = idx.filter_cards("", &rel_filter, 20);
        assert_eq!(
            rel_asc[0].id, 10008,
            "1999 card must sort as oldest in ReleaseDate Asc"
        );
        assert_eq!(rel_asc[1].id, 10001); // d_2002
        assert_eq!(rel_asc.last().unwrap().id, 101305001);

        // 4. Name sort (Asc A-Z & Desc Z-A):
        let mut name_filter = CardSearchFilter::default();
        name_filter.set_sort_field(CardSortField::Name);
        let (_, name_asc) = idx.filter_cards("", &name_filter, 20);
        assert_eq!(name_asc[0].name, "Alpha Boss Dragon");
        assert_eq!(name_asc.last().unwrap().name, "Zeta Pendulum Magician");

        name_filter.toggle_sort_direction();
        let (_, name_desc) = idx.filter_cards("", &name_filter, 20);
        assert_eq!(name_desc[0].name, "Zeta Pendulum Magician");
        assert_eq!(name_desc.last().unwrap().name, "Alpha Boss Dragon");

        // 5. ATK sort (Desc & Asc):
        // Monsters with numeric ATK >= 0 first, then `?` ATK (-2), then Spells/Traps last in BOTH directions!
        let mut atk_filter = CardSearchFilter::default();
        atk_filter.set_sort_field(CardSortField::Atk);
        let (_, atk_desc) = idx.filter_cards("", &atk_filter, 20);
        assert_eq!(atk_desc[0].id, 10001); // 3000 ATK
        assert_eq!(atk_desc[1].id, 10004); // 1600 ATK
        assert_eq!(atk_desc[2].id, 10006); // 1500 ATK
                                           // Next two are 0 ATK monsters (10002, 10005), then `?` ATK monster (10003), then Spells/Traps (10008, 101305001)
        assert_eq!(atk_desc[5].id, 10003); // ? ATK (-2)
        assert!(!atk_desc[6].card_type.is_monster());
        assert!(!atk_desc[7].card_type.is_monster());

        atk_filter.toggle_sort_direction();
        let (_, atk_asc) = idx.filter_cards("", &atk_filter, 20);
        // In Asc (Low-High), 0 ATK monsters come first (NOT Spells/Traps or -2 `?` ATK!), then 1500, 1600, 3000, then `?` ATK, then Spells/Traps last
        assert_eq!(atk_asc[0].atk, 0);
        assert!(atk_asc[0].card_type.is_monster());
        assert_eq!(atk_asc[1].atk, 0);
        assert!(atk_asc[1].card_type.is_monster());
        assert_eq!(atk_asc[4].id, 10001); // 3000 ATK
        assert_eq!(atk_asc[5].id, 10003); // ? ATK (-2)
        assert!(!atk_asc[6].card_type.is_monster());
        assert!(!atk_asc[7].card_type.is_monster());

        // 6. DEF sort (Desc & Asc):
        // Non-Link monsters with numeric DEF >= 0 first, then `?` DEF (-2), then Link monsters (no DEF) and Spells/Traps last!
        let mut def_filter = CardSearchFilter::default();
        def_filter.set_sort_field(CardSortField::Def);
        let (_, def_desc) = idx.filter_cards("", &def_filter, 20);
        assert_eq!(def_desc[0].id, 10001); // 2500 DEF
        assert_eq!(def_desc[1].id, 10006); // 1200 DEF
        assert_eq!(def_desc[4].id, 10003); // ? DEF (-2)
        assert_eq!(
            def_desc[5].id, 10004,
            "Link monster must sort after non-Link monsters in DEF sort"
        );
        assert!(!def_desc[6].card_type.is_monster());
        assert!(!def_desc[7].card_type.is_monster());

        def_filter.toggle_sort_direction();
        let (_, def_asc) = idx.filter_cards("", &def_filter, 20);
        assert_eq!(def_asc[0].def, 0);
        assert!(
            def_asc[0].card_type.is_monster() && !def_asc[0].card_type.contains(CardType::LINK)
        );
        assert_eq!(def_asc[3].id, 10001); // 2500 DEF
        assert_eq!(def_asc[4].id, 10003); // ? DEF (-2)
        assert_eq!(def_asc[5].id, 10004); // Link monster
        assert!(!def_asc[6].card_type.is_monster());
        assert!(!def_asc[7].card_type.is_monster());

        // 7. LevelRankLink sort (Desc & Asc):
        // Monsters sorted by Level/Rank/Link rating first; Spells/Traps always sort last!
        let mut lv_filter = CardSearchFilter::default();
        lv_filter.set_sort_field(CardSortField::LevelRankLink);
        let (_, lv_desc) = idx.filter_cards("", &lv_filter, 20);
        assert_eq!(lv_desc[0].id, 10003); // Lv 10
        assert_eq!(lv_desc[1].id, 10001); // Lv 8
        assert_eq!(lv_desc[5].id, 10002); // Lv 1
        assert!(!lv_desc[6].card_type.is_monster());
        assert!(!lv_desc[7].card_type.is_monster());

        lv_filter.toggle_sort_direction();
        let (_, lv_asc) = idx.filter_cards("", &lv_filter, 20);
        assert_eq!(lv_asc[0].id, 10002); // Lv 1
        assert_eq!(lv_asc[1].id, 10004); // Link-2
        assert_eq!(lv_asc[5].id, 10003); // Lv 10
        assert!(!lv_asc[6].card_type.is_monster());
        assert!(!lv_asc[7].card_type.is_monster());

        // 8. Scale sort (Desc & Asc):
        // Pendulum monsters (including Scale 0!) always sort before non-Pendulum monsters and Spells/Traps!
        let mut scale_filter = CardSearchFilter::default();
        scale_filter.set_sort_field(CardSortField::Scale);
        let (_, scale_desc) = idx.filter_cards("", &scale_filter, 20);
        assert_eq!(scale_desc[0].id, 10006); // Scale 8 Pendulum
        assert_eq!(scale_desc[1].id, 10005); // Scale 0 Pendulum
        assert!(scale_desc[2..].iter().all(|c| !c.card_type.is_pendulum()));

        scale_filter.toggle_sort_direction();
        let (_, scale_asc) = idx.filter_cards("", &scale_filter, 20);
        assert_eq!(
            scale_asc[0].id, 10005,
            "Scale 0 Pendulum monster must be #1 in Scale Asc sort"
        );
        assert_eq!(scale_asc[1].id, 10006); // Scale 8 Pendulum
        assert!(scale_asc[2..].iter().all(|c| !c.card_type.is_pendulum()));

        // 9. Search + Sort interaction:
        // CardIndex::filter_cards always enforces `filter.effective_sort()` — non-Popularity sorts
        // (e.g. Atk Asc) order matching results 100% strictly by `compare_sortable_cards`.
        let mut explicit_atk_asc = CardSearchFilter::default();
        explicit_atk_asc.set_sort_field(CardSortField::Atk);
        explicit_atk_asc.toggle_sort_direction(); // Asc
        let (q_cnt, q_explicit) = idx.filter_cards("a", &explicit_atk_asc, 20);
        assert!(q_cnt >= 2);
        // Among monsters matching "a" ("Alpha Boss Dragon" 3000 ATK, "Gamma Mystery Avatar" ? ATK),
        // Alpha (numeric 3000 ATK) comes before Gamma (? ATK)
        let alpha_pos = q_explicit.iter().position(|c| c.id == 10001).unwrap();
        let gamma_pos = q_explicit.iter().position(|c| c.id == 10003).unwrap();
        assert!(alpha_pos < gamma_pos);
    }

    #[test]
    fn has_non_default_sort_tracks_effective_sort_independent_of_explicit_flag() {
        use ygo_psct_core::query::{CardSearchFilter, CardSortField, SortDirection};

        let mut f = CardSearchFilter::default();
        assert!(!f.has_non_default_sort());
        assert_eq!(
            f.effective_sort(),
            (CardSortField::Popularity, SortDirection::Desc)
        );

        // Explicitly selecting Popularity (default Desc) still matches default sort -> false
        f.set_sort_field(CardSortField::Popularity);
        assert!(f.has_explicit_sort());
        assert!(!f.has_non_default_sort());

        // Toggling direction to Popularity Asc -> true
        f.toggle_sort_direction();
        assert_eq!(
            f.effective_sort(),
            (CardSortField::Popularity, SortDirection::Asc)
        );
        assert!(f.has_non_default_sort());

        // Toggling back to Popularity Desc -> false
        f.toggle_sort_direction();
        assert_eq!(
            f.effective_sort(),
            (CardSortField::Popularity, SortDirection::Desc)
        );
        assert!(!f.has_non_default_sort());

        // Switching to any non-Popularity sort field -> true
        f.set_sort_field(CardSortField::Name);
        assert!(f.has_non_default_sort());

        // reset_facets() restores default sort -> false
        f.reset_facets();
        assert!(!f.has_non_default_sort());
        assert_eq!(
            f.effective_sort(),
            (CardSortField::Popularity, SortDirection::Desc)
        );
    }

    #[test]
    fn filter_cards_enforces_match_tier_plus_strict_active_sort_invariants_across_all_sort_modes() {
        use std::cmp::Ordering;
        use ygo_psct_core::archetype::ArchetypeEntry;
        use ygo_psct_core::db::CardIndex;
        use ygo_psct_core::fuzzy::{MatchTier, PreparedQuery};
        use ygo_psct_core::query::{
            compare_sortable_cards, CardSearchFilter, CardSortField, SortDirection, SortableCard,
        };
        use ygo_psct_core::types::{Attribute, CardData, CardType, Race};

        fn sortable_of<'a>(index: &CardIndex, c: &'a CardData) -> SortableCard<'a> {
            let (popularity_score, centrality_score, release_date, name_rank) =
                index.card_sort_metrics_with_rank(c.id);
            SortableCard {
                id: c.id,
                name: &c.name,
                name_rank,
                card_type: c.card_type,
                atk: c.atk,
                def: c.def,
                level: c.level_or_rank(),
                scale: if c.card_type.is_pendulum() {
                    Some(c.left_scale())
                } else {
                    None
                },
                release_date,
                popularity_score,
                centrality_score,
            }
        }

        // Synthetic corpus covering all MatchTiers for "rainbow" / "ash" and diverse card stats
        let make_card = |id: u32,
                         name: &str,
                         card_type: CardType,
                         atk: i32,
                         def: i32,
                         level: u32,
                         release_date: u16,
                         desc: &str| CardData {
            id,
            alias: 0,
            conditional_alias: None,
            name: name.to_string(),
            card_type,
            atk,
            def,
            level,
            race: if card_type.is_monster() {
                Race::DRAGON
            } else {
                Race::empty()
            },
            attribute: if card_type.is_monster() {
                Attribute::LIGHT
            } else {
                Attribute::empty()
            },
            setcode: 0,
            desc: desc.to_string(),
            art: None,
            release_date,
        };

        let m_eff = CardType::MONSTER | CardType::EFFECT;
        let m_pend = CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM;
        let m_link = CardType::MONSTER | CardType::EFFECT | CardType::LINK;
        let s_norm = CardType::SPELL;
        let t_norm = CardType::TRAP;

        let cards = vec![
            // ExactName for "rainbow"
            make_card(20001, "Rainbow", s_norm, 0, 0, 0, 5000, "Draw 1 card."),
            // ExactTokens for "rainbow" — longer name, highest popularity!
            make_card(
                20002,
                "Rainbow Bridge Bifrost",
                s_norm,
                0,
                0,
                0,
                9000,
                "Add 1 \"Rainbow Bridge\" from your Deck to your hand.",
            ),
            // ExactTokens for "rainbow" — shorter name, much lower popularity
            make_card(
                20003,
                "Rainbow Bridge",
                s_norm,
                0,
                0,
                0,
                6000,
                "Add 1 \"Rainbow\" card from your Deck to your hand.",
            ),
            // ExactTokens for "rainbow" — high ATK monster
            make_card(
                20004,
                "Rainbow Dragon",
                m_eff,
                4000,
                0,
                10,
                3000,
                "Cannot be Normal Summoned/Set.",
            ),
            // ExactTokens for "rainbow" — Pendulum Scale 7
            make_card(
                20005,
                "Rainbow Pendulum Overlord",
                m_pend,
                2500,
                2000,
                (7u32 << 24) | (7u32 << 16) | 7,
                7500,
                "Pendulum Effect.",
            ),
            // PrefixTokens for "rainbow"
            make_card(
                20006,
                "Rainbows of Radiance",
                t_norm,
                0,
                0,
                0,
                8200,
                "Gain 500 LP.",
            ),
            // FuzzyDist1 for "rainbow" ("rainbox" dist 1)
            make_card(
                20007,
                "Rainbox Link Knight",
                m_link,
                1800,
                5,
                2,
                8800,
                "2 Effect Monsters.",
            ),
            // FuzzyDist2 for "rainbow" ("twinbow" dist 2) — high popularity must NOT beat ExactTokens
            make_card(
                20008,
                "Battlewasp - Twinbow the Attacker",
                m_eff,
                1000,
                500,
                3,
                7000,
                "Special Summon this card.",
            ),
            // Initialism vs ExactTokens for "ash"
            make_card(
                20009,
                "Ash Blossom & Joyous Spring",
                m_eff,
                0,
                1800,
                3,
                6500,
                "Negate that effect.",
            ),
            make_card(
                20010,
                "Armed Sea Hunter",
                m_eff,
                1800,
                400,
                4,
                4000,
                "If this card battles.",
            ),
            // ? ATK/DEF monster matching "rainbow"
            make_card(
                20011,
                "Rainbow Mystery Entity",
                m_eff,
                -2,
                -2,
                8,
                4500,
                "Original ATK becomes ?",
            ),
        ];

        let mut idx = CardIndex::from_cards_and_archetypes(cards, Vec::<ArchetypeEntry>::new());
        // Make Bifrost (#2) much more popular than Rainbow Bridge (#500) and Rainbow Dragon (#200),
        // and make Twinbow (#1) even higher to verify MatchTier still outranks FuzzyDist2 under Popularity!
        idx.set_popularity_ranks(&[
            (20008, 1),   // Twinbow (FuzzyDist2)
            (20002, 2),   // Rainbow Bridge Bifrost (ExactTokens)
            (20009, 3),   // Ash Blossom (ExactTokens for "ash")
            (20006, 5),   // Rainbows of Radiance (PrefixTokens)
            (20010, 10),  // Armed Sea Hunter (Initialism for "ash")
            (20004, 200), // Rainbow Dragon (ExactTokens)
            (20005, 300), // Rainbow Pendulum Overlord (ExactTokens)
            (20003, 500), // Rainbow Bridge (ExactTokens)
            (20001, 900), // Rainbow (ExactName)
            (20007, 40),  // Rainbox Link Knight (FuzzyDist1)
            (20011, 600), // Rainbow Mystery Entity (ExactTokens)
        ]);

        // 1. Default filter, explicit set_sort_field(Popularity), and post-reset_facets() must produce identical order!
        let f_default = CardSearchFilter::default();
        let mut f_explicit_pop = CardSearchFilter::default();
        f_explicit_pop.set_sort_field(CardSortField::Popularity);
        let mut f_after_reset = CardSearchFilter::default();
        f_after_reset.set_sort_field(CardSortField::Name);
        f_after_reset.reset_facets();

        for query in ["rainbow", "rainbow bridge", "ash"] {
            let (t_def, r_def) = idx.filter_cards(query, &f_default, 50);
            let (t_exp, r_exp) = idx.filter_cards(query, &f_explicit_pop, 50);
            let (t_rst, r_rst) = idx.filter_cards(query, &f_after_reset, 50);
            let ids_def: Vec<u32> = r_def.iter().map(|c| c.id).collect();
            let ids_exp: Vec<u32> = r_exp.iter().map(|c| c.id).collect();
            let ids_rst: Vec<u32> = r_rst.iter().map(|c| c.id).collect();
            assert_eq!(t_def, t_exp);
            assert_eq!(t_def, t_rst);
            assert_eq!(ids_def, ids_exp);
            assert_eq!(ids_def, ids_rst);

            // Also verify `limit < total` returns exact prefix of full sorted results
            if t_def >= 3 {
                let (t_lim, r_lim) = idx.filter_cards(query, &f_default, 3);
                assert_eq!(t_lim, t_def);
                assert_eq!(
                    r_lim.iter().map(|c| c.id).collect::<Vec<_>>(),
                    ids_def[..3].to_vec()
                );
            }
        }

        // Verify tier + popularity ordering on "rainbow" (ExactName -> ExactTokens by pop -> PrefixTokens -> FuzzyDist1 -> FuzzyDist2)
        let (_, r_rainbow) = idx.filter_cards("rainbow", &f_default, 50);
        assert_eq!(r_rainbow[0].id, 20001); // ExactName: "Rainbow"
        assert_eq!(r_rainbow[1].id, 20002); // ExactTokens #1 pop: "Rainbow Bridge Bifrost"
        assert_eq!(r_rainbow[2].id, 20004); // ExactTokens #2 pop: "Rainbow Dragon"
        assert_eq!(r_rainbow.last().unwrap().id, 20008); // FuzzyDist2: "Twinbow"

        // Verify "rainbow bridge": ExactName ("Rainbow Bridge") #1, ExactTokens ("Rainbow Bridge Bifrost") #2
        let (_, r_rb) = idx.filter_cards("rainbow bridge", &f_default, 50);
        assert_eq!(r_rb[0].id, 20003);
        assert_eq!(r_rb[1].id, 20002);

        // Verify "ash": ExactTokens ("Ash Blossom") #1 ahead of Initialism ("Armed Sea Hunter")
        let (_, r_ash) = idx.filter_cards("ash", &f_default, 50);
        assert_eq!(r_ash[0].id, 20009);
        assert_eq!(r_ash[1].id, 20010);

        // 2. Under Popularity (both Desc and Asc): non-decreasing MatchTier, 0 popularity inversions within each tier
        let pq_rainbow = PreparedQuery::new("rainbow");
        for dir in [SortDirection::Desc, SortDirection::Asc] {
            let f = CardSearchFilter {
                sort_by: Some(CardSortField::Popularity),
                sort_dir: Some(dir),
                ..Default::default()
            };
            let (_, results) = idx.filter_cards("rainbow", &f, 50);
            assert!(results.len() >= 8);
            for w in results.windows(2) {
                let ta = idx
                    .match_card_tier(w[0].id, &w[0].name, &pq_rainbow)
                    .unwrap();
                let tb = idx
                    .match_card_tier(w[1].id, &w[1].name, &pq_rainbow)
                    .unwrap();
                assert!(
                    ta <= tb,
                    "MatchTier regression under Popularity {dir:?}: {} ({ta:?}) before {} ({tb:?})",
                    w[0].name,
                    w[1].name
                );
                if ta == tb {
                    let ord = compare_sortable_cards(
                        &sortable_of(&idx, w[0]),
                        &sortable_of(&idx, w[1]),
                        CardSortField::Popularity,
                        dir,
                    );
                    assert_ne!(
                        ord,
                        Ordering::Greater,
                        "Popularity {dir:?} inversion within {ta:?}: {} before {}",
                        w[0].name,
                        w[1].name
                    );
                }
            }
        }

        // 3. Under all 7 non-Popularity CardSortFields x 2 SortDirections:
        //    0 adjacent compare_sortable_cards inversions on BOTH empty and non-empty queries!
        const NON_POP_FIELDS: [CardSortField; 7] = [
            CardSortField::ReleaseDate,
            CardSortField::Name,
            CardSortField::Atk,
            CardSortField::Def,
            CardSortField::LevelRankLink,
            CardSortField::Scale,
            CardSortField::Centrality,
        ];
        for field in NON_POP_FIELDS {
            for dir in [SortDirection::Desc, SortDirection::Asc] {
                let f = CardSearchFilter {
                    sort_by: Some(field),
                    sort_dir: Some(dir),
                    ..Default::default()
                };
                for query in ["", "rainbow"] {
                    let (total, results) = idx.filter_cards(query, &f, 50);
                    assert!(total >= 8);
                    for w in results.windows(2) {
                        let ord = compare_sortable_cards(
                            &sortable_of(&idx, w[0]),
                            &sortable_of(&idx, w[1]),
                            field,
                            dir,
                        );
                        assert_ne!(
                            ord,
                            Ordering::Greater,
                            "Strict sort inversion for ({field:?}, {dir:?}, q={query:?}): {} before {}",
                            w[0].name,
                            w[1].name
                        );
                    }
                    // Also check `limit < total` prefix parity for non-Popularity sort
                    let (_, top3) = idx.filter_cards(query, &f, 3);
                    assert_eq!(
                        top3.iter().map(|c| c.id).collect::<Vec<_>>(),
                        results[..3].iter().map(|c| c.id).collect::<Vec<_>>()
                    );
                }
            }
        }

        // Verify unindexed custom card fallback in CardIndex::match_card_tier
        assert_eq!(
            idx.match_card_tier(99999999, "Custom Rainbow Dragon", &pq_rainbow),
            Some(MatchTier::ExactTokens)
        );
    }

    #[test]
    fn filter_cards_full_corpus_popularity_search_ranks_and_monotonicity() {
        use std::cmp::Ordering;
        use std::sync::OnceLock;
        use ygo_psct_core::db::CardIndex;
        use ygo_psct_core::fuzzy::{MatchTier, PreparedQuery};
        use ygo_psct_core::query::{
            compare_sortable_cards, CardSearchFilter, CardSortField, CorpusCategoryFilter,
            SortDirection, SortableCard,
        };
        use ygo_psct_core::types::CardData;

        static FULL_WITH_POP: OnceLock<Option<CardIndex>> = OnceLock::new();
        let Some(idx) = FULL_WITH_POP
            .get_or_init(|| {
                let base = CardIndex::try_cached_full_corpus_index()?;
                let pop_path = CardIndex::workspace_root().join("web/public/data/popularity.bin");
                let pop_bytes = std::fs::read(&pop_path).ok()?;
                let mut cloned = base.clone();
                cloned.apply_popularity_sidecar_bytes(&pop_bytes).ok()?;
                Some(cloned)
            })
            .as_ref()
        else {
            return;
        };

        fn sortable_of<'a>(idx: &CardIndex, c: &'a CardData) -> SortableCard<'a> {
            let (popularity_score, centrality_score, release_date, name_rank) =
                idx.card_sort_metrics_with_rank(c.id);
            SortableCard {
                id: c.id,
                name: &c.name,
                name_rank,
                card_type: c.card_type,
                atk: c.atk,
                def: c.def,
                level: c.level_or_rank(),
                scale: if c.card_type.is_pendulum() {
                    Some(c.left_scale())
                } else {
                    None
                },
                release_date,
                popularity_score,
                centrality_score,
            }
        }

        let default_filter = CardSearchFilter::default();

        // Deterministic exact-name / unique-fuzzy top-1 expectations (immune to live popularity shifts)
        let deterministic_top1 = [
            ("Dark Magician", "Dark Magician"),
            ("Rainbow Bridge", "Rainbow Bridge"),
            ("barone de fluer", "Baronne de Fleur"),
        ];
        for &(query, expected_name) in &deterministic_top1 {
            let (total, top) = idx.filter_cards(query, &default_filter, 5);
            assert!(total > 0, "query '{query}' returned 0 results");
            assert_eq!(
                top[0].name,
                expected_name,
                "query '{query}' expected #1 '{expected_name}', got '{}' (top 5: {:?})",
                top[0].name,
                top.iter().map(|c| c.name.as_str()).collect::<Vec<_>>()
            );
        }

        // Live-popularity tie-break queries: top[0] must strictly win (MatchTier, Popularity Desc)
        // across all matches, and each iconic card must appear in the live corpus match set.
        let popularity_ranked_queries = [
            ("Rainbow", "Rainbow Bridge Bifrost"),
            ("Ash", "Ash Blossom & Joyous Spring"),
            ("Pot", "Pot of Prosperity"),
            ("Mulcharmy", "Mulcharmy Fuwalos"),
            ("Dominus", "Dominus Impulse"),
            ("sp", "S:P Little Knight"),
            ("dmg", "Dark Magician Girl"),
        ];
        for &(query, expected_member) in &popularity_ranked_queries {
            let (total, all_hits) = idx.filter_cards(query, &default_filter, 500);
            assert!(total > 0, "query '{query}' returned 0 results");
            assert!(
                all_hits.iter().any(|c| c.name == expected_member),
                "query '{query}' missing iconic match '{expected_member}' in top {}",
                all_hits.len()
            );
            let pq = PreparedQuery::new(query);
            let best_tier = idx
                .match_card_tier(all_hits[0].id, &all_hits[0].name, &pq)
                .expect("top[0] must have a MatchTier");
            let best_sortable = sortable_of(idx, all_hits[0]);
            for other in all_hits.iter().skip(1) {
                let other_tier = idx
                    .match_card_tier(other.id, &other.name, &pq)
                    .expect("hit must have a MatchTier");
                assert!(
                    best_tier <= other_tier,
                    "query '{query}': top[0] '{}' ({best_tier:?}) ranked ahead of better tier '{}' ({other_tier:?})",
                    all_hits[0].name,
                    other.name
                );
                if best_tier == other_tier {
                    assert_ne!(
                        compare_sortable_cards(
                            &best_sortable,
                            &sortable_of(idx, other),
                            CardSortField::Popularity,
                            SortDirection::Desc,
                        ),
                        Ordering::Greater,
                        "query '{query}': top[0] '{}' lost Popularity tie-break to '{}' in {best_tier:?}",
                        all_hits[0].name,
                        other.name
                    );
                }
            }
        }

        // "Rainbow Bridge" -> #1 Rainbow Bridge (ExactName), #2 is highest-popularity ExactTokens card
        let (_, rb) = idx.filter_cards("Rainbow Bridge", &default_filter, 20);
        assert_eq!(rb[0].name, "Rainbow Bridge");
        assert!(rb.len() >= 2);
        let pq_rb = PreparedQuery::new("Rainbow Bridge");
        assert_eq!(
            idx.match_card_tier(rb[0].id, &rb[0].name, &pq_rb),
            Some(MatchTier::ExactName)
        );
        assert_eq!(
            idx.match_card_tier(rb[1].id, &rb[1].name, &pq_rb),
            Some(MatchTier::ExactTokens)
        );
        assert!(
            rb.iter().any(|c| c.name == "Rainbow Bridge Bifrost"),
            "Rainbow Bridge Bifrost must appear in 'Rainbow Bridge' results"
        );

        // Spell-scoped "Rainbow" returns only Spells and preserves (MatchTier, Popularity Desc)
        let spell_filter = CardSearchFilter {
            category: CorpusCategoryFilter::Spell,
            ..Default::default()
        };
        let (rb_spell_total, rb_spell) = idx.filter_cards("Rainbow", &spell_filter, 200);
        assert!(rb_spell_total > 0);
        assert!(rb_spell.iter().all(|c| c.card_type.is_spell()));
        assert!(rb_spell.iter().any(|c| c.name == "Rainbow Bridge Bifrost"));
        let pq_rainbow_spell = PreparedQuery::new("Rainbow");
        for w in rb_spell.windows(2) {
            let ta = idx
                .match_card_tier(w[0].id, &w[0].name, &pq_rainbow_spell)
                .unwrap();
            let tb = idx
                .match_card_tier(w[1].id, &w[1].name, &pq_rainbow_spell)
                .unwrap();
            assert!(ta <= tb);
            if ta == tb {
                assert_ne!(
                    compare_sortable_cards(
                        &sortable_of(idx, w[0]),
                        &sortable_of(idx, w[1]),
                        CardSortField::Popularity,
                        SortDirection::Desc,
                    ),
                    Ordering::Greater
                );
            }
        }

        // Default, explicit Popularity, and post-reset_facets() produce identical results on "Rainbow"
        let mut explicit_pop = CardSearchFilter::default();
        explicit_pop.set_sort_field(CardSortField::Popularity);
        let mut post_reset = CardSearchFilter::default();
        post_reset.set_sort_field(CardSortField::Atk);
        post_reset.reset_facets();

        let (t_def, r_def) = idx.filter_cards("Rainbow", &default_filter, 500);
        let (t_exp, r_exp) = idx.filter_cards("Rainbow", &explicit_pop, 500);
        let (t_rst, r_rst) = idx.filter_cards("Rainbow", &post_reset, 500);
        assert_eq!(t_def, t_exp);
        assert_eq!(t_def, t_rst);
        let ids_def: Vec<u32> = r_def.iter().map(|c| c.id).collect();
        assert_eq!(ids_def, r_exp.iter().map(|c| c.id).collect::<Vec<_>>());
        assert_eq!(ids_def, r_rst.iter().map(|c| c.id).collect::<Vec<_>>());

        // Zero MatchTier regressions and zero within-tier Popularity inversions across ALL "Rainbow" matches
        let pq_rainbow = PreparedQuery::new("Rainbow");
        for w in r_def.windows(2) {
            let ta = idx
                .match_card_tier(w[0].id, &w[0].name, &pq_rainbow)
                .unwrap();
            let tb = idx
                .match_card_tier(w[1].id, &w[1].name, &pq_rainbow)
                .unwrap();
            assert!(ta <= tb);
            if ta == tb {
                assert_ne!(
                    compare_sortable_cards(
                        &sortable_of(idx, w[0]),
                        &sortable_of(idx, w[1]),
                        CardSortField::Popularity,
                        SortDirection::Desc,
                    ),
                    Ordering::Greater
                );
            }
        }

        // All 7 non-Popularity sort fields x 2 directions have 0 adjacent inversions on "Rainbow"
        for field in [
            CardSortField::ReleaseDate,
            CardSortField::Name,
            CardSortField::Atk,
            CardSortField::Def,
            CardSortField::LevelRankLink,
            CardSortField::Scale,
            CardSortField::Centrality,
        ] {
            for dir in [SortDirection::Desc, SortDirection::Asc] {
                let f = CardSearchFilter {
                    sort_by: Some(field),
                    sort_dir: Some(dir),
                    ..Default::default()
                };
                let (_, res) = idx.filter_cards("Rainbow", &f, 500);
                for w in res.windows(2) {
                    assert_ne!(
                        compare_sortable_cards(
                            &sortable_of(idx, w[0]),
                            &sortable_of(idx, w[1]),
                            field,
                            dir
                        ),
                        Ordering::Greater,
                        "Live-corpus inversion for ({field:?}, {dir:?}): {} before {}",
                        w[0].name,
                        w[1].name
                    );
                }
            }
        }
    }

    #[test]
    fn main_deck_vs_extra_deck_query_primitives_modifiers_and_master_rule_boundaries() {
        use ygo_psct_core::db::CardIndex;
        use ygo_psct_core::query::{
            extract_queries_from_clause_with_scope_and_role, has_bullet_intro_marker,
            matches_category, select_bullet_intro_sentence, CardCategoryFilter as CCF, CardQuery,
            CardSearchFilter, CorpusCategoryFilter as Corp, DeckZoneScope as DZS,
        };
        use ygo_psct_core::splitter::split_card_text;
        use ygo_psct_core::types::{Attribute, Block, CardType};
        let m = CardType::MONSTER;
        let e = CardType::EFFECT;

        for (ct, md_m, ed_m, md_c) in [
            (m | CardType::NORMAL, true, false, true),
            (m | e, true, false, true),
            (m | CardType::RITUAL | e, true, false, true),
            (m | e | CardType::PENDULUM, true, false, true),
            (
                m | CardType::SYNCHRO | e | CardType::PENDULUM,
                false,
                true,
                false,
            ),
            (m | CardType::FUSION | e, false, true, false),
            (m | CardType::XYZ | e, false, true, false),
            (m | CardType::LINK | e, false, true, false),
            (CardType::SPELL, false, false, true),
            (CardType::TRAP, false, false, true),
        ] {
            assert_eq!(ct.is_main_deck_monster(), md_m);
            assert_eq!(matches_category(ct, CCF::MainDeckMonster), md_m);
            assert_eq!(matches_category(ct, CCF::ExtraDeckMonster), ed_m);
            assert_eq!(matches_category(ct, CCF::MainDeckCard), md_c);
        }

        let index = CardIndex::cached_corpus_index();
        let extract = |cl: &str, pre: bool| {
            extract_queries_from_clause_with_scope_and_role(cl, "", pre, index)
        };
        fn has_cat(q: &CardQuery, target: CCF) -> bool {
            match q {
                CardQuery::Category(cat) => *cat == target,
                CardQuery::And(v) | CardQuery::Or(v) => v.iter().any(|c| has_cat(c, target)),
                CardQuery::Except(base, _) => has_cat(base, target),
                _ => false,
            }
        }

        assert!(extract("excavate the top 5 cards of your Main Deck", false).is_empty());

        for (cl, pre, exp_sc, req_c, forb_c) in [
            ("Special Summon 1 Extra Deck monster from your GY", false, DZS::FaceDownExtraDeckOnly, Some(CCF::ExtraDeckMonster), None),
            ("Add 1 of your Main Deck monsters from your GY to your hand", false, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("Destroy 1 non-Extra Deck monster on the field", false, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("You can return 1 Dragon monster you control to the hand", true, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("You can shuffle 1 Dragon monster from your GY into the Deck", true, DZS::Any, Some(CCF::Monster), Some(CCF::MainDeckMonster)),
            ("You can shuffle 1 Dragon monster from your GY into the Main Deck", true, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("Must be Special Summoned (from your hand) by shuffling 3 of your banished Insect monsters into the Main Deck", false, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("Place 1 of your \"Dark Magician\" cards that is banished or in your GY on the bottom of your Main Deck", false, DZS::MainDeckOnly, Some(CCF::MainDeckCard), None),
            ("shuffle 1 face-up Spellcaster Pendulum Monster from your Extra Deck into your Main Deck", false, DZS::FaceUpExtraDeckOnly, Some(CCF::MainDeckMonster), Some(CCF::ExtraDeckMonster)),
            ("place 1 banished \"Dark Magician\" monster on the bottom of your Deck", false, DZS::Any, Some(CCF::Monster), Some(CCF::MainDeckMonster)),
            ("place 1 of your banished Dragon monsters on the bottom of the Deck", false, DZS::Any, Some(CCF::Monster), Some(CCF::MainDeckMonster)),
            ("place 1 Dragon monster in your Extra Deck on top of your Deck", false, DZS::ExtraDeckOnly, Some(CCF::ExtraDeckMonster), Some(CCF::MainDeckMonster)),
            ("You can target 1 other Cyberse monster you control that began the Duel in the Main Deck", true, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("You can target 1 monster you control that began the Duel in the Extra Deck", true, DZS::FaceDownExtraDeckOnly, Some(CCF::ExtraDeckMonster), None),
            ("return 1 Dragon monster on the field to the hand", false, DZS::Any, Some(CCF::Monster), Some(CCF::MainDeckMonster)),
            ("Add 1 Pendulum Monster from your Extra Deck to your hand", false, DZS::ExtraDeckOnly, Some(CCF::PendulumMonster), Some(CCF::ExtraDeckMonster)),
            ("Special Summon 1 Pendulum Monster from the face-down Extra Deck", false, DZS::FaceDownExtraDeckOnly, Some(CCF::ExtraDeckMonster), None),
            ("Discard 1 Level 8 monster", true, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("When your opponent Normal or Tribute Summons a Level 4 monster", false, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("When a \"Dark Magician\" monster is Tribute Summoned face-up by Tributing this card", false, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("Return 1 face-up Tribute Summoned \"Dark Magician\" monster you control to the Deck", false, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("When a Level 4 monster is Normal Summoned or Special Summoned", false, DZS::Any, Some(CCF::Monster), Some(CCF::MainDeckMonster)),
            ("When a Level 4 monster is Normal Summoned or Flip Summoned", false, DZS::Any, Some(CCF::Monster), Some(CCF::MainDeckMonster)),
            ("3 Level 10 monsters that cannot be Normal Summoned/Set", false, DZS::Any, Some(CCF::Monster), Some(CCF::MainDeckMonster)),
            ("when your \"Dark Magician\" monster Special Summoned from the Extra Deck inflicts battle damage", false, DZS::ExtraDeckOnly, Some(CCF::ExtraDeckMonster), None),
            ("When you Flip Summon a Level 4 monster", false, DZS::Any, Some(CCF::Monster), Some(CCF::MainDeckMonster)),
            ("When your opponent Special or Normal Summons a \"Dark Magician\" monster", false, DZS::Any, Some(CCF::Monster), Some(CCF::MainDeckMonster)),
            ("Special Summon 1 \"Dark Magician\" monster from your hand, except \"Dark Magician\", ignoring its Summoning conditions, or, if your opponent controls a monster, you can Special Summon from your GY instead", false, DZS::Any, Some(CCF::Monster), Some(CCF::MainDeckMonster)),
            ("Place 1 \"Dark Magician\" Pendulum Monster from your Deck in your Pendulum Zone", false, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("Special Summon 1 excavated Level 4 or lower non-Tuner Rock monster", false, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("When you draw a Fairy monster(s) (except during the Damage Step)", false, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("if you discarded a \"Dark Magician\" card, you can choose 1 opponent's unused Monster Zone", false, DZS::MainDeckOnly, Some(CCF::MainDeckCard), None),
            ("You can return this card equipped to a \"Dark Magician\" monster to your hand", true, DZS::Any, Some(CCF::Monster), Some(CCF::MainDeckMonster)),
            ("Special Summon 1 non-\"Dark Magician\" Spellcaster monster from your Deck", false, DZS::MainDeckOnly, Some(CCF::MainDeckMonster), None),
            ("If a \"Dark Magician\" monster is sent from your hand, field, or GY to the GY", false, DZS::Any, Some(CCF::Monster), Some(CCF::MainDeckMonster)),
            ("If a \"Dark Magician\" monster is sent from your Extra Deck, field, or GY to the GY", false, DZS::Any, Some(CCF::Monster), Some(CCF::ExtraDeckMonster)),
        ] {
            let hit = extract(cl, pre)
                .into_iter()
                .find(|(_, q, _, _)| !matches!(q, CardQuery::NamedCard(_)))
                .unwrap_or_else(|| panic!("no query extracted for: {cl}"));
            assert_eq!(hit.3, exp_sc, "{cl}");
            assert!(
                req_c.is_none_or(|rc| has_cat(&hit.1, rc))
                    && forb_c.is_none_or(|fc| !has_cat(&hit.1, fc)),
                "{cl}: {hit:?}"
            );
        }

        let bashilisk_like = extract(
            "shuffle 1 face-up Spellcaster Pendulum Monster from your Extra Deck into your Main Deck",
            false,
        );
        assert!(bashilisk_like.iter().any(|(_, q, _, _)| {
            has_cat(q, CCF::PendulumMonster) && has_cat(q, CCF::MainDeckMonster)
        }));

        for (prefix, cl, target_lbl, exp_sc, req_c) in [
            (
                "You can return 1 \"Dark Magician\" monster you control to the hand; ",
                "its Level becomes the Level of that \"Dark Magician\" monster",
                "\"Dark Magician\" monster",
                DZS::MainDeckOnly,
                Some(CCF::MainDeckMonster),
            ),
            (
                "When a \"Dark Magician\" monster is destroyed: ",
                "Special Summon 1 \"Dark Magician\" monster from your Deck with a Level less than or equal to that \"Dark Magician\" monster in the GY",
                "\"Dark Magician\" monster",
                DZS::Any,
                Some(CCF::Monster),
            ),
            (
                "Excavate the top 5 cards of your Deck, then ",
                "Special Summon 1 \"Dark Magician\" monster among them",
                "\"Dark Magician\" monster",
                DZS::MainDeckOnly,
                Some(CCF::MainDeckMonster),
            ),
            (
                "Target 1 monster; ",
                "place it on top of the Deck, and if it is a \"Dark Magician\" monster, draw 1 card",
                "\"Dark Magician\" monster",
                DZS::Any,
                Some(CCF::Monster),
            ),
            (
                "Place 1 card on top of the Deck, and ",
                "if it is a \"Dark Magician\" monster, draw 1 card",
                "\"Dark Magician\" monster",
                DZS::Any,
                Some(CCF::Monster),
            ),
            (
                "Target 2 cards on the field; place them on the bottom of your Deck, and ",
                "if a \"Dark Magician\" monster is among them, draw 1 card",
                "\"Dark Magician\" monster",
                DZS::Any,
                Some(CCF::Monster),
            ),
            (
                "",
                "Target 1 Special Summoned \"Blue-Eyes\" monster or 1 Tribute Summoned \"Dark Magician\" monster you control",
                "\"Blue-Eyes\" monster",
                DZS::Any,
                Some(CCF::Monster),
            ),
            (
                "",
                "Target 1 Special Summoned \"Blue-Eyes\" monster or 1 Tribute Summoned \"Dark Magician\" monster you control",
                "\"Dark Magician\" monster",
                DZS::MainDeckOnly,
                Some(CCF::MainDeckMonster),
            ),
            (
                "",
                "Target 1 Tribute Summoned \"Dark Magician\" monster and 1 \"Blue-Eyes\" monster you control",
                "\"Blue-Eyes\" monster",
                DZS::Any,
                Some(CCF::Monster),
            ),
            (
                "",
                "If a \"Blue-Eyes\" monster or a \"Dark Magician\" monster is Tribute Summoned",
                "\"Blue-Eyes\" monster",
                DZS::MainDeckOnly,
                Some(CCF::MainDeckMonster),
            ),
            (
                "",
                "If a Special Summoned \"Blue-Eyes\" monster or a \"Dark Magician\" monster is Tribute Summoned",
                "\"Blue-Eyes\" monster",
                DZS::Any,
                Some(CCF::Monster),
            ),
            (
                "Reveal 1 card in your Extra Deck, and ",
                "if you revealed a \"HERO\" monster, draw 1 card",
                "\"HERO\" monster",
                DZS::ExtraDeckOnly,
                Some(CCF::ExtraDeckMonster),
            ),
            (
                "Reveal 1 \"HERO\" monster in your Extra Deck, then ",
                "send that revealed \"HERO\" monster to the GY",
                "\"HERO\" monster",
                DZS::ExtraDeckOnly,
                Some(CCF::ExtraDeckMonster),
            ),
            (
                "Reveal 1 \"Blue-Eyes\" monster in your hand, then ",
                "Special Summon that revealed \"Blue-Eyes\" monster",
                "\"Blue-Eyes\" monster",
                DZS::MainDeckOnly,
                Some(CCF::MainDeckMonster),
            ),
        ] {
            let qs = extract_queries_from_clause_with_scope_and_role(cl, prefix, false, index);
            assert!(
                qs.iter().any(|(lbl, q, _, sc)| {
                    lbl == target_lbl && *sc == exp_sc && req_c.is_none_or(|rc| has_cat(q, rc))
                }),
                "{prefix} | {cl} -> {qs:?}"
            );
        }

        let non_dm = extract(
            "Special Summon 1 non-\"Dark Magician\" Spellcaster monster from your Deck",
            false,
        );
        assert_eq!(non_dm.len(), 1);
        assert_eq!(non_dm[0].0, "non-\"Dark Magician\" Spellcaster monster");
        let dm_arch_q = CardQuery::Archetype {
            name: "Dark Magician".to_string(),
            setcode: index.lookup_archetype_setcode("Dark Magician"),
        };
        let non_dm_hits = index.evaluate_query(&non_dm[0].1);
        assert!(
            non_dm_hits.iter().any(|c| c.id == 7084129)
                && non_dm_hits.iter().all(|c| {
                    c.card_type.is_main_deck_monster()
                        && c.race == Race::SPELLCASTER
                        && !dm_arch_q.matches(c, index)
                })
        );
        assert!(
            extract(
                "if you sent a non-\"Dark Magician\" monster to the GY",
                false
            )
            .is_empty()
                && !ygo_psct_core::query::query_has_specific_anchor(&CardQuery::Except(
                    Box::new(CardQuery::Category(CCF::Monster)),
                    Box::new(dm_arch_q),
                ))
        );

        let repl_instead = extract(
            "Add 1 \"Dark Magician\" monster from your Deck to your hand, or if you control a Synchro Monster, you can add 1 Spellcaster monster instead",
            false,
        );
        let repl_sc = repl_instead
            .iter()
            .find(|(lbl, _, _, _)| lbl == "Spellcaster monster")
            .unwrap();
        assert!(repl_sc.3 == DZS::MainDeckOnly && has_cat(&repl_sc.1, CCF::MainDeckMonster));

        assert!(!has_bullet_intro_marker(
            "You can only use each of the following effects of \"Test\" once per turn."
        ));
        assert!(has_bullet_intro_marker(
            "If this card is Special Summoned: You can activate 1 of these effects;"
        ));
        let hopt_plus_these = "You can only use each of the following effects of \"Test\" once per turn. If this card is destroyed: For each card in a Field Zone, you can apply 1 of these effects. (If both, apply them in sequence.)\n● Destroy 1 card on the field.\n● Draw 1 card.";
        let (_, blocks) = split_card_text(hopt_plus_these, Some(m | e));
        let (sentences, bullets) = blocks
            .iter()
            .find_map(|b| match b {
                Block::NumberedEffect {
                    sentences, bullets, ..
                } if !bullets.is_empty() => Some((sentences, bullets)),
                _ => None,
            })
            .expect("expected NumberedEffect block with bullets");
        assert_eq!(
            select_bullet_intro_sentence(
                hopt_plus_these,
                sentences,
                bullets.first().map(|b| b.span.start),
            ),
            "If this card is destroyed: For each card in a Field Zone, you can apply 1 of these effects."
        );

        assert_eq!(
            (Corp::MainDeckMonster.code(), Corp::MainDeckMonster.label()),
            ("MAINDECK", "Main Deck")
        );
        let mut f = CardSearchFilter::default();
        f.set_level_rank_link(Some(0));
        f.toggle_card_type(CardType::XYZ);
        f.sanitize_for_category(Corp::MainDeckMonster);
        assert!(
            f.category == Corp::MainDeckMonster
                && f.card_type_mask.is_empty()
                && f.level_rank_link.is_none()
                && f.level_rank_link_bounds() == (1, 12)
                && f.level_rank_link_label() == "Level:"
                && f.visible_monster_frame_options() == CardSearchFilter::MAIN_DECK_FRAME_OPTIONS
        );
        f.toggle_attribute(Attribute::DARK);
        f.set_frame(Some(CardType::FUSION));
        assert!(
            f.category == Corp::Monster
                && f.card_type_mask == CardType::FUSION
                && f.attribute_mask == Attribute::DARK
        );
    }
}

pub fn verify_representative_deck_zone_and_non_archetype_cards(
    index: &ygo_psct_core::db::CardIndex,
) {
    use ygo_psct_core::query::{
        extract_queries_from_clause_with_scope_and_role, select_bullet_intro_sentence,
        CardCategoryFilter as CCF, CardQuery,
    };
    use ygo_psct_core::splitter::split_card_text;
    use ygo_psct_core::types::{Block, CardData};

    fn query_any_cat(q: &CardQuery, pred: impl Fn(CCF) -> bool + Copy) -> bool {
        match q {
            CardQuery::Category(cat) => pred(*cat),
            CardQuery::And(v) | CardQuery::Or(v) => v.iter().any(|c| query_any_cat(c, pred)),
            CardQuery::Except(base, _) => query_any_cat(base, pred),
            _ => false,
        }
    }
    let has_c = |q: &CardQuery, t: CCF| query_any_cat(q, |c| c == t);

    let card_qs = |cid: u32| -> Vec<CardQuery> {
        let card = index.get_card(cid).unwrap();
        let doc = ygo_psct_core::compile_card(card, Some(index));
        doc.all_blocks()
            .flat_map(|b| match b {
                Block::SummonCondition { span, .. } | Block::InherentSummon { span, .. } => {
                    let mut qs = Vec::new();
                    let bs = span.slice(&card.desc);
                    ygo_psct_core::query::for_each_quote_aware_sentence_segment(
                        bs,
                        |s_start, s_end, _| {
                            qs.extend(
                                extract_queries_from_clause_with_scope_and_role(
                                    bs[s_start..s_end].trim(),
                                    "",
                                    false,
                                    index,
                                )
                                .into_iter()
                                .map(|(_, q, _, _)| q),
                            );
                            false
                        },
                    );
                    qs
                }
                _ => b
                    .all_sentences()
                    .flat_map(|s| s.all_queries().into_iter().cloned())
                    .collect(),
            })
            .collect()
    };

    let is_ed = |c: &&CardData| c.card_type.is_extra_deck();
    for cid in [26202165u32, 2295440, 32807846, 23076639, 58143852, 93437091] {
        let qs: Vec<_> = card_qs(cid)
            .into_iter()
            .filter(|q| !matches!(q, CardQuery::NamedCard(_)))
            .collect();
        assert!(!qs.is_empty(), "{cid}");
        for q in &qs {
            let hits = index.evaluate_query(q);
            assert!(
                !hits.is_empty() && hits.iter().all(|c| !is_ed(c)),
                "{cid}: {q:?}"
            );
        }
    }

    // Minerva, the Athenian Lightsworn (18843291): Deck mill scopes to MainDeckMonster while GY banish stays open
    let minerva_qs = card_qs(18843291);
    assert!(
        minerva_qs
            .iter()
            .any(|q| has_c(q, CCF::MainDeckMonster)
                && index.evaluate_query(q).iter().all(|c| !is_ed(c)))
            && minerva_qs
                .iter()
                .any(|q| has_c(q, CCF::Monster) && index.evaluate_query(q).iter().any(is_ed))
    );

    // Granguignol (24915933): multi-NP Deck ("Dogmatika") + Extra Deck ("Despia") in one sub-clause
    let gran_qs = card_qs(24915933);
    assert!(
        gran_qs
            .iter()
            .any(|q| has_c(q, CCF::MainDeckMonster)
                && index.evaluate_query(q).iter().all(|c| !is_ed(c)))
            && gran_qs
                .iter()
                .any(|q| has_c(q, CCF::ExtraDeckMonster)
                    && index.evaluate_query(q).iter().all(is_ed))
    );

    // non-"Archetype" requirement extraction (Farewelcome Labrynth, Labrynth Set-Up, Magistus Theurgy)
    for (cid, excluded_arch, expect_ed) in [
        (32785578u32, "Labrynth", false),
        (69895264u32, "Labrynth", false),
        (7548747u32, "Magistus", true),
    ] {
        let ex_q = card_qs(cid)
            .into_iter()
            .find(|q| {
                matches!(
                    q,
                    CardQuery::Except(_, ex) if matches!(ex.as_ref(), CardQuery::Archetype { .. })
                )
            })
            .unwrap_or_else(|| panic!("{cid} missing non-\"{excluded_arch}\" CardQuery::Except"));
        let excl_arch_q = CardQuery::Archetype {
            name: excluded_arch.to_string(),
            setcode: index.lookup_archetype_setcode(excluded_arch),
        };
        let hits = index.evaluate_query(&ex_q);
        assert!(
            !hits.is_empty()
                && hits.iter().all(|c| {
                    c.card_type.is_extra_deck() == expect_ed && !excl_arch_q.matches(c, index)
                }),
            "{cid}: {ex_q:?}"
        );
    }

    let sentinel_hits = index.evaluate_query(
        card_qs(39015)
            .iter()
            .find(|q| matches!(q, CardQuery::Except(..) | CardQuery::And(..)))
            .unwrap(),
    );
    assert!(!sentinel_hits.is_empty() && sentinel_hits.iter().all(|c| !is_ed(c)));
    for cid in [87871125u32, 4206964, 91098230] {
        assert!(card_qs(cid)
            .iter()
            .all(|q| !has_c(q, CCF::MainDeckMonster) && !has_c(q, CCF::MainDeckCard)));
    }

    let magnum_mq = ygo_psct_core::compile_card(index.get_card(43227).unwrap(), Some(index))
        .all_blocks()
        .find_map(|b| match b {
            Block::MaterialLine { query: Some(q), .. } => Some(q.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        magnum_mq,
        CardQuery::Or(vec![
            CardQuery::Category(CCF::ExtraDeckMonster),
            CardQuery::Category(CCF::MainDeckMonster),
        ])
    );

    for cid in [16893370u32, 17209452, 49451215, 897409] {
        let card = index.get_card(cid).unwrap();
        let (_, blocks) = split_card_text(&card.desc, Some(card.card_type));
        assert!(
            blocks.iter().any(|b| matches!(
                b,
                Block::NumberedEffect { sentences, bullets, .. }
                    if !bullets.is_empty()
                        && !select_bullet_intro_sentence(
                            &card.desc,
                            sentences,
                            bullets.first().map(|mb| mb.span.start),
                        )
                        .is_empty()
            )),
            "{cid} expected non-empty bullet intro"
        );
    }

    for (cat, scope) in [
        (
            CCF::LinkMonster,
            ygo_psct_core::query::DeckZoneScope::MainDeckOnly,
        ),
        (
            CCF::RitualMonster,
            ygo_psct_core::query::DeckZoneScope::ExtraDeckOnly,
        ),
        (
            CCF::RitualMonster,
            ygo_psct_core::query::DeckZoneScope::FaceDownExtraDeckOnly,
        ),
    ] {
        let q = ygo_psct_core::query::apply_zone_scope_to_query(
            CardQuery::Category(cat),
            scope,
            Some(index),
        );
        assert!(
            index.evaluate_query(&q).is_empty(),
            "{cat:?} + {scope:?}: {q:?}"
        );
    }
}

pub mod workstream_ast_and_cluster_tests {
    use ygo_psct_core::board_aura::extract_board_aura_state;
    use ygo_psct_core::compile_card_text;
    use ygo_psct_core::db::CardIndex;
    use ygo_psct_core::ner::{
        annotate_step_subject_leaves, is_bare_extra_deck_monster_category_query,
    };
    use ygo_psct_core::query::{CardCategoryFilter, CardQuery};
    use ygo_psct_core::types::{Block, CardType, EntitySpan, ParsedSentence};
    use ygo_psct_core::visualizer::{
        ActionKind, CountSpec, DuelZone, MoveReason, StepTiming, SubActionDetail,
    };

    fn collect_sentences(doc: &ygo_psct_core::types::CardDocument) -> Vec<&ParsedSentence> {
        doc.all_blocks().flat_map(|b| b.all_sentences()).collect()
    }

    fn collect_owned_steps(
        doc: &ygo_psct_core::types::CardDocument,
    ) -> Vec<ygo_psct_core::visualizer::VisualStep> {
        doc.all_visual_steps().into_iter().cloned().collect()
    }

    #[test]
    fn ws1_cost_self_in_hand_and_banish_self_from_gy_ast_invariants() {
        // 1. S-Force Nightcatcher: "banish this card you control and 1 \"S-Force\" card in your hand"
        //    Self is explicitly "you control" (field), NOT in hand!
        let nightcatcher = compile_card_text(
            "2 monsters, including an \"S-Force\" monster\nIf this card is Special Summoned: You can add 1 \"S-Force\" Spell/Trap from your Deck to your hand. (Quick Effect): You can banish this card you control and 1 \"S-Force\" card in your hand; Special Summon 1 \"S-Force\" monster from your Deck/Extra Deck, except \"S-Force Nightcatcher\".",
            Some(CardType::MONSTER | CardType::LINK | CardType::EFFECT),
            None,
        );
        let nc_sents = collect_sentences(&nightcatcher);
        let nc_qe = nc_sents
            .iter()
            .find(|s| s.cost_or_target.is_some())
            .expect("S-Force Nightcatcher Quick Effect sentence");
        let nc_cost = nc_qe.cost_or_target.as_ref().unwrap();
        assert!(
            !nc_cost.activates_from_hand_self,
            "S-Force Nightcatcher must NOT treat 'this card you control' as in hand"
        );
        assert!(!nc_cost.banishes_self_from_gy);

        // 2. Imsety, Glory of Horus: "send 2 cards from your hand to the GY, including this card"
        let imsety = compile_card_text(
            "If you control \"King's Sarcophagus\", you can Special Summon this card (from your GY). You can send 2 cards from your hand to the GY, including this card; add 1 \"King's Sarcophagus\" from your Deck to your hand, then you can draw 1 card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let imsety_cost = collect_sentences(&imsety)
            .into_iter()
            .find_map(|s| s.cost_or_target.as_ref())
            .expect("Imsety cost clause");
        assert!(
            imsety_cost.activates_from_hand_self,
            "Imsety 'including this card' from hand must set activates_from_hand_self"
        );

        // 3. Clear Phantom: "discard 2 cards, including this card"
        let clear_phantom = compile_card_text(
            "You can discard 2 cards, including this card; add 2 cards from your Deck to your hand, that are \"Clear World\" or Spells/Traps that mention it.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let cp_cost = collect_sentences(&clear_phantom)
            .into_iter()
            .find_map(|s| s.cost_or_target.as_ref())
            .expect("Clear Phantom cost clause");
        assert!(
            cp_cost.activates_from_hand_self,
            "Clear Phantom 'discard 2 cards, including this card' must set activates_from_hand_self"
        );

        // 4. Exclusion boundary: "discard 2 cards, except this card" must NOT mark activates_from_hand_self
        let excl = compile_card_text(
            "You can discard 2 cards, except this card; draw 1 card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let excl_cost = collect_sentences(&excl)
            .into_iter()
            .find_map(|s| s.cost_or_target.as_ref())
            .expect("exclusion cost");
        assert!(
            !excl_cost.activates_from_hand_self,
            "ExclusionExcept 'except this card' must NOT set activates_from_hand_self"
        );

        // 5. Grid Sweeper & Sunseed Twin: "banish this card in your GY and 1 Link Monster you control"
        for desc in [
            "You can banish this card in your GY and 1 Link Monster you control; destroy 1 card your opponent controls.",
            "If this card is Normal or Special Summoned while you control a \"Sunavalon\" Link Monster: You can target 1 Level 4 or lower Plant Normal Monster in your GY; Special Summon it. You can banish this card in your GY and 1 Link Monster you control; draw 1 card.",
        ] {
            let doc = compile_card_text(desc, Some(CardType::MONSTER | CardType::EFFECT), None);
            let banish_cost = collect_sentences(&doc)
                .into_iter()
                .filter_map(|s| s.cost_or_target.as_ref())
                .find(|c| c.banishes_self_from_gy);
            assert!(
                banish_cost.is_some(),
                "Expected banishes_self_from_gy on: {desc}"
            );
        }

        // 6. Coordinated distinct NPs false-positive guard:
        //    "banish this card from your field and 1 monster from your GY" -> NOT self from GY!
        let field_and_gy = compile_card_text(
            "You can banish this card from your field and 1 monster from your GY; draw 1 card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let fg_cost = collect_sentences(&field_and_gy)
            .into_iter()
            .find_map(|s| s.cost_or_target.as_ref())
            .expect("field + GY cost");
        assert!(
            !fg_cost.banishes_self_from_gy,
            "Coordinated GY monster must NOT bleed into banishes_self_from_gy"
        );
        assert!(!fg_cost.activates_from_hand_self);

        // 7. Comma-separated multi-zone list on self:
        //    "banish this card from your field, hand, or GY" -> BOTH hand AND GY!
        let multi_zone = compile_card_text(
            "You can banish this card from your field, hand, or GY; draw 1 card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let mz_cost = collect_sentences(&multi_zone)
            .into_iter()
            .find_map(|s| s.cost_or_target.as_ref())
            .expect("multi-zone cost");
        assert!(
            mz_cost.activates_from_hand_self && mz_cost.banishes_self_from_gy,
            "Comma-separated multi-zone cost must set both hand and GY self flags"
        );
    }

    #[test]
    fn ws1_field_spell_zone_self_conditions_pendulum_discard_and_extra_material_restriction() {
        // 3. targets_field_spell_zone:
        //    - Iron Hans inline condition ("if \"Golden Castle of Stromberg\" is not in a Field Zone") must NOT set targets_field_spell_zone.
        let iron_hans = compile_card_text(
            "If this card is Summoned: You can Special Summon 1 \"Iron Knight\" from your Deck, also if \"Golden Castle of Stromberg\" is not in a Field Zone when this effect resolves, you cannot Special Summon monsters from the Extra Deck for the rest of this turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let ih_steps = iron_hans.all_visual_steps();
        assert!(
            !ih_steps.is_empty() && ih_steps.iter().all(|s| !s.targets_field_spell_zone),
            "Iron Hans inline Field Zone condition must NOT set targets_field_spell_zone"
        );

        //    - Forest of Lost Flowers Deck/GY search for Field Spell must NOT set targets_field_spell_zone.
        let forest = compile_card_text(
            "Once per turn, during your Main Phase, if the previous effect was activated this turn: You can add 1 Field Spell that mentions \"Adventurer Token\" from your Deck or GY to your hand, except \"Forest of Lost Flowers\".",
            Some(CardType::SPELL | CardType::FIELD),
            None,
        );
        let forest_steps = forest.all_visual_steps();
        assert!(
            !forest_steps.is_empty() && forest_steps.iter().all(|s| !s.targets_field_spell_zone),
            "Forest of Lost Flowers Deck/GY Field Spell search must NOT set targets_field_spell_zone"
        );

        //    - Positive control: operating on Field Spell on the field DOES set targets_field_spell_zone.
        let field_pop = compile_card_text(
            "Target 1 Field Spell on the field; destroy it.",
            Some(CardType::SPELL),
            None,
        );
        assert!(
            field_pop
                .all_visual_steps()
                .iter()
                .any(|s| s.targets_field_spell_zone),
            "Destroying 1 Field Spell on the field must set targets_field_spell_zone"
        );

        // 4. Wind Pegasus @Ignister: "while this card is on the field or in the GY"
        let wind_pegasus = compile_card_text(
            "1 Tuner + 1+ non-Tuner monsters\nDuring your Main Phase: You can destroy Spells/Traps your opponent controls, up to the number of \"@Ignister\" monsters you control. If another card(s) you control is destroyed by battle or an opponent's card effect, while this card is on the field or in the GY: You can banish this card, then target 1 card your opponent controls; shuffle it into the Deck.",
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
            None,
        );
        let wp_sents = collect_sentences(&wind_pegasus);
        let wp_trig = wp_sents
            .iter()
            .find(|s| s.condition.as_ref().is_some_and(|c| c.self_in_gy))
            .expect("Wind Pegasus trigger sentence");
        let wp_cond = wp_trig.condition.as_ref().unwrap();
        assert!(
            wp_cond.self_on_field && wp_cond.self_in_gy,
            "Wind Pegasus 'while this card is on the field or in the GY' must set both self_on_field and self_in_gy"
        );
        let wp_banish_cost = wp_trig
            .cost_or_target
            .as_ref()
            .unwrap()
            .visual_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Banish) && s.targets_self)
            .expect("Wind Pegasus self-banish cost step");
        assert!(
            wp_banish_cost
                .from_zones
                .iter()
                .any(|&z| matches!(z, DuelZone::Field | DuelZone::MonsterZone))
                && wp_banish_cost.from_zones.contains(&DuelZone::GY),
            "Wind Pegasus self-banish cost must source from both Field/MonsterZone and GY, got {:?}",
            wp_banish_cost.from_zones
        );

        // 5a. Pendulum card discarded -> self_discarded=true, self-summon routes from GY (not Extra Deck!),
        //     whereas Pendulum card destroyed -> self_destroyed=true without GY routing.
        let pend_discard = compile_card_text(
            "[ Monster Effect ]\nIf this card is discarded: Special Summon this card.",
            Some(CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT),
            None,
        );
        let pd_cond = collect_sentences(&pend_discard)
            .into_iter()
            .find_map(|s| s.condition.as_ref())
            .expect("Pendulum discard condition");
        assert!(pd_cond.self_discarded);
        let pd_steps = collect_owned_steps(&pend_discard);
        assert!(
            pd_steps.iter().any(|s| {
                s.move_reason == Some(MoveReason::SpecialSummon)
                    && s.targets_self
                    && s.from_zones.contains(&DuelZone::GY)
            }),
            "Discarded Pendulum monster self-summon must source from GY, got {pd_steps:?}"
        );
        let pend_destroy = compile_card_text(
            "[ Monster Effect ]\nIf this card is destroyed: Special Summon this card.",
            Some(CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT),
            None,
        );
        let pdest_steps = collect_owned_steps(&pend_destroy);
        assert!(
            pdest_steps
                .iter()
                .all(|s| !s.from_zones.contains(&DuelZone::GY)),
            "Destroyed Pendulum monster self-summon must NOT source from GY, got {pdest_steps:?}"
        );

        // 5b. Non-self destruction must NOT set self_destroyed
        let non_self_dest = compile_card_text(
            "If a monster in its owner's possession is destroyed by an opponent's card: Draw 1 card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let nsd_cond = collect_sentences(&non_self_dest)
            .into_iter()
            .find_map(|s| s.condition.as_ref())
            .expect("non-self destruction condition");
        assert!(
            !nsd_cond.self_destroyed,
            "Unattached 'a monster in its owner's possession is destroyed' must NOT set self_destroyed"
        );

        // 5c. Conjunctive "destroyed and banished" vs disjunctive "destroyed or banished"
        let conj_dest_ban = compile_card_text(
            "If this card is destroyed and banished: Draw 1 card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let cdb_cond = collect_sentences(&conj_dest_ban)
            .into_iter()
            .find_map(|s| s.condition.as_ref())
            .expect("conjunctive condition");
        assert!(
            !cdb_cond.self_destroyed && cdb_cond.self_in_banished,
            "'destroyed and banished' must set self_in_banished without self_destroyed"
        );

        let disj_dest_ban = compile_card_text(
            "If this card is destroyed or banished: Draw 1 card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let ddb_cond = collect_sentences(&disj_dest_ban)
            .into_iter()
            .find_map(|s| s.condition.as_ref())
            .expect("disjunctive condition");
        assert!(
            ddb_cond.self_destroyed && ddb_cond.self_in_banished,
            "'destroyed or banished' must set both self_destroyed and self_in_banished"
        );

        // 6. Elemental HERO Divine Neos: material-restriction-only SummonCondition despite
        //    "and cannot be Special Summoned by other ways."
        let divine_neos = compile_card_text(
            "Must be Fusion Summoned using any 5 \"Neos\", \"Neo Space\", \"Neo-Spacian\", or \"HERO\" monsters, including at least 1 \"Neos\" or \"Neo Space\" monster, 1 \"Neo-Spacian\" monster, and 1 \"HERO\" monster, and cannot be Special Summoned by other ways. Once per turn: You can banish 1 \"Neos\", \"Neo Space\", \"Neo-Spacian\", or \"HERO\" monster from your GY; this card gains 500 ATK.",
            Some(CardType::MONSTER | CardType::FUSION | CardType::EFFECT),
            None,
        );
        let has_summon_cond_steps = divine_neos.monster_blocks.iter().any(|b| {
            matches!(
                b,
                Block::SummonCondition { visual_steps, .. }
                    | Block::InherentSummon { visual_steps, .. }
                    if !visual_steps.is_empty()
            )
        });
        assert!(
            !has_summon_cond_steps,
            "Elemental HERO Divine Neos Fusion material restriction must NOT emit inherent summon steps"
        );
    }

    #[test]
    fn ws2_lua_oracle_cluster_fixes_invariants() {
        // Cluster #1: AuraScope OnField emission for continuous DamagePrevention, BattleModifier,
        // Equip/Union, Continuous Negate, and Persistent-Target Spell/Trap auras.
        let index = CardIndex::cached_corpus_index();
        for (name, desc, ct, expected_zone) in [
            (
                "Cubic Dharma",
                "You take no battle damage from attacks involving your \"Cubic\" monsters. You can only use each of the following effects of \"Cubic Dharma\" once per turn, during your Main Phase:\n● You can send 1 \"Cubic\" card from your hand to the GY, and if you do, draw 1 card.",
                CardType::SPELL | CardType::CONTINUOUS,
                DuelZone::MonsterZone,
            ),
            (
                "Lion Alligator",
                "While you control another Reptile monster, if a Reptile monster you control attacks a Defense Position monster, inflict piercing battle damage.",
                CardType::MONSTER | CardType::EFFECT,
                DuelZone::MonsterZone,
            ),
            (
                "Grief Tablet",
                "(This card is always treated as a \"Wedju\" card.)\nThe equipped monster cannot attack or be Tributed, also its effects are negated. Once per turn, if you control the equipped monster: You can add 1 \"Wedju\" card from your Deck to your hand, except \"Grief Tablet\".",
                CardType::SPELL | CardType::EQUIP,
                DuelZone::MonsterZone,
            ),
            (
                "World Legacy Key",
                "When this card is activated: You can target 1 of your banished \"Mekk-Knight\" monsters or \"World Legacy\" cards; add it to your hand. Negate any opponent's Trap effect that resolves in the same column as a \"Mekk-Knight\" monster you control.",
                CardType::SPELL | CardType::CONTINUOUS,
                DuelZone::SpellTrapZone,
            ),
            (
                "Cyber Phoenix",
                "While this card is in Attack Position, negate any Spell/Trap effects that target 1 Machine monster you control (and no other cards). When this card is destroyed by battle and sent to the GY: You can draw 1 card.",
                CardType::MONSTER | CardType::EFFECT,
                DuelZone::SpellTrapZone,
            ),
            (
                "Safe Zone",
                "Activate this card by targeting 1 face-up Attack Position monster on the field; that face-up monster cannot be destroyed by battle or your opponent's card effects, your opponent cannot target it with card effects, also it cannot attack your opponent directly.",
                CardType::TRAP | CardType::CONTINUOUS,
                DuelZone::MonsterZone,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), Some(index));
            let steps = collect_owned_steps(&doc);
            let aura = extract_board_aura_state(Some(&doc), None, &steps, Some(ct), (0, 0));
            assert!(
                aura.aura_scope_zones.contains(&expected_zone),
                "{name} expected {expected_zone:?} in aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }

        // Cluster #2: Counter-accumulation triggers (Magical Exemplar) & self-only stat setters
        // (Night Express Knight) must NOT emit bogus field-wide aura_scope_zones.
        let magical_exemplar = compile_card_text(
            "Each time a Spell Card is activated, place 2 Spell Counters on this card when that Spell resolves. Once per turn: You can remove any number of Spell Counters from this card; Special Summon 1 Spellcaster monster from your hand or GY whose Level is equal to the number of Spell Counters you removed.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let me_steps = collect_owned_steps(&magical_exemplar);
        assert!(me_steps
            .iter()
            .any(|s| s.action == ActionKind::CounterAction));
        let me_aura = extract_board_aura_state(
            Some(&magical_exemplar),
            None,
            &me_steps,
            Some(CardType::MONSTER | CardType::EFFECT),
            (0, 0),
        );
        assert!(
            me_aura.aura_scope_zones.is_empty(),
            "Magical Exemplar counter accumulation must NOT emit field aura_scope_zones, got {:?}",
            me_aura.aura_scope_zones
        );

        let night_express = compile_card_text(
            "Cannot be Special Summoned from the Deck. You can Normal Summon this card without Tributing, but its original ATK becomes 0.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let ne_steps = collect_owned_steps(&night_express);
        assert!(
            ne_steps.iter().any(|s| s.action == ActionKind::ChangeStat
                && s.sub_detail == SubActionDetail::StatSetZero),
            "Night Express Knight must emit StatSetZero step, got {ne_steps:?}"
        );
        let ne_aura = extract_board_aura_state(
            Some(&night_express),
            None,
            &ne_steps,
            Some(CardType::MONSTER | CardType::EFFECT),
            (0, 0),
        );
        assert!(
            !ne_aura
                .aura_scope_zones
                .iter()
                .any(|&z| matches!(z, DuelZone::Field | DuelZone::MonsterZone)),
            "Night Express Knight self-stat drawback must NOT emit OnField aura_scope_zones, got {:?}",
            ne_aura.aura_scope_zones
        );

        // Cluster #3: Yomagna the Fire Phantom inherent summon procedure emits Cost shuffle step
        // from GY -> Deck and Resolution Special Summon from Hand -> MonsterZone (not GY!).
        let yomagna = compile_card_text(
            "Cannot be Normal Summoned/Set. Must first be Special Summoned (from your hand) by shuffling 3 cards of the same type (Monster, Spell, or Trap) from your GY into the Deck/Extra Deck. If this card is Special Summoned: You can declare 1 Monster Type; this card becomes that Type until the end of this turn.",
            Some(CardType::MONSTER | CardType::SPSUMMON | CardType::EFFECT),
            None,
        );
        let yomagna_inherent = yomagna
            .monster_blocks
            .iter()
            .find_map(|b| match b {
                Block::SummonCondition {
                    visual_steps,
                    summons_from_gy_or_banished,
                    ..
                }
                | Block::InherentSummon {
                    visual_steps,
                    summons_from_gy_or_banished,
                    ..
                } if !visual_steps.is_empty() => {
                    Some((visual_steps.as_slice(), *summons_from_gy_or_banished))
                }
                _ => None,
            })
            .expect("Yomagna SummonCondition/InherentSummon block");
        assert!(
            !yomagna_inherent.1,
            "Yomagna summons from hand (by shuffling from GY), so summons_from_gy_or_banished must be false"
        );
        assert!(
            yomagna_inherent.0.iter().any(|s| {
                s.timing == StepTiming::Cost
                    && s.move_reason == Some(MoveReason::Return)
                    && s.sub_detail == SubActionDetail::ShuffleIntoDeck
                    && s.from_zones.contains(&DuelZone::GY)
                    && matches!(s.to_zone, Some(DuelZone::Deck | DuelZone::ExtraDeck))
            }),
            "Yomagna procedure shuffle must be StepTiming::Cost from GY -> Deck/ExtraDeck, got {:?}",
            yomagna_inherent.0
        );
        assert!(
            yomagna_inherent.0.iter().any(|s| {
                s.timing == StepTiming::Resolution
                    && s.move_reason == Some(MoveReason::SpecialSummon)
                    && s.targets_self
                    && s.from_zones.contains(&DuelZone::Hand)
            }),
            "Yomagna Special Summon must remain StepTiming::Resolution from Hand, got {:?}",
            yomagna_inherent.0
        );

        // Cluster #4: Gagagatag activated field-wide stat boost emits non-self CountSpec::All ChangeStat.
        let gagagatag = compile_card_text(
            "All \"Gagaga\" monsters you currently control gain 500 ATK for each \"Gagaga\" monster you currently control, until your next Standby Phase. You can only activate 1 \"Gagagatag\" per turn.",
            Some(CardType::SPELL),
            None,
        );
        let gaga_steps = collect_owned_steps(&gagagatag);
        assert!(
            gaga_steps.iter().any(|s| {
                s.timing == StepTiming::Resolution
                    && !s.targets_self
                    && s.action == ActionKind::ChangeStat
                    && s.count == CountSpec::All
                    && s.from_zones
                        .iter()
                        .all(|&z| matches!(z, DuelZone::Field | DuelZone::MonsterZone))
            }),
            "Gagagatag must emit non-self CountSpec::All ChangeStat step, got {gaga_steps:?}"
        );

        // Cluster #6: ReturnToHand / ShuffleIntoDeck without explicit GY mention must NOT inject DuelZone::GY!
        let storming = compile_card_text(
            "When an opponent's monster declares an attack: Return all your opponent's Attack Position monsters to the hand.",
            Some(CardType::TRAP),
            None,
        );
        let storming_ret = storming
            .all_visual_steps()
            .into_iter()
            .find(|s| s.to_zone == Some(DuelZone::Hand))
            .expect("Storming Mirror Force return step");
        assert!(
            !storming_ret.from_zones.contains(&DuelZone::GY),
            "Storming Mirror Force must NOT inject GY source, got {:?}",
            storming_ret.from_zones
        );

        let gravity = compile_card_text(
            "1 non-Link Monster in an Extra Monster Zone\nAt the start of the Damage Step, if this card battles an opponent's monster in the Extra Monster Zone: You can return both that opponent's monster and this card to the Deck.",
            Some(CardType::MONSTER | CardType::LINK | CardType::EFFECT),
            None,
        );
        let grav_ret = gravity
            .all_visual_steps()
            .into_iter()
            .find(|s| s.to_zone == Some(DuelZone::Deck))
            .expect("Gravity Controller return-to-Deck step");
        assert!(
            !grav_ret.from_zones.contains(&DuelZone::GY),
            "Gravity Controller must NOT inject GY source, got {:?}",
            grav_ret.from_zones
        );
    }

    #[test]
    fn ws3_ner_annotate_step_subject_leaves_invariants() {
        // 1. Bare Extra Deck monster category query classifier
        assert!(is_bare_extra_deck_monster_category_query(
            &CardQuery::Category(CardCategoryFilter::FusionMonster)
        ));
        assert!(is_bare_extra_deck_monster_category_query(&CardQuery::And(
            vec![
                CardQuery::Category(CardCategoryFilter::ExtraDeckMonster),
                CardQuery::Category(CardCategoryFilter::SynchroMonster),
            ]
        )));
        assert!(!is_bare_extra_deck_monster_category_query(
            &CardQuery::Category(CardCategoryFilter::Monster)
        ));
        assert!(!is_bare_extra_deck_monster_category_query(&CardQuery::And(
            vec![
                CardQuery::Category(CardCategoryFilter::LinkMonster),
                CardQuery::Archetype {
                    name: "Code Talker".to_string(),
                    setcode: Some(0x101),
                },
            ]
        )));

        let index = CardIndex::cached_corpus_index();

        // 2. When step_query is None, bare Extra Deck category immediately governed by
        //    ExtraSummon verb ("Fusion Summon 1 Fusion Monster") downgrades to PlainText,
        //    whereas Special Summon ("Special Summon 1 Fusion Monster") keeps its Requirement!
        let fusion_leaves =
            annotate_step_subject_leaves("Fusion Summon 1 Fusion Monster", None, index);
        assert!(
            fusion_leaves
                .iter()
                .all(|l| !matches!(l.entity, EntitySpan::Requirement { .. })),
            "Bare Fusion Monster directly after 'Fusion Summon' must be downgraded to PlainText"
        );

        let sp_leaves =
            annotate_step_subject_leaves("Special Summon 1 Fusion Monster", None, index);
        assert!(
            sp_leaves
                .iter()
                .any(|l| matches!(l.entity, EntitySpan::Requirement { .. })),
            "Fusion Monster after 'Special Summon' must retain Requirement entity"
        );

        // 3. When step_query compiles a quoted card name as an Archetype (e.g. "Dark Magician"),
        //    EntitySpan::Card upgrades back to EntitySpan::Archetype!
        let arch_query = CardQuery::And(vec![
            CardQuery::Archetype {
                name: "Dark Magician".to_string(),
                setcode: index.lookup_archetype_setcode("Dark Magician"),
            },
            CardQuery::Category(CardCategoryFilter::Monster),
        ]);
        let upgraded = annotate_step_subject_leaves("\"Dark Magician\"", Some(&arch_query), index);
        assert!(
            upgraded.iter().any(|l| matches!(
                &l.entity,
                EntitySpan::Archetype { name, .. } if name.eq_ignore_ascii_case("Dark Magician")
            )),
            "Quoted card name matching step_query Archetype must upgrade to EntitySpan::Archetype, got {upgraded:?}"
        );
    }

    #[test]
    fn critic_integrity_and_cluster_fixes_representative_invariants() {
        use ygo_psct_core::board_aura::{extract_board_aura_state, SelfOriginKind};
        use ygo_psct_core::types::Block;

        // 1. Kurikara Divincarnate: inherent summon Tribute is strictly Cost (not Resolution).
        let kurikara = compile_card_text(
            "Cannot be Normal Summoned/Set. Must be Special Summoned (from your hand) by Tributing all face-up monsters on the field that activated their effects this turn in your opponent's Monster Zone.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::SPSUMMON),
            None,
        );
        let kurikara_steps = collect_owned_steps(&kurikara);
        assert!(
            kurikara_steps.iter().any(|s| s.timing == StepTiming::Cost
                && s.move_reason == Some(MoveReason::Tribute)),
            "Kurikara Tribute proc must be Cost, got {kurikara_steps:?}"
        );
        assert!(
            kurikara_steps
                .iter()
                .all(|s| !(s.timing == StepTiming::Resolution
                    && s.move_reason == Some(MoveReason::Tribute))),
            "Kurikara must not fabricate a Resolution Tribute step, got {kurikara_steps:?}"
        );

        // 2. Live continuous stat auras (Fortune Lady Dark, Helios) vs summon-time material ATK setter (Apollousa).
        for (name, desc, ct) in [
            (
                "Fortune Lady Dark",
                "This card's ATK/DEF become its Level x 400.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Helios - The Primordial Sun",
                "This card's ATK/DEF become the number of banished monsters x 100.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let steps = collect_owned_steps(&doc);
            assert!(
                steps
                    .iter()
                    .any(|s| s.action == ActionKind::ChangeStat && !s.is_summon_time_stat_setter),
                "{name} must emit a live continuous ChangeStat step, got {steps:?}"
            );
            let aura = extract_board_aura_state(Some(&doc), None, &[], Some(ct), (0, 0));
            assert!(
                aura.aura_scope_zones.contains(&DuelZone::MonsterZone),
                "{name} must project MonsterZone in aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }

        let apollousa_ct = CardType::MONSTER | CardType::EFFECT | CardType::LINK;
        let apollousa = compile_card_text(
            "2+ monsters with different names, except Tokens\nYou can only control 1 \"Apollousa, Bow of the Goddess\". The original ATK of this card becomes 800 x the number of Link Materials used for its Link Summon.",
            Some(apollousa_ct),
            None,
        );
        let apollousa_steps = collect_owned_steps(&apollousa);
        assert!(
            apollousa_steps
                .iter()
                .any(|s| s.action == ActionKind::ChangeStat && s.is_summon_time_stat_setter),
            "Apollousa must tag its summon-time material ATK setter, got {apollousa_steps:?}"
        );
        let apollousa_aura =
            extract_board_aura_state(Some(&apollousa), None, &[], Some(apollousa_ct), (0, 0));
        assert!(
            !apollousa_aura
                .aura_scope_zones
                .contains(&DuelZone::MonsterZone),
            "Apollousa summon-time ATK setter must not project MonsterZone aura scope, got {:?}",
            apollousa_aura.aura_scope_zones
        );

        // 3. Chasma, Dragon Ruler of Auroras: embedded copy-effect relative clause must not emit self-discard from Hand.
        let chasma_ct = CardType::MONSTER | CardType::EFFECT | CardType::XYZ;
        let chasma = compile_card_text(
            "2 Level 7 Dragon monsters\n(Quick Effect): You can send 1 Level 7 \"Dragon Ruler\" monster from your Deck to the GY and detach 1 material from this card; this effect becomes that sent monster's effect that discards itself to activate.",
            Some(chasma_ct),
            None,
        );
        let chasma_steps = collect_owned_steps(&chasma);
        assert!(
            chasma_steps
                .iter()
                .all(|s| s.move_reason != Some(MoveReason::Discard)),
            "Chasma must not emit a Discard step for copied relative clause, got {chasma_steps:?}"
        );
        let chasma_aura =
            extract_board_aura_state(Some(&chasma), None, &[], Some(chasma_ct), (0, 0));
        assert!(
            !chasma_aura.origin_beacons.contains(&SelfOriginKind::Hand),
            "Chasma (Extra Deck) must never have Hand self-origin, got {:?}",
            chasma_aura.origin_beacons
        );

        // 4. Paleozoic Opabinia: ActivateFromHandRule for OTHER cards -> aura_scope_zones Hand, NOT self origin Hand.
        let opabinia_ct = CardType::MONSTER | CardType::EFFECT | CardType::XYZ;
        let opabinia = compile_card_text(
            "2 Level 2 monsters\nThis card is unaffected by other monsters' effects. You can activate \"Paleozoic\" Trap Cards from your hand.",
            Some(opabinia_ct),
            None,
        );
        let opabinia_steps = collect_owned_steps(&opabinia);
        let opabinia_rule = opabinia_steps
            .iter()
            .find(|s| s.sub_detail == SubActionDetail::ActivateFromHandRule)
            .expect("Opabinia ActivateFromHandRule step");
        assert!(
            !opabinia_rule.targets_self,
            "Opabinia ActivateFromHandRule must have targets_self == false"
        );
        let opabinia_aura =
            extract_board_aura_state(Some(&opabinia), None, &[], Some(opabinia_ct), (0, 0));
        assert!(
            opabinia_aura.aura_scope_zones.contains(&DuelZone::Hand),
            "Opabinia must project Hand in aura_scope_zones, got {:?}",
            opabinia_aura.aura_scope_zones
        );
        assert!(
            !opabinia_aura.origin_beacons.contains(&SelfOriginKind::Hand),
            "Opabinia must not project Hand in self origins, got {:?}",
            opabinia_aura.origin_beacons
        );

        // 5. Red Dragon Archfiend's Chain: `"Activate this card by revealing any number of monsters in your hand"`
        //    must not bind `"in your hand"` onto `this card` (`activates_from_hand_self == false`).
        let rda_chain = compile_card_text(
            "Activate this card by revealing any number of monsters in your hand, then target Effect Monsters your opponent controls equal to the number of Tuners revealed +1; they lose 100 ATK.",
            Some(CardType::TRAP),
            None,
        );
        for sent in collect_sentences(&rda_chain) {
            if let Some(cost) = &sent.cost_or_target {
                assert!(
                    !cost.activates_from_hand_self,
                    "Red Dragon Archfiend's Chain must not set activates_from_hand_self"
                );
            }
        }

        // 6. Iron Hans & Blooming of the Darkest Rose: Field Zone mentions in conditions / scalar counts
        //    must not set `targets_field_spell_zone`.
        let iron_hans = compile_card_text(
            "If this card is Summoned: You can Special Summon 1 \"Iron Knight\" from your Deck, also if \"Golden Castle of Stromberg\" is not in a Field Zone when this effect resolves, you cannot Special Summon monsters from the Extra Deck for the rest of this turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            collect_owned_steps(&iron_hans)
                .iter()
                .all(|s| !s.targets_field_spell_zone),
            "Iron Hans must not set targets_field_spell_zone"
        );

        let blooming = compile_card_text(
            "Special Summon \"Rose Tokens\" (Plant/DARK/Level 2/ATK 800/DEF 800) in Defense Position to either field, up to the combined number of cards in the Field Zones and Field Spells in the GYs.",
            Some(CardType::TRAP),
            None,
        );
        assert!(
            collect_owned_steps(&blooming)
                .iter()
                .all(|s| !s.targets_field_spell_zone),
            "Blooming of the Darkest Rose must not set targets_field_spell_zone"
        );

        // 7. Excavate / Reveal-from-Deck `"shuffle the rest [back] into your/the Deck"` -> ShuffleDeck, not Move.
        for (name, desc, ct) in [
            (
                "Enchanting Fitting Room",
                "Pay 800 LP; excavate the top 4 cards of your Deck and Special Summon all excavated Level 3 or lower Normal Monsters, also, shuffle the rest back into your Deck.",
                CardType::SPELL,
            ),
            (
                "Gunkan Suship Daily Special",
                "Reveal 3 \"Gunkan\" monsters from your Deck, your opponent chooses 1 of them for you to add to your hand, also shuffle the rest into your Deck.",
                CardType::TRAP,
            ),
            (
                "Emerging Emergency Rescute Rescue",
                "If your LP is lower than your opponent's: Reveal 3 Beast monsters with 300 ATK and 100 DEF from your Deck, your opponent chooses 1 for you to add to your hand, and you shuffle the rest back into your Deck.",
                CardType::SPELL,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let steps = collect_owned_steps(&doc);
            assert!(
                steps.iter().any(|s| s.sub_detail == SubActionDetail::ShuffleDeck
                    && s.action == ActionKind::DeclareOrRule
                    && !s.targets_self
                    && s.to_zone.is_none()),
                "{name} must classify 'shuffle the rest' as ShuffleDeck, got {steps:?}"
            );
            assert!(
                steps.iter().all(|s| !(s.move_reason == Some(MoveReason::Return)
                    && s.to_zone == Some(DuelZone::Deck))),
                "{name} must not emit MoveReason::Return to Deck for 'shuffle the rest', got {steps:?}"
            );
        }

        // 8. Damage prevention FPs (Yubel, Abyss Actor - Comic Relief, Amorphage Pride) -> no MonsterZone aura scope.
        for (name, desc, ct) in [
            (
                "Yubel",
                "Cannot be destroyed by battle. You take no battle damage from battles involving this card.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Abyss Actor - Comic Relief",
                "You take no battle damage from attacks involving this card.",
                CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM,
            ),
            (
                "Amorphage Pride",
                "[ Pendulum Effect ]\nWhile you control an \"Amorphage\" monster, neither player takes any effect damage.",
                CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let aura = extract_board_aura_state(Some(&doc), None, &[], Some(ct), (0, 0));
            assert!(
                !aura.aura_scope_zones.contains(&DuelZone::MonsterZone),
                "{name} must not project MonsterZone in aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }

        // 9. Alba System Dogmatikalamity: implicit-subject self multi-attack must not project MonsterZone aura scope.
        let alba_ct = CardType::MONSTER | CardType::EFFECT | CardType::FUSION;
        let alba = compile_card_text(
            "\"Fallen of Albaz\" + 6 monsters in your GY with different names\nMust first be Fusion Summoned. Can attack all your opponent's monsters, once each.",
            Some(alba_ct),
            None,
        );
        let alba_aura = extract_board_aura_state(Some(&alba), None, &[], Some(alba_ct), (0, 0));
        assert!(
            !alba_aura.aura_scope_zones.contains(&DuelZone::MonsterZone),
            "Alba System Dogmatikalamity self multi-attack must not project MonsterZone aura scope, got {:?}",
            alba_aura.aura_scope_zones
        );

        // 10. Rank #1 AuraScope FN:OnField wins: Floowandereeze & Snowl, Mega Fortress Whale,
        //     Heroic Retribution Sword, Inzektor Picofalena, Fox Fire.
        for (name, desc, ct) in [
            (
                "Floowandereeze & Snowl",
                "While this Tribute Summoned card is in the Monster Zone, if your monster attacks a Defense Position monster, inflict piercing battle damage to your opponent.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Mega Fortress Whale",
                "If \"Umi\" is on the field: You can activate this effect; your WATER monsters can attack directly this turn.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Heroic Retribution Sword",
                "Target 1 face-up \"Heroic\" monster you control; equip this card to that target. All Battle Damage you take from battles involving the equipped monster is also inflicted to your opponent.",
                CardType::TRAP,
            ),
            (
                "Inzektor Picofalena",
                "2 Insect monsters\nIf this card is Link Summoned: You can discard 1 card, then target 1 other Insect monster you control; equip 1 Insect monster from your Deck to it as an Equip Spell that gains this effect.\n● The equipped monster gains 500 ATK/DEF.",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
            ),
            (
                "Fox Fire",
                "This face-up card cannot be Tributed for a Tribute Summon.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let aura = extract_board_aura_state(Some(&doc), None, &[], Some(ct), (0, 0));
            assert!(
                aura.aura_scope_zones.contains(&DuelZone::MonsterZone),
                "{name} must project MonsterZone in aura_scope_zones, got {:?}",
                aura.aura_scope_zones
            );
        }

        // 11. Rank #6 Standalone Equip Spell restriction: Break! Draw! must not emit MoveReason::Equip.
        let break_draw = compile_card_text(
            "Equip only to a Machine monster. If the equipped monster destroys an opponent's monster by battle and sends it to the GY: Draw 1 card.",
            Some(CardType::SPELL | CardType::EQUIP),
            None,
        );
        assert!(
            collect_owned_steps(&break_draw)
                .iter()
                .all(|s| s.move_reason != Some(MoveReason::Equip)),
            "Break! Draw! standalone 'Equip only to' must not emit MoveReason::Equip"
        );

        // 12. Rank #7 Inherent Summon GY FP (Rainbow Dragon, Fairyant) & Spell/Trap self-attach (Xyz Universe, Cross Counter).
        for (name, desc) in [
            (
                "Rainbow Dragon",
                "Cannot be Normal Summoned/Set. Must be Special Summoned (from your hand) by having exactly 7 \"Crystal Beast\" cards with different names on your field and/or GY.",
            ),
            (
                "Fairyant the Circular Sorcerer",
                "If an Insect or Plant monster is in either GY, you can Special Summon this card (from your hand).",
            ),
        ] {
            let doc = compile_card_text(desc, Some(CardType::MONSTER | CardType::EFFECT), None);
            for block in doc.all_blocks() {
                if let Block::SummonCondition {
                    summons_from_gy_or_banished,
                    ..
                }
                | Block::InherentSummon {
                    summons_from_gy_or_banished,
                    ..
                } = block
                {
                    assert!(
                        !*summons_from_gy_or_banished,
                        "{name} must not set summons_from_gy_or_banished"
                    );
                }
            }
            let steps = collect_owned_steps(&doc);
            let ss = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                .expect("inherent summon step");
            assert_eq!(
                ss.from_zones,
                vec![DuelZone::Hand],
                "{name} inherent summon must be from Hand only, got {:?}",
                ss.from_zones
            );
        }

        let xyz_universe = compile_card_text(
            "Target 2 face-up Xyz Monsters on the field; send both monsters to the GY, then Special Summon 1 Xyz Monster from your Extra Deck, and if you do, attach this card to it as material.",
            Some(CardType::TRAP),
            None,
        );
        let attach_step = collect_owned_steps(&xyz_universe)
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Attach))
            .expect("Xyz Universe attach step");
        assert_eq!(
            attach_step.from_zones,
            vec![DuelZone::SpellTrapZone],
            "Xyz Universe self-attach must originate from SpellTrapZone, not GY"
        );
    }

    #[test]
    fn critic_defects_and_pass_a_summon_material_transitions_invariants() {
        let index = CardIndex::cached_corpus_index();

        // --- Critic Defect #1: Anaphoric Token/Control Continuation `is_unreleasable` ---
        // FPs that MUST NOT project MonsterZone into aura_scope_zones:
        for (name, desc, ct) in [
            (
                "Blue Thunder T-45",
                "If this card destroys an opponent's monster by battle: Special Summon 1 \"Thunder Option Token\" (Machine-Type/LIGHT/Level 4/ATK 1500/DEF 1500). This Token cannot be Tributed for a Tribute Summon.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Jurrac Stauriko",
                "If this card is destroyed by battle: Special Summon 2 \"Jurrac Tokens\" (Dinosaur/FIRE/Level 1/ATK 0/DEF 0) in Defense Position. They cannot be Tributed for a Tribute Summon, except for a \"Jurrac\" monster.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Metabo Globster",
                "When you Tribute this card for the Tribute Summon of a DARK monster, Special Summon 3 \"Metabo Tokens\" (Fiend-Type/DARK/Level 1/ATK 0/DEF 0) in Defense Position. These tokens cannot be Tributed for a Tribute Summon.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Perditious Puppeteer",
                "Once per turn: You can discard 1 card; gain control of all face-up Level 3 or lower monsters your opponent controls, until the End Phase. These monsters cannot activate their effects, and cannot be Tributed or used as a Synchro Material Monster.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let aura = extract_board_aura_state(Some(&doc), None, &[], Some(ct), (0, 0));
            assert!(
                !aura.aura_scope_zones.contains(&DuelZone::MonsterZone),
                "Defect #1: {name} must NOT project MonsterZone aura scope, got {:?}",
                aura.aura_scope_zones
            );
        }

        // True-positive continuous unreleasable cards MUST still project MonsterZone:
        for (name, desc, ct) in [
            (
                "Fox Fire",
                "Once per turn, during the End Phase, if this card is in the GY because it was destroyed by battle and sent there this turn: Special Summon this card. This face-up card cannot be Tributed for a Tribute Summon.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Summoner Monk",
                "While this card is face-up on the field, it cannot be Tributed. If this card is Normal or Flip Summoned: Change this card to Defense Position. Once per turn: You can discard 1 Spell; Special Summon 1 Level 4 monster from your Deck, but that monster cannot attack this turn.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let aura = extract_board_aura_state(Some(&doc), None, &[], Some(ct), (0, 0));
            assert!(
                aura.aura_scope_zones.contains(&DuelZone::MonsterZone),
                "Defect #1 positive control: {name} MUST project MonsterZone aura scope, got {:?}",
                aura.aura_scope_zones
            );
        }

        // --- Critic Defect #2: Trap-Equip Self-Equip & Preamble/Reminder FPs ---
        // FPs that MUST NOT project MonsterZone into aura_scope_zones:
        for (name, desc, ct) in [
            (
                "Powerhold the Moving Battery",
                "Special Summon this card as an Effect Monster (Machine/EARTH/Level 4/ATK 0/DEF 2000), then, you can equip 1 Level 4 Machine \"Gadget\" monster from your hand or Deck to this card. (This card is also still a Trap.) If Summoned this way, this card gains ATK equal to double the ATK of the equipped monster(s).",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
            (
                "Metamorphortress",
                "Activate this card by targeting 1 Level 4 or higher monster you control; Special Summon this card as an Effect Monster (Rock-Type/EARTH/Level 4/ATK 1000/DEF 1000), then equip that face-up monster to this card. (This card is also still a Trap Card.) If Summoned this way, this card gains ATK and DEF equal to the ATK of the monster equipped to it by this effect, also if it attacks, change it to Defense Position at the end of the Damage Step.",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
            (
                "Borrel Cooling",
                "Tribute 1 \"Rokket\" monster, then target 1 \"Borrel\" Link Monster you control; equip it with this card. If this card is equipped to a monster by this effect, the equipped monster gains this effect.\n● Once per turn (Quick Effect): You can target 1 monster you control; it cannot be destroyed by battle or card effects this turn.",
                CardType::TRAP,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let aura = extract_board_aura_state(Some(&doc), None, &[], Some(ct), (0, 0));
            assert!(
                !aura.aura_scope_zones.contains(&DuelZone::MonsterZone),
                "Defect #2: {name} must NOT project MonsterZone aura scope, got {:?}",
                aura.aura_scope_zones
            );
        }

        // Positive controls: Heroic Retribution Sword & Parallel Port Armor MUST set targets_self on Equip + project MonsterZone:
        for (name, desc, ct) in [
            (
                "Heroic Retribution Sword",
                "Target 1 face-up \"Heroic\" monster you control; equip this card to that target. All Battle Damage you take from battles involving the equipped monster is also inflicted to your opponent. After damage calculation: Destroy any opponent's monster that battles the equipped monster.",
                CardType::TRAP,
            ),
            (
                "Parallel Port Armor",
                "Target 1 Link Monster you control; equip it with this card. Your opponent cannot target the equipped monster with card effects, also it cannot be destroyed by battle.",
                CardType::TRAP,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let steps = collect_owned_steps(&doc);
            assert!(
                steps
                    .iter()
                    .any(|s| s.move_reason == Some(MoveReason::Equip) && s.targets_self),
                "Defect #2 positive control: {name} Equip step MUST set targets_self == true, got {steps:?}"
            );
            let aura = extract_board_aura_state(Some(&doc), None, &[], Some(ct), (0, 0));
            assert!(
                aura.aura_scope_zones.contains(&DuelZone::MonsterZone),
                "Defect #2 positive control: {name} MUST project MonsterZone aura scope, got {:?}",
                aura.aura_scope_zones
            );
        }

        // --- Pass A.1: Fusion Material-to-GY Step Emission ---
        let crowley = compile_card_text(
            "If this card is Normal or Special Summoned (except during the Damage Step): You can Fusion Summon 1 \"Magistus\" or \"Invoked\" Fusion Monster from your Extra Deck, using monsters from your hand or field.",
            Some(CardType::MONSTER | CardType::EFFECT),
            Some(index),
        );
        let crowley_steps = collect_owned_steps(&crowley);
        assert!(
            crowley_steps.iter().any(|s| {
                s.move_reason == Some(MoveReason::Send)
                    && s.to_zone == Some(DuelZone::GY)
                    && s.from_zones.contains(&DuelZone::Hand)
                    && s.from_zones.contains(&DuelZone::Field)
            }),
            "Crowley must emit Fusion material Send Hand/Field -> GY, got {crowley_steps:?}"
        );

        let el_shaddoll = compile_card_text(
            "Fusion Summon 1 \"Shaddoll\" Fusion Monster from your Extra Deck, using monsters from your hand or field as Fusion Material. You can only activate 1 \"El Shaddoll Fusion\" per turn.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            Some(index),
        );
        let esf_steps = collect_owned_steps(&el_shaddoll);
        assert!(
            esf_steps.iter().any(|s| {
                s.move_reason == Some(MoveReason::Send)
                    && s.to_zone == Some(DuelZone::GY)
                    && s.from_zones.contains(&DuelZone::Hand)
                    && s.from_zones.contains(&DuelZone::Field)
            }),
            "El Shaddoll Fusion must emit Fusion material Send Hand/Field -> GY, got {esf_steps:?}"
        );

        let eye_timaeus = compile_card_text(
            "Target 1 \"Dark Magician\" monster you control; Fusion Summon 1 Fusion Monster from your Extra Deck that lists that monster on the field as Fusion Material, using it as the entire Fusion Material.",
            Some(CardType::SPELL),
            Some(index),
        );
        let tim_steps = collect_owned_steps(&eye_timaeus);
        let tim_ss = tim_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Eye of Timaeus SpecialSummon step");
        assert_eq!(
            tim_ss.from_zones,
            vec![DuelZone::ExtraDeck],
            "Eye of Timaeus Fusion Summon must source strictly from ExtraDeck, got {:?}",
            tim_ss.from_zones
        );
        assert!(
            tim_steps.iter().any(|s| {
                s.move_reason == Some(MoveReason::Send)
                    && s.to_zone == Some(DuelZone::GY)
                    && s.from_zones
                        .iter()
                        .any(|z| matches!(z, DuelZone::Field | DuelZone::MonsterZone))
            }),
            "Eye of Timaeus must emit Fusion material Send Field -> GY, got {tim_steps:?}"
        );

        // Negative control: Miracle Fusion banishes materials — must NOT emit Send -> GY,
        // and MUST emit companion Banish [Field, GY] -> Banished.
        let miracle = compile_card_text(
            "Fusion Summon 1 \"Elemental HERO\" Fusion Monster from your Extra Deck, by banishing Fusion Materials mentioned on it from your field or GY.",
            Some(CardType::SPELL),
            Some(index),
        );
        let miracle_steps = collect_owned_steps(&miracle);
        assert!(
            miracle_steps
                .iter()
                .all(|s| !(s.move_reason == Some(MoveReason::Send)
                    && s.to_zone == Some(DuelZone::GY))),
            "Miracle Fusion (ByBanishingMaterials) must NOT emit Send -> GY, got {miracle_steps:?}"
        );
        assert!(
            miracle_steps.iter().any(|s| {
                s.move_reason == Some(MoveReason::Banish)
                    && s.to_zone == Some(DuelZone::Banished)
                    && s.from_zones.contains(&DuelZone::Field)
                    && s.from_zones.contains(&DuelZone::GY)
            }),
            "Miracle Fusion must emit companion Banish [Field, GY] -> Banished, got {miracle_steps:?}"
        );

        let neos_fusion = compile_card_text(
            "Special Summon 1 Fusion Monster from your Extra Deck that lists exactly 2 monsters as material, including \"Elemental HERO Neos\", by sending those monsters from your hand, Deck, or field, ignoring its Summoning conditions.",
            Some(CardType::SPELL),
            Some(index),
        );
        let nf_steps = collect_owned_steps(&neos_fusion);
        assert!(
            nf_steps.iter().any(|s| {
                s.move_reason == Some(MoveReason::Send)
                    && s.to_zone == Some(DuelZone::GY)
                    && s.from_zones.contains(&DuelZone::Hand)
                    && s.from_zones.contains(&DuelZone::Deck)
                    && s.from_zones.contains(&DuelZone::Field)
            }),
            "Neos Fusion must emit companion Send [Hand, Deck, Field] -> GY, got {nf_steps:?}"
        );

        // --- Pass A.2: Xyz Rank-Up / Single-Monster Overlay (`OnField -> XyzMaterial`) ---
        for (name, desc, ct) in [
            (
                "Exosister Arment",
                "Pay 800 LP, then target 1 \"Exosister\" monster you control; Special Summon 1 \"Exosister\" Xyz Monster from your Extra Deck with a different name than the cards you control, by using that target as material. (This is treated as an Xyz Summon. Transfer its materials to the Summoned monster.)",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
            (
                "Number 39: Utopia Double",
                "2 Level 4 monsters\n(Quick Effect): You can detach 1 material from this card; add 1 \"Double or Nothing!\" from your Deck to your hand, then Special Summon from your Extra Deck, 1 \"Utopia\" Xyz Monster, except \"Number 39: Utopia Double\", by using this face-up card you control as material. (This is treated as an Xyz Summon. Transfer its materials to the Summoned monster.)",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            ),
            (
                "Rank-Up-Magic Revolution Force",
                "● During your turn: Target 1 \"Raidraptor\" Xyz Monster you control; Special Summon from your Extra Deck, 1 \"Raidraptor\" monster that is 1 Rank higher than that target, by using that target as the Xyz Material.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), Some(index));
            let steps = collect_owned_steps(&doc);
            let ss = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                .unwrap_or_else(|| panic!("{name} missing SpecialSummon step"));
            assert_eq!(
                ss.from_zones,
                vec![DuelZone::ExtraDeck],
                "{name} Extra Deck Xyz Summon must source strictly from ExtraDeck, got {:?}",
                ss.from_zones
            );
            assert!(
                steps.iter().any(|s| {
                    s.move_reason == Some(MoveReason::Attach)
                        && s.to_zone == Some(DuelZone::XyzMaterial)
                        && s.from_zones
                            .iter()
                            .any(|z| matches!(z, DuelZone::Field | DuelZone::MonsterZone))
                }),
                "{name} must emit companion Attach Field -> XyzMaterial, got {steps:?}"
            );
        }

        // --- Pass A.3: Hand Extra-Material (`Hand -> GY`) & Active Extra-Tribute (`OnField -> GY`) ---
        for (name, desc, ct) in [
            (
                "Micro Coder",
                "If a Cyberse monster you control would be used as Link Material for a \"Code Talker\" monster, this card in your hand can also be used as material.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Cyberse Code Magician",
                "You can Ritual Summon this card with \"Cynet Ritual\". If a Link Monster you control would be used as Link Material for a Cyberse monster, this card in your hand can also be used as material.",
                CardType::MONSTER | CardType::RITUAL | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), Some(index));
            let steps = collect_owned_steps(&doc);
            assert!(
                steps.iter().any(|s| {
                    s.move_reason == Some(MoveReason::Send)
                        && s.from_zones == vec![DuelZone::Hand]
                        && s.to_zone == Some(DuelZone::GY)
                        && !s.targets_self
                }),
                "{name} must emit Hand -> GY Extra Material step (with targets_self == false), got {steps:?}"
            );
        }

        let soul_exchange = compile_card_text(
            "Immediately after this effect resolves, Tribute Summon 1 monster (and you can Tribute monsters your opponent controls even though you do not control them), but it cannot be Tributed this turn.",
            Some(CardType::SPELL),
            Some(index),
        );
        let se_steps = collect_owned_steps(&soul_exchange);
        assert!(
            se_steps.iter().any(|s| {
                s.timing == StepTiming::Resolution
                    && s.move_reason == Some(MoveReason::Tribute)
                    && s.to_zone == Some(DuelZone::GY)
            }),
            "Spell Card \"Soul Exchange\" must emit Resolution Tribute Field -> GY, got {se_steps:?}"
        );

        let gizmek_yata = compile_card_text(
            "You can Special Summon this card (from your hand) by Tributing 1 Normal Summoned/Set monster.",
            Some(CardType::MONSTER | CardType::EFFECT),
            Some(index),
        );
        let gy_steps = collect_owned_steps(&gizmek_yata);
        assert!(
            gy_steps.iter().any(|s| {
                s.move_reason == Some(MoveReason::Tribute)
                    && s.to_zone == Some(DuelZone::GY)
                    && s.from_zones
                        .iter()
                        .any(|z| matches!(z, DuelZone::Field | DuelZone::MonsterZone))
            }),
            "Gizmek Yata inherent summon must emit Tribute OnField -> GY, got {gy_steps:?}"
        );
    }

    #[test]
    fn pass_b1_critic_defects_and_mechanical_clustering_regressions() {
        use ygo_psct_core::types::{Block, CardType, TargetController};
        use ygo_psct_core::visualizer::{
            build_conjunction_playback_frames, ActionKind, MoveReason, StepTiming, SubActionDetail,
        };

        let index = CardIndex::cached_corpus_index();

        // === PART 1: ALL 8 PASS A CRITIC DEFECT FIXES ===

        // Defect #1: Super Polymerization CompanionMaterialMove preserves AllOnField on to_controller & affected_controller
        let super_poly = compile_card_text(
            "Discard 1 card; Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters from either field as Fusion Material. Neither player can activate cards or effects in response to this card's activation.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            Some(index),
        );
        let sp_steps = collect_owned_steps(&super_poly);
        assert!(
            sp_steps.iter().any(|s| {
                s.sub_detail == SubActionDetail::CompanionMaterialMove
                    && s.move_reason == Some(MoveReason::Send)
                    && s.to_zone == Some(DuelZone::GY)
                    && s.from_controller == TargetController::AllOnField
                    && s.to_controller == TargetController::AllOnField
                    && s.affected_controller == TargetController::AllOnField
            }),
            "Super Polymerization companion material step must route AllOnField symmetrically, got {sp_steps:?}"
        );

        // Defect #2: Red-Eyes Fusion & Number 39: Utopia Double merge CompanionMaterialMove + following `, and if you do,` into one simultaneous playback frame
        let red_eyes_fusion = compile_card_text(
            "Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters from your hand, Deck, or field as Fusion Material, including a \"Red-Eyes\" monster that it lists as material, and if you do, its name becomes \"Red-Eyes Black Dragon\".",
            Some(CardType::SPELL),
            Some(index),
        );
        let ref_steps = collect_owned_steps(&red_eyes_fusion);
        let ref_frames = build_conjunction_playback_frames(&ref_steps);
        assert_eq!(
            ref_frames.len(),
            1,
            "Red-Eyes Fusion must merge [Fusion Summon, CompanionMaterialMove, and if you do] into 1 simultaneous frame, got {ref_frames:?}"
        );
        assert!(
            ref_frames[0]
                .steps
                .iter()
                .any(|s| s.sub_detail == SubActionDetail::CompanionMaterialMove),
            "Red-Eyes Fusion frame 0 must contain CompanionMaterialMove"
        );
        assert_eq!(
            ref_frames[0].timeline_label, "Same time • A→B",
            "Red-Eyes Fusion frame 0 must preserve simultaneous `and if you do` timeline label, got {}",
            ref_frames[0].timeline_label
        );

        let utopia_double = compile_card_text(
            "2 Level 4 monsters\n(Quick Effect): You can detach 1 material from this card; add 1 \"Double or Nothing!\" from your Deck to your hand, then Special Summon from your Extra Deck, 1 \"Utopia\" Xyz Monster, except \"Number 39: Utopia Double\", by using this face-up card you control as material, and if you do, its ATK becomes doubled, also it cannot attack directly.",
            Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
            Some(index),
        );
        let ud_steps = collect_owned_steps(&utopia_double);
        let ud_frames = build_conjunction_playback_frames(&ud_steps);
        assert!(
            ud_frames.iter().any(|f| {
                f.steps
                    .iter()
                    .any(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                    && f.steps
                        .iter()
                        .any(|s| s.sub_detail == SubActionDetail::CompanionMaterialMove)
                    && f.steps.iter().any(|s| s.action == ActionKind::ChangeStat)
            }),
            "Number 39: Utopia Double must merge [SpecialSummon, CompanionMaterialMove, ChangeStat] in one frame, got {ud_frames:?}"
        );

        // Defect #3: Rank-Up-Magic Magical Force & The Phantom Knights' Rank-Up-Magic Requiem overlay from Field (not GY / Banished)
        for (name, desc, ct) in [
            (
                "Rank-Up-Magic Magical Force",
                "Target 1 Rank 4 Spellcaster Xyz Monster in your GY; Special Summon it (but negate its effects), then Special Summon 1 Rank 5 Spellcaster Xyz Monster from your Extra Deck, by using it as material.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
            (
                "The Phantom Knights' Rank-Up-Magic Requiem",
                "Target 1 \"The Phantom Knights\" or \"Xyz Dragon\" monster in your GY or banishment; Special Summon it, but negate its effects, then apply the following effect.\n● Choose 1 DARK Xyz Monster you control, and Special Summon 1 DARK Xyz Monster from your Extra Deck that is 1 Rank higher than it, by using it as material.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), Some(index));
            let steps = collect_owned_steps(&doc);
            assert!(
                steps.iter().any(|s| {
                    s.sub_detail == SubActionDetail::CompanionMaterialMove
                        && s.move_reason == Some(MoveReason::Attach)
                        && s.to_zone == Some(DuelZone::XyzMaterial)
                        && s.from_zones == vec![DuelZone::Field]
                }),
                "{name} must overlay from [Field] rather than GY/Banished cost target zones, got {steps:?}"
            );
        }

        // Defect #4: VIP Whale must NOT misfire Branch 3b Tribute AllOnField
        let vip_whale = compile_card_text(
            "You can Tribute additional monsters when you Tribute Summon this card face-up. If this card is Tribute Summoned: You can place VIP Counters on this card equal to the number of monsters Tributed for its Tribute Summon.",
            Some(CardType::MONSTER | CardType::EFFECT),
            Some(index),
        );
        let vw_steps = collect_owned_steps(&vip_whale);
        assert!(
            !vw_steps.iter().any(|s| {
                s.sub_detail == SubActionDetail::CompanionMaterialMove
                    && s.move_reason == Some(MoveReason::Tribute)
            }),
            "VIP Whale must not emit a spurious Branch 3b Tribute companion step, got {vw_steps:?}"
        );

        // Defect #5: Ultra Polymerization must not emit redundant [MonsterZone, Field]
        let ultra_poly = compile_card_text(
            "Pay 2000 LP; Fusion Summon 1 Fusion Monster from your Extra Deck, using 2 monsters you control as Fusion Materials.",
            Some(CardType::SPELL),
            Some(index),
        );
        let up_steps = collect_owned_steps(&ultra_poly);
        let up_mat = up_steps
            .iter()
            .find(|s| s.sub_detail == SubActionDetail::CompanionMaterialMove)
            .expect("Ultra Polymerization must emit Fusion Material companion step");
        assert!(
            !(up_mat.from_zones.contains(&DuelZone::MonsterZone)
                && up_mat.from_zones.contains(&DuelZone::Field)),
            "Ultra Polymerization must deduplicate [MonsterZone, Field], got {:?}",
            up_mat.from_zones
        );

        // Defect #6: Necro Fusion, Fallen of Albaz, Fusion Destiny emit Fusion Material companion moves despite trailing prohibitions / End-Phase Destroy
        let necro_fusion = compile_card_text(
            "Fusion Summon 1 Fusion Monster from your Extra Deck, by banishing Fusion Materials mentioned on it from your GY face-down, but it cannot attack this turn.",
            Some(CardType::TRAP),
            Some(index),
        );
        let nf_steps = collect_owned_steps(&necro_fusion);
        assert!(
            nf_steps.iter().any(|s| {
                s.sub_detail == SubActionDetail::CompanionMaterialMove
                    && s.move_reason == Some(MoveReason::Banish)
                    && s.from_zones.contains(&DuelZone::GY)
                    && s.to_zone == Some(DuelZone::Banished)
            }),
            "Necro Fusion must emit Banish GY -> Banished companion step despite trailing prohibition, got {nf_steps:?}"
        );

        let albaz = compile_card_text(
            "If this card is Normal or Special Summoned (except during the Damage Step): You can discard 1 card; Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters on either field as Fusion Material, including this card, but you cannot use other monsters you control as Fusion Material.",
            Some(CardType::MONSTER | CardType::EFFECT),
            Some(index),
        );
        let albaz_steps = collect_owned_steps(&albaz);
        assert!(
            albaz_steps.iter().any(|s| {
                s.sub_detail == SubActionDetail::CompanionMaterialMove
                    && s.move_reason == Some(MoveReason::Send)
                    && s.to_zone == Some(DuelZone::GY)
                    && s.from_controller == TargetController::AllOnField
            }),
            "Fallen of Albaz must emit Fusion Material companion step despite trailing `but you cannot`, got {albaz_steps:?}"
        );

        let fusion_destiny = compile_card_text(
            "Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters from your hand or Deck as Fusion Material, including a \"Destiny HERO\" monster that it lists as material, but destroy it during the End Phase of the next turn.",
            Some(CardType::SPELL),
            Some(index),
        );
        let fd_steps = collect_owned_steps(&fusion_destiny);
        assert!(
            fd_steps.iter().any(|s| {
                s.sub_detail == SubActionDetail::CompanionMaterialMove
                    && s.move_reason == Some(MoveReason::Send)
                    && s.from_zones.contains(&DuelZone::Hand)
                    && s.from_zones.contains(&DuelZone::Deck)
                    && s.to_zone == Some(DuelZone::GY)
            }),
            "Fusion Destiny must emit Hand/Deck -> GY Fusion Material step despite trailing End-Phase Destroy, got {fd_steps:?}"
        );

        // Defect #7: Metamorphortress parenthetical-only sub-clause sets `is_parenthetical_only == true`
        let meta_card = index
            .get_card(43959432)
            .expect("Metamorphortress in corpus");
        let metamorphortress =
            compile_card_text(&meta_card.desc, Some(meta_card.card_type), Some(index));
        let has_paren_only = metamorphortress.monster_blocks.iter().any(|b| match b {
            Block::NumberedEffect {
                sentences,
                trailing_sentences,
                ..
            } => sentences
                .iter()
                .chain(trailing_sentences.iter())
                .flat_map(|s| s.resolution.sub_clauses.iter())
                .any(|sub| sub.is_parenthetical_only),
            _ => false,
        });
        assert!(
            has_paren_only,
            "Metamorphortress must mark `(This card is also still a Trap Card.)` as is_parenthetical_only, got {:?}",
            metamorphortress.monster_blocks
        );

        // Defect #8: Tatsunoko & Odd-Eyes Fusion material extension + companion steps
        let tatsunoko = compile_card_text(
            "1 Tuner + 1+ non-Tuner monsters\nIf this Synchro Summoned monster would be used as a Synchro Material, 1 monster in your hand can be used as 1 of the other materials. Unaffected by other monsters' effects.",
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::TUNER | CardType::EFFECT),
            Some(index),
        );
        let tat_steps = collect_owned_steps(&tatsunoko);
        assert!(
            tat_steps.iter().any(|s| {
                s.sub_detail == SubActionDetail::CompanionMaterialMove
                    && s.move_reason == Some(MoveReason::Send)
                    && s.from_zones == vec![DuelZone::Hand]
                    && s.to_zone == Some(DuelZone::GY)
            }),
            "Tatsunoko must emit Hand -> GY Extra Material step, got {tat_steps:?}"
        );

        let odd_eyes_fusion = compile_card_text(
            "Fusion Summon 1 Dragon Fusion Monster from your Extra Deck, using monsters from your hand or field as Fusion Materials. If your opponent controls 2 or more monsters and you control no monsters, you can also use up to 2 \"Odd-Eyes\" monsters in your Extra Deck as Fusion Materials.",
            Some(CardType::SPELL),
            Some(index),
        );
        let oef_steps = collect_owned_steps(&odd_eyes_fusion);
        assert!(
            oef_steps.iter().any(|s| {
                s.sub_detail == SubActionDetail::CompanionMaterialMove
                    && s.move_reason == Some(MoveReason::Send)
                    && s.from_zones.contains(&DuelZone::ExtraDeck)
                    && s.to_zone == Some(DuelZone::GY)
            }),
            "Odd-Eyes Fusion must emit ExtraDeck -> GY Fusion Material extension step, got {oef_steps:?}"
        );

        // === PART 2: PASS B1 CLUSTERS #2, #6, #8, #9, #10 ===

        // Cluster #2: Conjunctive multi-controller targets emit distinct Target steps (SelfControl + OpponentControl)
        for (name, desc, ct) in [
            (
                "Book of Life",
                "Target 1 Zombie monster in your GY and 1 monster in your opponent's GY; Special Summon the first target, also banish the second target.",
                CardType::SPELL,
            ),
            (
                "Graydle Impact",
                "You can target 1 other \"Graydle\" card you control and 1 card your opponent controls; destroy them.",
                CardType::SPELL | CardType::CONTINUOUS,
            ),
            (
                "Promethean Princess, Bestower of Flames",
                "2+ Effect Monsters\nIf a monster(s) is Special Summoned to your opponent's field while this card is in your GY (except during the Damage Step): You can target 1 FIRE monster you control and 1 monster your opponent controls; destroy them, and if you do, Special Summon this card.",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), Some(index));
            let steps = collect_owned_steps(&doc);
            let target_steps: Vec<_> = steps
                .iter()
                .filter(|s| s.timing == StepTiming::Target)
                .collect();
            assert!(
                target_steps
                    .iter()
                    .any(|s| s.from_controller == TargetController::SelfControl)
                    && target_steps
                        .iter()
                        .any(|s| s.from_controller == TargetController::OpponentControl),
                "{name} must emit distinct SelfControl and OpponentControl Target steps, got {target_steps:?}"
            );
        }

        // Cluster #10: Unpossessed banished & `"in any GY(s)"` resolve to TargetController::Either
        for (name, desc, ct) in [
            (
                "Leviair the Sea Dragon",
                "2 Level 3 monsters\nOnce per turn: You can detach 1 material from this card, then target 1 banished Level 4 or lower monster; Special Summon that target to your field.",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            ),
            (
                "Maliss <Q> White Binder",
                "2+ monsters, including a \"Maliss\" monster\nIf this card is Special Summoned: You can target up to 3 cards in any GY(s); banish them.",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), Some(index));
            let steps = collect_owned_steps(&doc);
            assert!(
                steps.iter().any(|s| {
                    s.timing == StepTiming::Target
                        && s.from_controller == TargetController::Either
                }),
                "{name} must resolve Target step controller to Either, got {steps:?}"
            );
        }

        // Cluster #6: Swallow's Nest & Marshmao☆Yummy do not leak Field into Special Summon from_zones
        let swallows_nest = compile_card_text(
            "Tribute 1 face-up Winged Beast monster; Special Summon 1 Winged Beast monster from your Deck with the same Level the Tributed monster had on the field.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            Some(index),
        );
        let sn_ss = collect_owned_steps(&swallows_nest)
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Swallow's Nest must emit SpecialSummon");
        assert_eq!(
            sn_ss.from_zones,
            vec![DuelZone::Deck],
            "Swallow's Nest Special Summon must source strictly from [Deck] without Field leak"
        );

        let marshmao = compile_card_text(
            "If you control no monsters, or all monsters you control are LIGHT Beast monsters: You can Special Summon this card from your hand.",
            Some(CardType::MONSTER | CardType::EFFECT),
            Some(index),
        );
        let mm_ss = collect_owned_steps(&marshmao)
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Marshmao☆Yummy must emit SpecialSummon");
        assert_eq!(
            mm_ss.from_zones,
            vec![DuelZone::Hand],
            "Marshmao☆Yummy Special Summon must source strictly from [Hand] without Field leak"
        );

        // Cluster #8: Fateful Hour & Buster Blader, the Destruction Swordmaster resolve GY target (not Field)
        let fateful_hour = compile_card_text(
            "Target 1 monster that cannot be Normal Summoned/Set in either GY; Special Summon it.",
            Some(CardType::TRAP),
            Some(index),
        );
        let fh_steps = collect_owned_steps(&fateful_hour);
        assert!(
            fh_steps.iter().any(|s| {
                s.timing == StepTiming::Target
                    && s.from_zones == vec![DuelZone::GY]
                    && s.from_controller == TargetController::Either
            }),
            "Fateful Hour must target [GY] with Either controller across intervening relative clause, got {fh_steps:?}"
        );

        let buster_blader = compile_card_text(
            "If a monster(s) your opponent controls is destroyed by battle or card effect and sent to the GY: You can target 1 of those destroyed monsters; equip it to this card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            Some(index),
        );
        let bb_steps = collect_owned_steps(&buster_blader);
        assert!(
            bb_steps.iter().any(|s| {
                s.timing == StepTiming::Target
                    && s.from_zones == vec![DuelZone::GY]
                    && s.from_controller == TargetController::OpponentControl
            }),
            "Buster Blader must propagate trigger GY destination onto anaphoric target, got {bb_steps:?}"
        );

        // Cluster #9: Wind-Up Rabbit & Farfa synthesize Banished -> MonsterZone delayed return merged into playback frame
        for (name, desc, ct) in [
            (
                "Wind-Up Rabbit",
                "(Quick Effect): You can target 1 \"Wind-Up\" monster you control; banish it until your next Standby Phase.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Farfa, Malebranche of the Burning Abyss",
                "If this card is sent to the GY: You can target 1 monster on the field; banish it until the End Phase.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), Some(index));
            let steps = collect_owned_steps(&doc);
            assert!(
                steps.iter().any(|s| {
                    s.move_reason == Some(MoveReason::Banish)
                        && s.sub_detail == SubActionDetail::TemporaryBanishUntilEndPhase
                }),
                "{name} must emit TemporaryBanishUntilEndPhase banish step, got {steps:?}"
            );
            assert!(
                steps.iter().any(|s| {
                    s.sub_detail == SubActionDetail::TemporaryBanishReturn
                        && s.move_reason == Some(MoveReason::Return)
                        && s.from_zones == vec![DuelZone::Banished]
                        && s.to_zone == Some(DuelZone::MonsterZone)
                }),
                "{name} must emit TemporaryBanishReturn Banished -> MonsterZone delayed return step, got {steps:?}"
            );
            let frames = build_conjunction_playback_frames(&steps);
            assert!(
                frames.iter().any(|f| {
                    f.steps
                        .iter()
                        .any(|s| s.sub_detail == SubActionDetail::TemporaryBanishUntilEndPhase)
                        && f.steps
                            .iter()
                            .any(|s| s.sub_detail == SubActionDetail::TemporaryBanishReturn)
                }),
                "{name} must merge temporary banish and TemporaryBanishReturn into one playback frame, got {frames:?}"
            );
        }
    }

    #[test]
    fn pass_b2_critic_fixes_rnr_spans_temp_banish_and_companion_order() {
        use ygo_psct_core::types::TargetController;
        use ygo_psct_core::visualizer::{build_conjunction_playback_frames, VisualStep};

        let index = CardIndex::cached_corpus_index();

        // Defect #1a: Right-node-raising propagation (`Vendread Revolution` c2287848):
        // bare preceding conjunct inherits trailing `"in your GY"` instead of defaulting to Field/AllOnField.
        let vendread_doc = compile_card_text(
            "Discard 1 card, then target 1 \"Vendread\" monster and 1 Ritual Spell in your GY; Special Summon that monster in Defense Position, and if you do, add that Ritual Spell to your hand. You can only activate 1 \"Vendread Revolution\" per turn.",
            Some(CardType::TRAP),
            Some(index),
        );
        let vendread_targets: Vec<VisualStep> = collect_owned_steps(&vendread_doc)
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .collect();
        assert_eq!(
            vendread_targets.len(),
            1,
            "Vendread Revolution must NOT split shared-GY conjuncts across Field/AllOnField, got {vendread_targets:?}"
        );
        assert_eq!(vendread_targets[0].from_zones, vec![DuelZone::GY]);
        assert_eq!(
            vendread_targets[0].from_controller,
            TargetController::SelfControl
        );

        // Defect #1b: Post-target `declare` termination (`Falling Current` c26099457, `Surprise Fusion` c35167375)
        for (name, desc, ct) in [
            (
                "Falling Current",
                "Target 1 face-up monster you control and declare a Level from 1 to 3; it becomes that Level.",
                CardType::TRAP,
            ),
            (
                "Surprise Fusion",
                "Target 1 monster you control and declare 1 Monster Type; Fusion Summon 1 Fusion Monster from your Extra Deck, using monsters you control as material, including that target, and it is treated as the declared Type.",
                CardType::SPELL,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), Some(index));
            let targets: Vec<VisualStep> = collect_owned_steps(&doc)
                .into_iter()
                .filter(|s| s.timing == StepTiming::Target)
                .collect();
            assert_eq!(
                targets.len(),
                1,
                "{name} must stop target-split scanning before post-target `declare`, got {targets:?}"
            );
            assert_eq!(targets[0].from_controller, TargetController::SelfControl);
        }

        // Defect #1c: Disjunctive `, or target` splitting (`Goblin Biker Grand Crisis` c15094540)
        let goblin_doc = compile_card_text(
            "Target 1 \"Goblin\" monster in your GY, or target 1 monster in your opponent's GY if you control a \"Goblin\" Xyz Monster; banish it.",
            Some(CardType::TRAP),
            Some(index),
        );
        let goblin_targets: Vec<VisualStep> = collect_owned_steps(&goblin_doc)
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .collect();
        assert_eq!(
            goblin_targets.len(),
            2,
            "Goblin Biker Grand Crisis must split disjunctive `, or target` branches independently, got {goblin_targets:?}"
        );
        assert!(
            goblin_targets
                .iter()
                .any(|s| s.from_zones == vec![DuelZone::GY]
                    && s.from_controller == TargetController::SelfControl)
                && goblin_targets.iter().any(|s| s.from_zones == vec![DuelZone::GY]
                    && s.from_controller == TargetController::OpponentControl),
            "Goblin Biker Grand Crisis targets must carry SelfControl GY and OpponentControl GY separately, got {goblin_targets:?}"
        );

        // Defect #2: Per-conjunct span clamping & `subject_label` (`Promethean Princess, Bestower of Flames` c2772337)
        let princess_desc = "If a monster(s) is Special Summoned to your opponent's field while this card is in your GY (except during the Damage Step): You can target 1 FIRE monster you control and 1 monster your opponent controls; destroy them, and if you do, Special Summon this card.";
        let princess_doc = compile_card_text(
            princess_desc,
            Some(CardType::MONSTER | CardType::LINK | CardType::EFFECT),
            Some(index),
        );
        let princess_targets: Vec<VisualStep> = collect_owned_steps(&princess_doc)
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .collect();
        assert_eq!(
            princess_targets.len(),
            2,
            "Promethean Princess must split into 2 controller-distinct targets, got {princess_targets:?}"
        );
        assert!(
            !princess_targets[1].subject_label.contains("FIRE"),
            "Second conjunct subject_label must be clamped to its own span (not prefix from conjunct 0), got {:?}",
            princess_targets[1].subject_label
        );
        assert!(
            princess_targets[1]
                .subject_label
                .contains("opponent controls"),
            "Second conjunct subject_label must describe the opponent target, got {:?}",
            princess_targets[1].subject_label
        );

        // Defect #3: `PSY-Framelord Omega` (c74586817) emits both MonsterZone (Self) and Hand (Opponent) returns
        let omega_doc = compile_card_text(
            "1 Tuner + 1+ non-Tuner monsters\nOnce per turn, during the Main Phase (Quick Effect): You can banish both this face-up card from the field and 1 random card from your opponent's hand, face-up, until your next Standby Phase.",
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
            Some(index),
        );
        let omega_steps = collect_owned_steps(&omega_doc);
        let omega_returns: Vec<&VisualStep> = omega_steps
            .iter()
            .filter(|s| s.sub_detail == SubActionDetail::TemporaryBanishReturn)
            .collect();
        assert!(
            omega_returns.iter().any(|s| {
                s.from_zones == vec![DuelZone::Banished]
                    && s.to_zone == Some(DuelZone::MonsterZone)
                    && s.to_controller == TargetController::SelfControl
            }) && omega_returns.iter().any(|s| {
                s.from_zones == vec![DuelZone::Banished]
                    && s.to_zone == Some(DuelZone::Hand)
                    && s.to_controller == TargetController::OpponentControl
            }),
            "PSY-Framelord Omega must emit TemporaryBanishReturn to both Self MonsterZone and Opponent Hand, got {omega_returns:?}"
        );

        // Defect #4: Permanent banish followed by `", and until the End Phase, ..."` must NOT become TemporaryBanishUntilEndPhase
        let perm_banish_doc = compile_card_text(
            "Target 1 monster your opponent controls; banish it, and until the End Phase, this card gains 500 ATK.",
            Some(CardType::MONSTER | CardType::EFFECT),
            Some(index),
        );
        let perm_steps = collect_owned_steps(&perm_banish_doc);
        assert!(
            perm_steps.iter().any(|s| {
                s.move_reason == Some(MoveReason::Banish)
                    && s.sub_detail != SubActionDetail::TemporaryBanishUntilEndPhase
            }),
            "Permanent banish followed by `, and until the End Phase` must not be tagged TemporaryBanishUntilEndPhase, got {perm_steps:?}"
        );
        assert!(
            !perm_steps
                .iter()
                .any(|s| s.sub_detail == SubActionDetail::TemporaryBanishReturn),
            "Permanent banish followed by `, and until the End Phase` must not synthesize TemporaryBanishReturn, got {perm_steps:?}"
        );

        // Defect #5: `Fusion Destiny` (c52947044) inserts Fusion Material companion at `fusion_idx + 1` (Frame 0),
        // keeping End Phase Destroy in a subsequent frame.
        let fusion_destiny_doc = compile_card_text(
            "Fusion Summon 1 Fusion Monster from your Extra Deck that lists a \"Destiny HERO\" monster as material, using monsters from your hand or Deck as Fusion Material, but destroy it during the End Phase of the next turn, also for the rest of this turn after this card resolves, you cannot Special Summon monsters, except DARK \"HERO\" monsters. You can only activate 1 \"Fusion Destiny\" per turn.",
            Some(CardType::SPELL),
            Some(index),
        );
        let fd_steps = collect_owned_steps(&fusion_destiny_doc);
        let fd_frames = build_conjunction_playback_frames(&fd_steps);
        assert!(
            fd_frames.len() >= 2,
            "Fusion Destiny must separate Fusion Summon + Materials from End Phase Destroy, got {fd_frames:?}"
        );
        assert!(
            fd_frames[0]
                .steps
                .iter()
                .any(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                && fd_frames[0]
                    .steps
                    .iter()
                    .any(|s| s.sub_detail == SubActionDetail::CompanionMaterialMove)
                && !fd_frames[0]
                    .steps
                    .iter()
                    .any(|s| s.move_reason == Some(MoveReason::Destroy)),
            "Fusion Destiny Frame 0 must merge Fusion Summon + CompanionMaterialMove without End Phase Destroy, got {:?}",
            fd_frames[0]
        );
        assert!(
            fd_frames[1..].iter().any(|f| f
                .steps
                .iter()
                .any(|s| s.move_reason == Some(MoveReason::Destroy))),
            "Fusion Destiny must keep End Phase Destroy in a later frame, got {fd_frames:?}"
        );
    }

    #[test]
    fn pass_b2_board_aura_overhaul_representatives() {
        let index = CardIndex::cached_corpus_index();
        let aura_zones = |desc: &str, ct: CardType| -> Vec<DuelZone> {
            let doc = compile_card_text(desc, Some(ct), Some(index));
            ygo_psct_core::board_aura::extract_board_aura_state(
                Some(&doc),
                None,
                &[],
                Some(ct),
                (0, 0),
            )
            .aura_scope_zones
        };

        // Rank #1: FP OnField pruning (`Photon Crusher`, `Hero Flash!!`)
        for (name, desc, ct) in [
            (
                "Photon Crusher",
                "If this card attacks, it is changed to Defense Position at the end of the Damage Step.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Hero Flash!!",
                "Banish \"H - Heated Heart\", \"E - Emergency Call\", \"R - Righteous Justice\", and \"O - Oversoul\" from your GY; Special Summon 1 \"Elemental HERO\" Normal Monster from your Deck. \"Elemental HERO\" Normal Monsters you currently control can attack directly this turn.",
                CardType::SPELL,
            ),
        ] {
            let z = aura_zones(desc, ct);
            assert!(
                !z.contains(&DuelZone::MonsterZone)
                    && !z.contains(&DuelZone::SpellTrapZone)
                    && !z.contains(&DuelZone::Field),
                "{name} must NOT emit false-positive OnField aura, got {z:?}"
            );
        }

        // Continuous Xyz-material `ChangeStat` grants (`Raidraptor - Brave Strix`,
        // `Springans Captain Sargas`, `QQ Enneagon`, `Great Mammoth of the Netherworld`,
        // `Purrely Delicious Memory`) consistently emit `DuelZone::MonsterZone` aura scope.
        let brave_strix = aura_zones(
            "2 Level 4 monsters\nYou can only use 1 of the following effects of \"Raidraptor - Brave Strix\" per turn, and only once that turn.\n● You can detach 1 material from this card; Set 1 \"Raidraptor\" Spell/Trap directly from your Deck.\n● If this card has a Winged Beast monster as material: You can detach 1 material from this card; add 1 \"Rank-Up-Magic\" Spell from your Deck to your hand.\nA \"Raidraptor\" Xyz Monster that has this card as material gains this effect.\n● This card gains 100 ATK for each material attached to it.",
            CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
        );
        assert!(
            brave_strix.contains(&DuelZone::MonsterZone),
            "Raidraptor - Brave Strix continuous Xyz-material stat boost should emit MonsterZone aura consistently, got {brave_strix:?}"
        );

        // Rank #2: Attack locks (`Brotherhood of the Fire Fist - Spirit`)
        let ff_spirit = aura_zones(
            "Cannot be used as Synchro Material, except for the Synchro Summon of a Beast-Warrior monster. When this card is Normal Summoned: You can target 1 Level 3 FIRE monster with 200 or less DEF in your GY; Special Summon that target in Defense Position, its effects are negated, also monsters you control cannot attack for the rest of this turn, except Beast-Warrior monsters. You can only use this effect of \"Brotherhood of the Fire Fist - Spirit\" once per turn.",
            CardType::MONSTER | CardType::TUNER | CardType::EFFECT,
        );
        assert!(
            ff_spirit.contains(&DuelZone::MonsterZone),
            "Brotherhood of the Fire Fist - Spirit must emit MonsterZone aura for field-wide attack lock, got {ff_spirit:?}"
        );

        // Rank #3: Mutual battle protection (`Silhouhatte Rabbit`) & count-limited protection (`Dream Shark`)
        for (name, desc, ct) in [
            (
                "Silhouhatte Rabbit",
                "2 Effect Monsters\nCannot be used as Link Material the turn it is Link Summoned. If this card is Link Summoned: You can Set 1 Continuous Trap from your Deck with an effect that Special Summons itself as a monster. If this card battles a monster, neither can be destroyed by that battle. You can only use this effect of \"Silhouhatte Rabbit\" once per turn.",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            ),
            (
                "Dream Shark",
                "You take no battle damage from attacks involving this card. The first time this card would be destroyed by battle each turn, it is not destroyed.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            let z = aura_zones(desc, ct);
            assert!(
                z.contains(&DuelZone::MonsterZone),
                "{name} must emit MonsterZone aura for mutual/count battle protection, got {z:?}"
            );
        }

        // Rank #6: Non-field auras (`Penalty Game!` -> [Deck, Hand], `Witch of the White Forest` -> ExtraDeck)
        let penalty = aura_zones(
            "When your opponent has 4 cards in their hand and no cards on their field: Activate 1 of these effects.\n● Your opponent cannot draw during their next Draw Phase.\n● Your opponent cannot activate Spell/Trap Cards this turn.",
            CardType::TRAP,
        );
        assert!(
            penalty.contains(&DuelZone::Deck) && penalty.contains(&DuelZone::Hand),
            "Penalty Game! must emit Deck & Hand aura for draw lock, got {penalty:?}"
        );
        let witch = aura_zones(
            "You can target 1 face-up monster on the field; negate its effects until the end of this turn, also you cannot Special Summon DARK monsters from the Extra Deck for the rest of this turn.",
            CardType::SPELL,
        );
        assert!(
            witch.contains(&DuelZone::ExtraDeck),
            "Witch of the White Forest must emit ExtraDeck aura for filtered Extra Deck lock, got {witch:?}"
        );

        // Rank #7: Lingering column S/T negate (`Infinite Impermanence`) & field activation lock (`Rite of Aramesir`)
        let imperm = aura_zones(
            "Target 1 face-up monster your opponent controls; negate its effects (until the end of this turn), then, if this card was Set before activation and is on the field at resolution, for the rest of this turn all other Spell/Trap effects in this column are negated. If you control no cards, you can activate this card from your hand.",
            CardType::TRAP,
        );
        assert!(
            imperm.contains(&DuelZone::SpellTrapZone),
            "Infinite Impermanence must emit SpellTrapZone aura for lingering column S/T negate, got {imperm:?}"
        );
        let rite = aura_zones(
            "If you control no \"Adventurer Token\": Special Summon 1 \"Adventurer Token\" (Fairy/EARTH/Level 4/ATK 2000/DEF 2000), then if you do not control \"Fateful Adventure\", you can place 1 \"Fateful Adventure\" from your Deck face-up in your Spell & Trap Zone. You cannot activate the effects of monsters on the field the turn you activate this card, except Special Summoned monsters'. You can only activate 1 \"Rite of Aramesir\" per turn.",
            CardType::SPELL,
        );
        assert!(
            rite.contains(&DuelZone::MonsterZone) || rite.contains(&DuelZone::Field),
            "Rite of Aramesir must emit OnField aura for field-only monster activation lock, got {rite:?}"
        );

        // Rank #8: Lingering field-wide stat aura (`Tearlaments Scream`)
        let scream = aura_zones(
            "If a monster is Normal or Special Summoned, and you control a \"Tearlaments\" monster or \"Visas Starfrost\" (except during the Damage Step): You can send the top 3 cards of your Deck to the GY, also, for the rest of this turn, all monsters your opponent controls lose 500 ATK. If this card is sent to the GY by card effect: You can add 1 \"Tearlaments\" Trap from your Deck to your hand. You can only use each effect of \"Tearlaments Scream\" once per turn.",
            CardType::SPELL | CardType::CONTINUOUS,
        );
        assert!(
            scream.contains(&DuelZone::MonsterZone),
            "Tearlaments Scream must emit MonsterZone aura for lingering opponent-field ATK loss, got {scream:?}"
        );

        // Rank #9: Inline equip stat grant (`Fiendsmith's Requiem`)
        let requiem = aura_zones(
            "1 non-Link LIGHT Fiend monster\nYou can only Special Summon \"Fiendsmith's Requiem(s)\" once per turn. During the Main Phase (Quick Effect): You can Tribute this card; Special Summon 1 \"Fiendsmith\" monster from your hand or Deck. You can target 1 non-Link LIGHT Fiend monster you control; equip this card from your field or GY to that monster you control as an Equip Spell that gives it 600 ATK. You can only use this effect of \"Fiendsmith's Requiem\" once per turn.",
            CardType::MONSTER | CardType::LINK | CardType::EFFECT,
        );
        assert!(
            requiem.contains(&DuelZone::MonsterZone),
            "Fiendsmith's Requiem must emit MonsterZone aura for inline Equip Spell ATK grant, got {requiem:?}"
        );
    }

    #[test]
    fn pass_b3a_critic_defect_regressions() {
        use ygo_psct_core::board_aura::extract_board_aura_state;
        use ygo_psct_core::types::{CardType, ConjunctionKind};
        use ygo_psct_core::visualizer::{DuelZone, StepTiming, SubActionDetail};

        let aura_zones = |desc: &str, ct: CardType| -> Vec<DuelZone> {
            let doc = compile_card_text(desc, Some(ct), None);
            let steps: Vec<_> = doc.all_visual_steps().into_iter().cloned().collect();
            extract_board_aura_state(Some(&doc), None, &steps, Some(ct), (0, steps.len()))
                .aura_scope_zones
        };

        // Critic #1: TemporaryBanishUntilEndPhase tail_bound & ordinal "2nd End Phase"
        for (name, desc, ct) in [
            (
                "Interdimensional Matter Transporter",
                "Target 1 face-up monster you control; banish that target until the End Phase.",
                CardType::TRAP,
            ),
            (
                "Galaxy-Eyes Photon Change Dragon",
                "During the Main Phase (Quick Effect): You can banish this card that was Special Summoned this turn until the End Phase.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Catalyst Field",
                "Once per turn: You can target 1 card your opponent controls; banish 1 Gemini monster you control, that is treated as an Effect Monster and has gained its effects, until your opponent's End Phase, and if you do, destroy that card.",
                CardType::SPELL | CardType::FIELD,
            ),
            (
                "Performapal Turn Trooper",
                "You can Tribute this card; banish all monsters your opponent controls until your opponent's 2nd End Phase.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let steps = doc.all_visual_steps();
            assert!(
                steps
                    .iter()
                    .any(|s| s.sub_detail == SubActionDetail::TemporaryBanishUntilEndPhase),
                "{name} must emit TemporaryBanishUntilEndPhase, got {steps:?}"
            );
            assert!(
                steps
                    .iter()
                    .any(|s| s.sub_detail == SubActionDetail::TemporaryBanishReturn),
                "{name} must emit paired TemporaryBanishReturn, got {steps:?}"
            );
        }

        // Critic #3: Persistent summon-method protection auras emit MonsterZone, while single-card
        // base-stat setters (`Gladiator Beast Laquari`) do not.
        for (name, desc, ct, expect_on_field) in [
            (
                "Mannadium Prime-Heart",
                "1+ Tuners + 1 LIGHT monster\nIf this card was Synchro Summoned using a \"Mannadium\" Tuner as material, your opponent cannot target it with card effects.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                true,
            ),
            (
                "Reptilianne Melusine",
                "1 Reptile Tuner + 1+ non-Tuner monsters\nIf this card was Synchro Summoned using only Reptile monsters as material, it cannot be destroyed by battle or card effects.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                true,
            ),
            (
                "Gladiator Beast Laquari",
                "If this card was Special Summoned by the effect of a \"Gladiator Beast\" monster, its original ATK becomes 2100.",
                CardType::MONSTER | CardType::EFFECT,
                false,
            ),
        ] {
            let zones = aura_zones(desc, ct);
            let has_on_field = zones.iter().any(|z| {
                matches!(
                    z,
                    DuelZone::MonsterZone | DuelZone::Field | DuelZone::SpellTrapZone
                )
            });
            assert_eq!(has_on_field, expect_on_field, "{name} aura_scope_zones={zones:?}");
        }

        // Critic #4: "must attack" subject plurality — single-card Karakuri is NOT a field-wide attack lock,
        // while plural "All monsters your opponent controls must attack, if able." IS.
        let karakuri_aura = aura_zones(
            "This card must attack if able. When this face-up Attack Position card is selected as an attack target, change it to Defense Position.",
            CardType::MONSTER | CardType::EFFECT,
        );
        assert!(
            karakuri_aura.is_empty(),
            "Karakuri single-card 'This card must attack if able.' must NOT emit field-wide aura, got {karakuri_aura:?}"
        );

        let all_attack_aura = aura_zones(
            "All monsters your opponent controls must attack, if able.",
            CardType::TRAP | CardType::CONTINUOUS,
        );
        assert!(
            all_attack_aura.contains(&DuelZone::MonsterZone),
            "Plural 'All monsters your opponent controls must attack, if able.' must emit MonsterZone aura, got {all_attack_aura:?}"
        );

        // Critic #5: Disjunctive ", or target" branch start has `is_disjunctive == true` and `conjunction == None`.
        let goblin = compile_card_text(
            "Target 1 \"Goblin\" monster you control and 1 monster your opponent controls, or target 1 \"Goblin\" Xyz Monster you control and 1 Spell/Trap your opponent controls; attach them to it.",
            Some(CardType::TRAP),
            None,
        );
        let target_steps: Vec<_> = goblin
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .collect();
        assert!(
            target_steps.len() >= 4,
            "Goblin Biker Grand Crisis should expand 4 target segments, got {target_steps:?}"
        );
        assert_eq!(
            target_steps[1].conjunction,
            Some(ConjunctionKind::And),
            "Second target in first branch must be conjunctive And"
        );
        assert!(
            target_steps[2].is_disjunctive && target_steps[2].conjunction.is_none(),
            "Start of ', or target' branch must have is_disjunctive=true and conjunction=None, got {:?}",
            target_steps[2]
        );
        assert_eq!(
            target_steps[3].conjunction,
            Some(ConjunctionKind::And),
            "Second target in second branch must be conjunctive And"
        );
    }

    #[test]
    fn pass_b3a_compiler_cluster_regressions() {
        use ygo_psct_core::board_aura::extract_board_aura_state;
        use ygo_psct_core::types::{CardType, TargetController};
        use ygo_psct_core::visualizer::{DuelZone, MoveReason, StepTiming};

        let aura_zones = |_name: &str, desc: &str, ct: CardType| -> Vec<DuelZone> {
            let doc = compile_card_text(desc, Some(ct), None);
            let steps: Vec<_> = doc.all_visual_steps().into_iter().cloned().collect();
            extract_board_aura_state(Some(&doc), None, &steps, Some(ct), (0, steps.len()))
                .aura_scope_zones
        };

        // 1. Aura clusters: lingering negate, max-field floodgate, non-Tuner, Fusion sub,
        //    field piercing, twice-per-turn protection, cannot be attacked, state-conditioned battle prot,
        //    continuous field monster activation lock.
        assert!(
            aura_zones(
                "Called by the Grave",
                "Target 1 monster in your opponent's GY; banish it, and if you do, until the end of the next turn, its effects are negated, as well as the activated effects and effects on the field of monsters with the same original name.",
                CardType::SPELL | CardType::QUICKPLAY,
            )
            .contains(&DuelZone::MonsterZone),
            "Called by the Grave must project MonsterZone aura"
        );
        assert!(
            aura_zones(
                "Spatial Collapse",
                "You can only activate this card if both you and your opponent each have 5 or less cards on the field. The maximum number of cards each player can have on the field is 5.",
                CardType::TRAP | CardType::CONTINUOUS,
            )
            .contains(&DuelZone::MonsterZone),
            "Spatial Collapse must project OnField aura"
        );
        assert!(
            aura_zones(
                "Phantom King Hydride",
                "If you use this card you control for a Synchro Summon, you can treat it as a non-Tuner monster.",
                CardType::MONSTER | CardType::TUNER | CardType::EFFECT,
            )
            .contains(&DuelZone::MonsterZone),
            "Phantom King Hydride must project MonsterZone aura"
        );
        let fusion_sub = aura_zones(
            "Fusion Parasite",
            "You can substitute this card for any 1 Fusion Material Monster, but the other Fusion Material Monster(s) must be correct.",
            CardType::MONSTER | CardType::EFFECT,
        );
        assert!(
            fusion_sub.contains(&DuelZone::Hand)
                && fusion_sub.contains(&DuelZone::MonsterZone)
                && fusion_sub.contains(&DuelZone::GY),
            "Fusion Parasite must project Hand/MonsterZone/GY aura, got {fusion_sub:?}"
        );
        assert!(
            aura_zones(
                "Infernity Dwarf",
                "While you have no cards in your hand, if a monster you control attacks a Defense Position monster, inflict piercing battle damage to your opponent.",
                CardType::MONSTER | CardType::EFFECT,
            )
            .contains(&DuelZone::MonsterZone),
            "Infernity Dwarf must project MonsterZone aura"
        );
        assert!(
            aura_zones(
                "Assault Blackwing - Sayo the Rain Hider",
                "1 Tuner + 1 non-Tuner monster\nTwice per turn, this card cannot be destroyed by battle.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            )
            .contains(&DuelZone::MonsterZone),
            "Assault Blackwing - Sayo must project MonsterZone aura"
        );
        assert!(
            aura_zones(
                "Solar Flare Dragon",
                "While you control another Pyro-Type monster, this card cannot be attacked.",
                CardType::MONSTER | CardType::EFFECT,
            )
            .contains(&DuelZone::MonsterZone),
            "Solar Flare Dragon must project MonsterZone aura"
        );
        assert!(
            aura_zones(
                "Gouki Guts",
                "This Defense Position card cannot be destroyed by battle.",
                CardType::MONSTER | CardType::EFFECT,
            )
            .contains(&DuelZone::MonsterZone),
            "Gouki Guts state-conditioned battle protection must project MonsterZone aura"
        );
        assert!(
            aura_zones(
                "Crimson Blader/Assault Mode",
                "Your opponent cannot activate the effects of Level 5 or higher monsters Special Summoned from the Extra Deck.",
                CardType::MONSTER | CardType::EFFECT,
            )
            .contains(&DuelZone::MonsterZone),
            "Crimson Blader/Assault Mode field activation lock must project MonsterZone aura"
        );

        // 2. Cost clusters: draw-trigger reveal from Hand (not Deck) & period-delimited modal detach cost.
        let wills = compile_card_text(
            "When you draw this card: You can reveal it; Special Summon it from your hand.",
            Some(CardType::MONSTER | CardType::TUNER | CardType::EFFECT),
            None,
        );
        let wills_reveal = wills
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Cost)
            .expect("Converging Wills Dragon reveal cost");
        assert_eq!(
            wills_reveal.from_zones,
            vec![DuelZone::Hand],
            "Draw-trigger reveal cost must originate from Hand, not Deck"
        );

        let emeral = compile_card_text(
            "2 Level 4 monsters\nOnce per turn: You can detach 1 material from this card, then activate 1 of these effects.\n● Target 3 monsters in your GY; shuffle all 3 into the Deck, then draw 1 card.\n● Target 1 non-Effect Monster in your GY; Special Summon that target.",
            Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
            None,
        );
        assert!(
            emeral.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Cost && s.move_reason == Some(MoveReason::Detach)
            }),
            "Daigusto Emeral period-delimited modal detach preamble must emit Cost Detach step"
        );

        // 3. Visualizer resolution clusters: target GY preservation across intervening discard,
        //    leave-field bottom-of-Deck redirect, GY->Banished redirect, Masterking Archfiend GY bullets.
        let archfiend = compile_card_text(
            "You can target 1 Fiend monster in your GY; discard 1 Fiend monster, and if you do, Special Summon the targeted monster.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let archfiend_ss = archfiend
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Call of the Archfiend SS");
        assert_eq!(
            archfiend_ss.from_zones,
            vec![DuelZone::GY],
            "Call of the Archfiend must preserve targeted GY zone across intervening discard, all steps={:?}",
            archfiend.all_visual_steps()
        );

        let destrudo = compile_card_text(
            "If this card is in your hand or GY: You can pay half your LP, then target 1 Level 6 or lower monster you control; Special Summon this card, and if you do, this card's Level is reduced by the Level of the targeted monster, also place this card on the bottom of the Deck if it leaves the field.",
            Some(CardType::MONSTER | CardType::TUNER | CardType::EFFECT),
            None,
        );
        let destrudo_deck = destrudo
            .all_visual_steps()
            .into_iter()
            .find(|s| s.to_zone == Some(DuelZone::Deck))
            .expect("Destrudo leave-field PlaceOnDeck");
        assert!(
            !destrudo_deck.from_zones.is_empty()
                && destrudo_deck
                    .from_zones
                    .iter()
                    .all(|z| matches!(z, DuelZone::Field | DuelZone::MonsterZone)),
            "Destrudo leave-field PlaceOnDeck must originate from OnField (Field/MonsterZone), got {:?}",
            destrudo_deck.from_zones
        );

        let macro_doc = compile_card_text(
            "Any card sent to the GY is banished instead.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let macro_banish = macro_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Banish))
            .expect("Macro Cosmos banish redirect");
        assert_eq!(
            macro_banish.from_zones,
            vec![DuelZone::GY],
            "Macro Cosmos GY-to-Banished redirect must originate from GY"
        );

        let masterking = compile_card_text(
            "2 Fiend monsters\nOnce per Chain, if a Fiend monster(s) is sent to your GY (except during the Damage Step): You can roll a six-sided die, then apply this effect on 1 of those monsters based on the result.\n● 1: Add it to your hand.\n● 2, 3, 4, 5: Shuffle into the Deck.\n● 6: Special Summon it.",
            Some(CardType::MONSTER | CardType::LINK | CardType::EFFECT),
            None,
        );
        let mk_add = masterking
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::AddToHand))
            .expect("Masterking Archfiend AddToHand");
        assert_eq!(
            mk_add.from_zones,
            vec![DuelZone::GY],
            "Masterking Archfiend bullet 1 AddToHand must originate from GY"
        );

        // 4. Parser target/controller/summon clusters: period activation targeting, symmetric both-side targeting,
        //    equipped-to-self controller, Ritual/Gemini FP suppression.
        let moon = compile_card_text(
            "Activate this card by targeting 1 Ritual Monster in your GY.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        assert!(
            moon.all_visual_steps()
                .into_iter()
                .any(|s| s.timing == StepTiming::Target && s.from_zones == vec![DuelZone::GY]),
            "Moon Dance Ritual period-delimited activation targeting must emit Target(GY)"
        );

        let genius = compile_card_text(
            "Once per turn: You can target 1 face-up card on each field, except this card; both face-up cards have their effects negated until the end of this turn.",
            Some(CardType::MONSTER | CardType::LINK | CardType::EFFECT),
            None,
        );
        let genius_ctrls: Vec<TargetController> = genius
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .map(|s| s.affected_controller)
            .collect();
        assert!(
            genius_ctrls.contains(&TargetController::SelfControl)
                && genius_ctrls.contains(&TargetController::OpponentControl),
            "Qliphort Genius 'on each field' must split into SelfControl + OpponentControl, got {genius_ctrls:?}"
        );

        let gemini = compile_card_text(
            "This card is treated as a Normal Monster while face-up on the field or in the GY. While this card is a Normal Monster on the field, you can Normal Summon it to have it become an Effect Monster with this effect.",
            Some(CardType::MONSTER | CardType::GEMINI | CardType::EFFECT),
            None,
        );
        assert!(
            !gemini
                .all_visual_steps()
                .into_iter()
                .any(|s| s.move_reason == Some(MoveReason::NormalSummon)),
            "Gemini on-field re-summon boilerplate must not emit a Hand->OnField NormalSummon step"
        );
    }

    #[test]
    fn pass_b3b_critic_four_defects_regressions() {
        use ygo_psct_core::board_aura::extract_board_aura_state;
        use ygo_psct_core::types::TargetController;

        let has_field_wide_attack_lock = |doc: &ygo_psct_core::types::CardDocument| {
            doc.monster_blocks.iter().any(|b| match b {
                Block::NumberedEffect { sentences, .. } => sentences
                    .iter()
                    .flat_map(|s| s.resolution.sub_clauses.iter())
                    .any(|sub| sub.is_field_wide_attack_lock),
                _ => false,
            })
        };

        let aura_zones = |desc: &str, ct: CardType| {
            let doc = compile_card_text(desc, Some(ct), None);
            let steps: Vec<_> = doc.all_visual_steps().into_iter().cloned().collect();
            extract_board_aura_state(Some(&doc), None, &steps, Some(ct), (0, steps.len()))
                .aura_scope_zones
        };

        // Defect 1: `must attack` subject plurality bounded past `"but"` + stat numbers before `"monsters"`.
        let slumber_desc = "Destroy as many monsters on the field as possible, then Special Summon in Attack Position, 2 \"Kaiju\" monsters with different names from your Deck (1 on each side), but they cannot change their battle positions, and must attack, if able.";
        let slumber_doc = compile_card_text(slumber_desc, Some(CardType::SPELL), None);
        assert!(
            !has_field_wide_attack_lock(&slumber_doc),
            "Interrupted Kaiju Slumber must NOT set is_field_wide_attack_lock on `, but they ... must attack`"
        );
        let slumber_aura = aura_zones(slumber_desc, CardType::SPELL);
        assert!(
            !slumber_aura
                .iter()
                .any(|z| matches!(z, DuelZone::MonsterZone | DuelZone::Field)),
            "Interrupted Kaiju Slumber must NOT emit OnField aura_scope_zones, got {slumber_aura:?}"
        );

        let gravity_desc = "During your opponent's Battle Phase, if you control \"Elemental HERO Terra Firma\": This turn, all Level 4 or lower monsters your opponent controls that can attack a face-up \"Elemental HERO Terra Firma\" you control must attack it, and cannot otherwise attack.";
        let gravity_doc = compile_card_text(gravity_desc, Some(CardType::TRAP), None);
        assert!(
            has_field_wide_attack_lock(&gravity_doc),
            "Terra Firma Gravity `all Level 4 or lower monsters ... must attack` must set is_field_wide_attack_lock"
        );
        let gravity_aura = aura_zones(gravity_desc, CardType::TRAP);
        assert!(
            gravity_aura
                .iter()
                .any(|z| matches!(z, DuelZone::MonsterZone | DuelZone::Field)),
            "Terra Firma Gravity must emit OnField aura_scope_zones, got {gravity_aura:?}"
        );

        // Defect 2: Slash/compound `"hand/Extra Deck"` and `"Deck/Extra Deck"` destinations.
        for (name, desc, ct) in [
            (
                "R.B. Operation Test",
                "When this card is activated: You can target 1 Level 3 or higher \"R.B.\" monster in your GY; Special Summon it. You can target any number of \"R.B.\" monsters you control; gain LP equal to their combined original ATK, and if you do, return them to the hand/Extra Deck.",
                CardType::SPELL | CardType::CONTINUOUS,
            ),
            (
                "Dominus Spiral",
                "During the turn in which your opponent has activated a monster effect in the hand or GY, you can activate this card from your hand. Target 1 monster your opponent controls; return it to the hand/Extra Deck.",
                CardType::TRAP,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let res_to: Vec<DuelZone> = doc
                .all_visual_steps()
                .into_iter()
                .filter(|s| s.timing == StepTiming::Resolution)
                .filter_map(|s| s.to_zone)
                .collect();
            assert!(
                res_to.contains(&DuelZone::Hand) && res_to.contains(&DuelZone::ExtraDeck),
                "{name} `return ... to the hand/Extra Deck` must emit both Hand and ExtraDeck to_zones, got {res_to:?}"
            );
        }

        let enneacraft = compile_card_text(
            "Shuffle any number of \"Enneacraft\" Monster Cards from your hand and/or face-up field into the Deck/Extra Deck, then draw cards equal to the number shuffled.",
            Some(CardType::SPELL),
            None,
        );
        let ennea_to: Vec<DuelZone> = enneacraft
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Resolution)
            .filter_map(|s| s.to_zone)
            .collect();
        assert!(
            ennea_to.contains(&DuelZone::Deck) && !ennea_to.contains(&DuelZone::ExtraDeck),
            "Enneacraft Reverth must preserve Deck destination (and not drop Deck for ExtraDeck), got {ennea_to:?}"
        );

        let yubel = compile_card_text(
            "1 \"Yubel\" monster + 1 Fiend monster with 0 ATK/DEF\nMust be Special Summoned (from your Extra Deck) by shuffling the above cards from your hand, field, and/or GY into the Deck/Extra Deck. Cannot be used as Fusion Material.",
            Some(CardType::MONSTER | CardType::FUSION | CardType::EFFECT),
            None,
        );
        let yubel_to: Vec<DuelZone> = yubel
            .all_visual_steps()
            .into_iter()
            .filter_map(|s| s.to_zone)
            .collect();
        assert!(
            yubel_to.contains(&DuelZone::Deck) && yubel_to.contains(&DuelZone::ExtraDeck),
            "Phantom of Yubel contact shuffle into Deck/Extra Deck must emit both Deck and ExtraDeck, got {yubel_to:?}"
        );
        let yubel_ed_step = yubel
            .all_visual_steps()
            .into_iter()
            .find(|s| s.to_zone == Some(DuelZone::ExtraDeck))
            .expect("Phantom of Yubel ExtraDeck shuffle step");
        assert!(
            !yubel_ed_step.from_zones.contains(&DuelZone::Hand)
                && !yubel_ed_step.from_zones.contains(&DuelZone::Deck),
            "Phantom of Yubel ExtraDeck step must filter out physically impossible Hand/Deck sources, got {:?}",
            yubel_ed_step.from_zones
        );

        // Defect 3: `"Activate this card by targeting ... on the field"` must NOT leak `"this card"` into `SelfControl`.
        for (name, desc, ct) in [
            (
                "Shattered Axe",
                "Activate this card by targeting 1 face-up monster on the field. During each of your Standby Phases, it loses 500 ATK. When that target is destroyed, destroy this card.",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
            (
                "Fiendish Chain",
                "Activate this card by targeting 1 Effect Monster on the field; negate the effects of that face-up monster while it is on the field, also that face-up monster cannot attack. When it is destroyed, destroy this card.",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
            (
                "Safe Zone",
                "Activate this card by targeting 1 face-up Attack Position monster on the field; that face-up monster cannot be destroyed by battle or your opponent's card effects, your opponent cannot target it with card effects, also it cannot attack your opponent directly.",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let target_steps: Vec<_> = doc
                .all_visual_steps()
                .into_iter()
                .filter(|s| s.timing == StepTiming::Target)
                .collect();
            assert!(
                !target_steps.is_empty(),
                "{name} must emit at least one StepTiming::Target step"
            );
            for st in target_steps {
                assert!(
                    matches!(
                        st.from_controller,
                        TargetController::Either | TargetController::AllOnField
                    ),
                    "{name} target on the field must not be polluted by SelfControl, got {:?}",
                    st.from_controller
                );
            }
        }

        // Defect 4: Same-subclause `"Special Summon it ..., but place it on the bottom of the Deck if it leaves the field"`.
        let filo = compile_card_text(
            "During your Main Phase: You can Special Summon 1 monster \"Fur Hire\" from your hand, except \"Filo, Messenger Fur Hire\". If a monster \"Fur Hire\" is Special Summoned to your field while you control this monster (except during the Damage Step): You can target 1 monster \"Fur Hire\" in your GY; Special Summon it in Defense Position, but place it on the bottom of the Deck if it leaves the field.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let filo_deck = filo
            .all_visual_steps()
            .into_iter()
            .find(|s| s.to_zone == Some(DuelZone::Deck))
            .expect("Filo, Messenger Fur Hire leave-field PlaceOnDeck step");
        assert!(
            !filo_deck.from_zones.is_empty()
                && filo_deck
                    .from_zones
                    .iter()
                    .all(|z| matches!(z, DuelZone::Field | DuelZone::MonsterZone)),
            "Filo leave-field bottom-of-Deck drawback must originate from OnField (not GY), got {:?}",
            filo_deck.from_zones
        );
    }

    #[test]
    fn pass_c1_critic_and_clusters_1_to_5_regressions() {
        use ygo_psct_core::board_aura::extract_board_aura_state;
        use ygo_psct_core::types::TargetController;

        let aura_has_on_field = |desc: &str, ct: CardType| -> bool {
            let doc = compile_card_text(desc, Some(ct), None);
            let steps: Vec<_> = doc.all_visual_steps().into_iter().cloned().collect();
            let aura =
                extract_board_aura_state(Some(&doc), None, &steps, Some(ct), (0, steps.len()));
            aura.aura_scope_zones.iter().any(|z| {
                matches!(
                    z,
                    DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
                )
            })
        };

        // Part 1 Defect #2: Co-located ReturnToExtraDeck leading subject & disjunctive `"or return it to the hand/Extra Deck"`.
        let leading_subj = compile_card_text(
            "If this card is sent to the GY: Target 1 Fusion Monster in your GY; the targeted monster returns to the hand/Extra Deck.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let leading_ed = leading_subj
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Resolution && s.to_zone == Some(DuelZone::ExtraDeck))
            .expect("leading-subject ReturnToExtraDeck step");
        assert!(
            leading_ed.from_zones.contains(&DuelZone::GY)
                && !leading_ed.from_zones.contains(&DuelZone::Hand),
            "Co-located ReturnToExtraDeck with leading subject must resolve GY source, got {:?}",
            leading_ed.from_zones
        );

        let disj_ed_doc = compile_card_text(
            "You can banish 1 monster from your GY, or return it to the hand/Extra Deck.",
            Some(CardType::SPELL),
            None,
        );
        let disj_ed = disj_ed_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Resolution && s.to_zone == Some(DuelZone::ExtraDeck))
            .expect("disjunctive ReturnToExtraDeck step");
        assert!(
            disj_ed.is_disjunctive && disj_ed.from_zones.contains(&DuelZone::GY),
            "Co-located disjunctive ReturnToExtraDeck must inherit is_disjunctive and GY source, got disj={} from={:?}",
            disj_ed.is_disjunctive,
            disj_ed.from_zones
        );

        // Part 2 Cluster #1: Lingering Field Protections, Immunities & Mass Negations.
        for (name, desc, ct) in [
            (
                "Magical Spring",
                "Draw a number of cards equal to the number of face-up Spell/Trap Cards your opponent controls, then discard a number of cards equal to the number of face-up Spell/Trap Cards you control. Until the end of your opponent's next turn after this card resolves, Spell/Trap Cards your opponent controls cannot be destroyed (by battle or card effect), also their activation and effects cannot be negated. You can only activate 1 \"Magical Spring\" per turn.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
            (
                "Magikey Battle",
                "Target 1 Normal Monster, 1 \"Magikey\" monster, or 1 \"Magikey Maftea\" in your GY; shuffle it into the Deck, then if you activated this card in response to your opponent's card or effect activation, Normal Monsters and \"Magikey\" monsters you control (except Tokens) are unaffected by that opponent's card effect.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
            (
                "D/D/D Duo-Dawn King Kali Yuga",
                "2 Level 8 \"D/D\" monsters\nAfter this card is Xyz Summoned, for the rest of this turn, all other cards' effects on the field are negated, and neither player can activate the effects of other cards that are on the field, or activate Set Spells/Traps. Once per turn (Quick Effect): You can detach 1 material from this card; destroy all Spells and Traps on the field.",
                CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
            ),
            (
                "Future Drive",
                "Target 1 \"Utopic Future\" Xyz Monster you control; apply the following effect(s) to that monster you control for the rest of this turn.\n● It can attack all monsters your opponent controls once each.\n● If it battles an opponent's monster, that monster's effects are negated during the Damage Step only.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
            (
                "Dracoon Lamp",
                "Once per turn (Quick Effect): You can discard 1 Wyrm monster; this card gains 1000 DEF until the end of this turn. Once per battle, during damage calculation, if this Attack Position card battles an Attack Position monster (Quick Effect): You can apply each card's DEF for damage calculation.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            assert!(
                aura_has_on_field(desc, ct),
                "Cluster #1 {name} must project OnField into aura_scope_zones"
            );
        }

        // Part 2 Cluster #2: Stance bullets, persistent-target Traps, original ATK/DEF formulas,
        // conditional battle indestructibility, and battle-target redirection.
        for (name, desc, ct) in [
            (
                "Morphtronic Radion",
                "● While in Attack Position: \"Morphtronic\" monsters you control gain 800 ATK.\n● While in Defense Position: \"Morphtronic\" monsters you control gain 1000 DEF.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Spellbinding Circle",
                "Activate this card by targeting 1 monster your opponent controls; it cannot attack or change its battle position. When that monster is destroyed, destroy this card.",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
            (
                "Lost Guardian",
                "The original DEF of this card equals the number of your banished Rock-Type monsters x 700.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Exosister Kaspitell",
                "2 Level 4 monsters\nCannot be destroyed by battle with a monster Special Summoned from the GY.",
                CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
            ),
            (
                "Marshmallon Glasses",
                "While \"Marshmallon\" is in your Monster Zone, monsters your opponent controls can only target \"Marshmallon\" for attacks.",
                CardType::SPELL | CardType::CONTINUOUS,
            ),
        ] {
            assert!(
                aura_has_on_field(desc, ct),
                "Cluster #2 {name} must project OnField into aura_scope_zones"
            );
        }

        // Part 2 Cluster #5: Player-scoped locks & pure activated/continuous-trigger cards must NOT project OnField.
        for (name, desc, ct) in [
            (
                "Attraffic Control",
                "If your opponent controls 3 or more monsters, they cannot declare an attack.",
                CardType::SPELL | CardType::CONTINUOUS,
            ),
            (
                "Geargiauger",
                "When this card is Normal Summoned: You can add 1 Level 4 EARTH Machine-Type monster from your Deck to your hand, except \"Geargiauger\", also you cannot declare attacks, nor Special Summon monsters except Machine-Type monsters, for the rest of this turn.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Ghostrick Night",
                "While a \"Ghostrick\" monster is on the field, your opponent cannot Flip Summon. If this card in your possession is destroyed by your opponent and sent to your GY: Your opponent cannot declare attacks for the rest of this turn.",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
            (
                "Reeshaddoll Wendikuruhu",
                "1 \"Shaddoll\" monster + 1 WIND monster\nMust first be Fusion Summoned. (Quick Effect): You can change any number of face-down monsters on the field to face-up Defense Position, then, you can count the number of Flip monsters among them, and change up to that many face-up monsters on the field (except those flipped monsters) to face-down Defense Position.",
                CardType::MONSTER | CardType::EFFECT | CardType::FUSION,
            ),
            (
                "Starving Venom Wing Dragon",
                "[ Pendulum Effect ]\nEach time a monster(s) is Special Summoned to your opponent's field, place 1 Predator Counter on it, and if it is Level 2 or higher, it becomes Level 1 as long as it has a Predator Counter.",
                CardType::MONSTER | CardType::EFFECT | CardType::FUSION | CardType::PENDULUM,
            ),
        ] {
            assert!(
                !aura_has_on_field(desc, ct),
                "Cluster #5 {name} must NOT project false OnField into aura_scope_zones"
            );
        }

        // Part 2 Cluster #3: Multi-target controllers, inclusive targets, and colon-delimited targets.
        let shallow = compile_card_text(
            "Each player targets 1 monster in their own GY; each player Special Summons the target from their GY in face-down Defense Position.",
            Some(CardType::SPELL),
            None,
        );
        let shallow_ctrls: Vec<TargetController> = shallow
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .map(|s| s.from_controller)
            .collect();
        assert!(
            shallow_ctrls.contains(&TargetController::SelfControl)
                && shallow_ctrls.contains(&TargetController::OpponentControl),
            "The Shallow Grave must emit both SelfControl and OpponentControl targets, got {shallow_ctrls:?}"
        );

        let sky_burn = compile_card_text(
            "Target an equal number of \"Fire King\" monsters you control and cards your opponent controls; destroy them.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let sky_ctrls: Vec<TargetController> = sky_burn
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .map(|s| s.from_controller)
            .collect();
        assert!(
            sky_ctrls.contains(&TargetController::SelfControl)
                && sky_ctrls.contains(&TargetController::OpponentControl),
            "Fire King Sky Burn must emit both SelfControl and OpponentControl targets, got {sky_ctrls:?}"
        );

        let varuroon = compile_card_text(
            "You can target 2 face-up monsters on the field, including 1 \"Radiant Typhoon\" monster you control; place them face-up in their owners' Spell & Trap Zones as Continuous Spells.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::LINK),
            None,
        );
        let varu_ctrls: Vec<TargetController> = varuroon
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .map(|s| s.from_controller)
            .collect();
        assert!(
            varu_ctrls.contains(&TargetController::SelfControl)
                && varu_ctrls
                    .iter()
                    .any(|c| matches!(c, TargetController::AllOnField | TargetController::Either)),
            "Radiant Typhoon Varuroon must emit both SelfControl and AllOnField/Either targets, got {varu_ctrls:?}"
        );

        let zenmairch = compile_card_text(
            "Target 1 face-up Level 4 or lower \"Wind-Up\" monster you control: Return that target to the hand (no matter its Level), then Special Summon 1 \"Wind-Up\" monster from the hand with the same Level as the returned monster's.",
            Some(CardType::SPELL),
            None,
        );
        let zen_targets: Vec<_> = zenmairch
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .collect();
        assert!(
            zen_targets
                .iter()
                .any(|s| s.from_controller == TargetController::SelfControl),
            "Zenmairch colon-delimited target must emit SelfControl StepTiming::Target, got {zen_targets:?}"
        );

        let dd_trap = compile_card_text(
            "When your opponent Sets exactly 1 monster (and no other cards): Target that Set monster and 1 monster you control; destroy those targets, and if you do, banish them.",
            Some(CardType::TRAP),
            None,
        );
        let dd_ctrls: Vec<TargetController> = dd_trap
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .map(|s| s.from_controller)
            .collect();
        assert!(
            dd_ctrls.len() == 2 && dd_ctrls.contains(&TargetController::SelfControl),
            "D.D. Trap Hole must emit 2 distinct conjunctive target steps including SelfControl, got {dd_ctrls:?}"
        );

        // Part 2 Cluster #4: Spell Counter target guard, GY self-banish `"it"`, Set-turn Trap costs,
        // and colon-delimited Tribute costs.
        for (name, desc, ct) in [
            (
                "Apprentice Magician",
                "If this card is Summoned: Target 1 face-up card on the field that you can place a Spell Counter on; place 1 Spell Counter on that target.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Pitch-Black Power Stone",
                "Activate this card by placing 3 Spell Counters on it. Once per turn, during your turn: You can target 1 other face-up card on the field that you can place a Spell Counter on; remove 1 Spell Counter from this card, and if you do, place 1 Spell Counter on that target.",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            assert!(
                !doc.all_visual_steps().iter().any(|s| {
                    s.timing == StepTiming::Cost && s.action == ActionKind::CounterAction
                }),
                "{name} must not misclassify relative 'that you can place a Spell Counter on' as a Cost CounterAction"
            );
        }

        let regenesis = compile_card_text(
            "If this card is in your GY, except the turn it was sent there: You can banish it, then target 1 \"Regenesis\" monster in your GY; Special Summon it.",
            Some(CardType::SPELL),
            None,
        );
        let reg_cost = regenesis
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Cost && s.move_reason == Some(MoveReason::Banish))
            .expect("Regenesis GY self-banish cost step");
        assert!(
            reg_cost.targets_self && reg_cost.from_zones == vec![DuelZone::GY],
            "Regenesis 'banish it' cost must resolve to GY self-banish, got self={} from={:?}",
            reg_cost.targets_self,
            reg_cost.from_zones
        );

        let talisman = compile_card_text(
            "You can activate this card the turn it was Set, by revealing 1 Spellcaster monster in your hand. When a monster effect is activated: Negate that effect.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let talisman_cost = talisman
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Cost && s.action == ActionKind::RevealOrLook)
            .expect("Dark Magic Talisman Set-turn reveal cost step");
        assert!(
            talisman_cost.from_zones.contains(&DuelZone::Hand),
            "Dark Magic Talisman Set-turn reveal cost must originate from Hand, got {:?}",
            talisman_cost.from_zones
        );

        let epigonen = compile_card_text(
            "You can Tribute 1 Effect Monster: Special Summon this card from your hand, then Special Summon 1 \"Epigonos Token\" (Level 1/ATK 0/DEF 0).",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let epi_cost = epigonen
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Cost && s.move_reason == Some(MoveReason::Tribute))
            .expect("Epigonen colon-delimited Tribute cost step");
        assert!(
            epi_cost.to_zone == Some(DuelZone::GY),
            "Epigonen colon-delimited Tribute cost must send to GY, got {:?}",
            epi_cost.to_zone
        );
    }

    #[test]
    fn pass_d1_critic_defects_and_cluster_regressions() {
        use ygo_psct_core::board_aura::extract_board_aura_state;
        use ygo_psct_core::types::TargetController;

        let aura_zones = |desc: &str, ct: CardType| -> Vec<DuelZone> {
            let doc = compile_card_text(desc, Some(ct), None);
            let steps: Vec<_> = doc.all_visual_steps().into_iter().cloned().collect();
            extract_board_aura_state(Some(&doc), None, &steps, Some(ct), (0, steps.len()))
                .aura_scope_zones
        };
        let aura_has_on_field = |desc: &str, ct: CardType| -> bool {
            aura_zones(desc, ct).iter().any(|z| {
                matches!(
                    z,
                    DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
                )
            })
        };

        // === PART 1: PASS C1 CRITIC DEFECTS ===

        // Defect #1: Post-enrichment Extra Deck return invariant (no Hand/Deck sources when physical sources exist).
        let hand_field_gy_ed = compile_card_text(
            "Target 1 monster in your hand, field, or GY; return it to the hand/Extra Deck.",
            Some(CardType::SPELL),
            None,
        );
        let hfg_ed = hand_field_gy_ed
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Resolution && s.to_zone == Some(DuelZone::ExtraDeck))
            .expect("ReturnToExtraDeck step for hand/field/GY target");
        assert!(
            !hfg_ed.from_zones.contains(&DuelZone::Hand)
                && !hfg_ed.from_zones.contains(&DuelZone::Deck)
                && hfg_ed.from_zones.contains(&DuelZone::GY),
            "ReturnToExtraDeck must retain only non-Hand/non-Deck zones, got {:?}",
            hfg_ed.from_zones
        );

        let magnifica = compile_card_text(
            "2 Rank 4 \"Exosister\" Xyz Monsters\nMust be Xyz Summoned with the above materials. This card can make a second attack during each Battle Phase. Once per turn (Quick Effect): You can detach 1 material from this card; banish 1 card your opponent controls. When your opponent activates a card or effect (Quick Effect): You can return 1 Xyz Monster you own attached to this card to your Extra Deck, then you can Special Summon that monster from your Extra Deck, by using this card you control as material. (This is treated as an Xyz Summon. Transfer this card's materials to the Summoned monster.)",
            Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
            None,
        );
        let mag_ed = magnifica
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Resolution && s.to_zone == Some(DuelZone::ExtraDeck))
            .expect("Exosisters Magnifica ReturnToExtraDeck step");
        assert!(
            !mag_ed.from_zones.contains(&DuelZone::Deck)
                && !mag_ed.from_zones.contains(&DuelZone::Hand)
                && mag_ed.from_zones.contains(&DuelZone::XyzMaterial),
            "Exosisters Magnifica return to Extra Deck must source from XyzMaterial without Deck/Hand leak, got {:?}",
            mag_ed.from_zones
        );

        // Defect #2: `, including <NP>` subset invariant (inherit base zones and controller).
        let rum_raidraptor = compile_card_text(
            "During the Main Phase or your opponent's Battle Phase: Target 2 or more \"Raidraptor\" Xyz Monsters you control and/or in your GY, including a monster on the field; if at least 2 remain face-up at resolution, Special Summon 1 \"Raidraptor\" Xyz Monster from your Extra Deck with a Rank equal to their combined Ranks, and if you do, attach the targeted monsters to it as material. (This is treated as an Xyz Summon. Transfer their materials to the Summoned monster.) You can only activate 1 \"Rise Rank-Up-Magic Raidraptor's Force\" per turn.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let rum_targets: Vec<_> = rum_raidraptor
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .collect();
        assert!(!rum_targets.is_empty());
        assert!(
            rum_targets
                .iter()
                .all(|s| s.from_controller == TargetController::SelfControl),
            "Rise Rank-Up-Magic Raidraptor's Force must keep SelfControl without widening to Either, got {rum_targets:?}"
        );

        for (name, desc, expected_zone) in [
            (
                "Branded Banished Including",
                "Target 2 banished cards, including 1 of your \"Branded\" monsters; shuffle them into the Deck.",
                DuelZone::Banished,
            ),
            (
                "Either GY Including",
                "Target 2 monsters in either GY, including 1 Dragon monster you own; banish them.",
                DuelZone::GY,
            ),
        ] {
            let doc = compile_card_text(desc, Some(CardType::SPELL), None);
            let targets: Vec<_> = doc
                .all_visual_steps()
                .into_iter()
                .filter(|s| s.timing == StepTiming::Target)
                .collect();
            assert!(!targets.is_empty(), "{name} must emit Target steps");
            assert!(
                targets
                    .iter()
                    .all(|s| s.from_zones.contains(&expected_zone)
                        && !s.from_zones.contains(&DuelZone::Field)),
                "{name} `, including` subset must inherit {expected_zone:?} instead of defaulting to Field, got {targets:?}"
            );
        }

        // Defect #3: 3 `board_aura.rs` FP guards (`Tri-Blaze Accelerator`, `Dragon's Bind`,
        // `Dinowrestler Martial Ampelo`, `Dark Magic Talisman`).
        for (name, desc, ct) in [
            (
                "Tri-Blaze Accelerator",
                "Activate this card by sending 1 face-up \"Blaze Accelerator\" you control to the GY. During your Main Phase: You can target 1 monster your opponent controls; send 1 Pyro monster from your hand to the GY, and if you do, destroy that target, and if you do that, inflict 500 damage to your opponent. Your monsters cannot attack the turn you activate this effect.",
                CardType::SPELL | CardType::CONTINUOUS,
            ),
            (
                "Dragon's Bind",
                "Activate this card by targeting 1 Dragon-Type monster you control with 2500 or less ATK and DEF; neither player can Special Summon monsters with ATK less than or equal to the original ATK of that monster. When that monster leaves the field, destroy this card.",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
            (
                "Dinowrestler Martial Ampelo",
                "During damage calculation, if your other \"Dinowrestler\" monster battles an opponent's monster with an equal or higher ATK (Quick Effect): You can send this card from your hand or field to the GY; for that battle, your monster cannot be destroyed and the battle damage you take is halved. When an opponent's monster declares an attack: You can banish this card from your GY; add 1 \"Dinowrestler\" monster from your Deck to your hand, except \"Dinowrestler Martial Ampelo\". You can only use this effect of \"Dinowrestler Martial Ampelo\" once per turn.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Dark Magic Talisman",
                "You can activate this card the turn it was Set, by revealing 1 Spellcaster monster in your hand. When a monster effect is activated in response to the card or effect activation of a card that mentions \"Dark Magician\": Negate that effect, and if you do, for the rest of this turn, negate the activated effects of monsters with that same original name. If you Special Summon \"Dark Magician\" while this card is in your GY (except during the Damage Step): You can pay 2500 LP; Set this card.",
                CardType::TRAP,
            ),
        ] {
            assert!(
                !aura_has_on_field(desc, ct),
                "Critic Defect #3: {name} must NOT emit false-positive OnField aura, got {:?}",
                aura_zones(desc, ct)
            );
        }

        // === PART 2: STRUCTURAL CLUSTER REPRESENTATIVES (#1, #2, #3, #7, #8, #9) ===

        // Cluster #1: Activated & turn-scoped field-targeting board auras (`Burst Stream of Destruction`, `Mannadium Fearless`).
        assert!(
            aura_has_on_field(
                "If you control \"Blue-Eyes White Dragon\": Destroy all monsters your opponent controls. \"Blue-Eyes White Dragon\" you control cannot attack the turn you activate this card.",
                CardType::SPELL,
            ),
            "Cluster #1: Burst Stream of Destruction must project OnField aura"
        );
        assert!(
            aura_has_on_field(
                "If you control \"Visas Starfrost\" or a monster with 1500 ATK/2100 DEF, you can Special Summon this card (from your hand). You can only Special Summon \"Mannadium Fearless\" once per turn this way. If this card is destroyed by battle or card effect: You can Special Summon 1 \"Mannadium Fearless\" from your Deck, also during the Battle Phase this turn, Synchro Monsters you control gain 500 ATK.",
                CardType::MONSTER | CardType::TUNER | CardType::EFFECT,
            ),
            "Cluster #1: Mannadium Fearless Battle Phase field-wide Synchro ATK boost must project OnField aura"
        );

        // Cluster #2: `TargetController` precision (`Serene Psychic Sorceress`, `Regenesis Cycle`, `Predaplant Chimerafflesia`).
        for (name, desc, ct) in [
            (
                "Serene Psychic Sorceress",
                "1 Tuner + 1+ non-Tuner monsters\nIf this card is Synchro Summoned: You can pay 1000 LP; Set 1 \"Teleport\" Normal or Quick-Play Spell from your Deck, GY, or banishment. If this Synchro Summoned card is sent to the GY: You can target 1 card your opponent controls, or target 2 if you control a Psychic monster (Fusion or Synchro); return that card(s) to the hand. You can only use each effect of \"Serene Psychic Sorceress\" once per turn.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            ),
            (
                "Regenesis Cycle",
                "If you control a monster with 2500 original ATK or DEF: Target 1 card your opponent controls, or you can target 2 if you control \"Regenesis Lord\"; banish that card(s). If this card is in your GY, except the turn it was sent there: You can banish it; Special Summon 1 monster with 2500 ATK or DEF from your hand. You can only use each effect of \"Regenesis Cycle\" once per turn.",
                CardType::SPELL,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let targets: Vec<_> = doc
                .all_visual_steps()
                .into_iter()
                .filter(|s| s.timing == StepTiming::Target)
                .collect();
            assert!(!targets.is_empty(), "{name} must emit Target step");
            assert!(
                targets
                    .iter()
                    .all(|s| s.from_controller == TargetController::OpponentControl),
                "Cluster #2: {name} conditional 'if you control' must NOT widen OpponentControl target, got {targets:?}"
            );
        }

        let chimerafflesia = compile_card_text(
            "1 \"Predaplant\" monster + 1 DARK monster\nOnce per turn: You can target 1 monster on the field with a Level less than or equal to this card's; banish it. When an attack is declared involving this card and an opponent's face-up monster: You can activate this effect; until the end of this turn, that opponent's monster loses 1000 ATK, and if it does, this card gains 1000 ATK. Once per turn, during the next Standby Phase after this card was sent to the GY: You can add 1 \"Polymerization\" Spell or \"Fusion\" Spell from your Deck to your hand.",
            Some(CardType::MONSTER | CardType::FUSION | CardType::EFFECT),
            None,
        );
        let chim_target = chimerafflesia
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Target)
            .expect("Predaplant Chimerafflesia Target step");
        assert!(
            matches!(
                chim_target.from_controller,
                TargetController::Either | TargetController::AllOnField
            ),
            "Cluster #2: Predaplant Chimerafflesia 'on the field with a Level <= this card's' must resolve to Either/AllOnField, got {:?}",
            chim_target.from_controller
        );

        // Cluster #3: Player-level activation locks & effect-level immunities (`Chaofeng`, `Gravekeeper's Headman`).
        for (name, desc, ct) in [
            (
                "Chaofeng, Phantom of the Yang Zing",
                "1 Tuner + 1+ non-Tuner monsters\nWhile this Synchro Summoned card is on the field, your opponent cannot activate effects of monsters with the same original Attribute(s) as the \"Yang Zing\" monster(s) used for the Synchro Summon of this card. When this Synchro Summoned card is destroyed by battle or card effect and sent to the GY: You can add 1 Tuner from your Deck to your hand. Once per turn, when a monster(s) your opponent controls is destroyed by battle or card effect: You can Special Summon 1 Wyrm monster from your Deck, in Defense Position, whose original Attribute matches the original Attribute that 1 of those destroyed monsters had on the field.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            ),
            (
                "Gravekeeper's Headman",
                "If this card is Summoned: You can target 1 Level 4 \"Gravekeeper's\" monster in your GY; Special Summon it in Attack Position or face-down Defense Position. You can only use this effect of \"Gravekeeper's Headman\" once per turn. This effect is unaffected by \"Necrovalley\".",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            assert!(
                !aura_has_on_field(desc, ct),
                "Cluster #3: {name} must NOT emit false-positive OnField aura, got {:?}",
                aura_zones(desc, ct)
            );
        }

        // Cluster #7: Field self-send & equipped-card send-to-GY (`Obelisk the Tormentor`, `Wonder Wand`).
        let obelisk = compile_card_text(
            "Requires 3 Tributes to Normal Summon (cannot be Normal Set). This card's Normal Summon cannot be negated. When Normal Summoned, cards and effects cannot be activated. Neither player can target this card with card effects. Once per turn, during the End Phase, if this card was Special Summoned: Send it to the GY. You can Tribute 2 monsters; destroy all monsters your opponent controls. This card cannot declare an attack the turn this effect is activated.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let obelisk_send = obelisk
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Send) && s.to_zone == Some(DuelZone::GY))
            .expect("Obelisk End Phase Send-to-GY step");
        assert!(
            !obelisk_send.from_zones.contains(&DuelZone::Hand)
                && obelisk_send
                    .from_zones
                    .iter()
                    .all(|z| matches!(z, DuelZone::Field | DuelZone::MonsterZone)),
            "Cluster #7: Obelisk End Phase self-send must source strictly from Field/MonsterZone (never Hand), got {:?}",
            obelisk_send.from_zones
        );

        let wonder_wand = compile_card_text(
            "Equip only to a Spellcaster monster. It gains 500 ATK. If you control the equipped monster and this card: You can send both to the GY; draw 2 cards.",
            Some(CardType::SPELL | CardType::EQUIP),
            None,
        );
        let ww_send = wonder_wand
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Send) && s.to_zone == Some(DuelZone::GY))
            .expect("Wonder Wand Send-to-GY cost step");
        assert!(
            !ww_send.from_zones.contains(&DuelZone::Hand)
                && ww_send.from_zones.iter().all(|z| matches!(
                    z,
                    DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
                )),
            "Cluster #7: Wonder Wand send both to GY must source strictly from Field/MonsterZone/SpellTrapZone (never Hand), got {:?}",
            ww_send.from_zones
        );

        // Cluster #8: Deck reveal/excavate rest-shuffle (`Power Tool Dragon`, `Lilith, Lady of Lament`).
        for (name, desc, ct) in [
            (
                "Power Tool Dragon",
                "1 Tuner + 1+ non-Tuner monsters\nOnce per turn: You can reveal 3 Equip Spells from your Deck, then your opponent randomly adds 1 of them to your hand, and shuffle the other cards into the Deck. If this card would be destroyed while equipped with an Equip Spell(s), you can send 1 of those cards to the GY instead.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            ),
            (
                "Lilith, Lady of Lament",
                "If this card is Normal Summoned, its original ATK becomes 1000. (Quick Effect): You can Tribute 1 DARK monster; reveal 3 Normal Traps from your Deck, your opponent randomly chooses 1 for you to Set on your field, and you shuffle the rest back into your Deck. You can only use this effect of \"Lilith, Lady of Lament\" once per turn.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let steps = doc.all_visual_steps();
            assert!(
                steps.iter().all(|s| !(s.action == ActionKind::Move
                    && s.to_zone == Some(DuelZone::Deck))),
                "Cluster #8: {name} must NOT emit bogus Deck->Deck Move step for rest-shuffle, got {steps:?}"
            );
            assert!(
                steps
                    .iter()
                    .any(|s| s.sub_detail == SubActionDetail::ShuffleDeck),
                "Cluster #8: {name} must emit ShuffleDeck DeclareOrRule step, got {steps:?}"
            );
        }

        // Cluster #9: Non-GY Xyz material attachments (`Number 90: Galaxy-Eyes Photon Lord`, `Numbers Eveil`, `Purrely`).
        let photon_lord = compile_card_text(
            "2 Level 8 monsters\nIf this card has a \"Photon\" card as material, it cannot be destroyed by card effects. You can only use each of the following effects of \"Number 90: Galaxy-Eyes Photon Lord\" once per turn.\n● When an opponent's monster activates its effect (Quick Effect): You can detach 1 material from this card; negate that monster's effect, and if the detached material was a \"Galaxy\" card, destroy that card.\n● During your opponent's turn (Quick Effect): You can take 1 \"Photon\" or \"Galaxy\" card from your Deck, and either add it to your hand or attach it to this card as material.",
            Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
            None,
        );
        let pl_attach = photon_lord
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Attach))
            .expect("Number 90 Attach step");
        assert_eq!(
            pl_attach.from_zones,
            vec![DuelZone::Deck],
            "Cluster #9: Number 90 attach must source from Deck (not GY), got {:?}",
            pl_attach.from_zones
        );

        let numbers_eveil = compile_card_text(
            "If your opponent controls a monster(s) Special Summoned from the Extra Deck and you do not: Choose 4 \"Number\" Xyz Monsters from your Extra Deck with different Ranks, plus a 5th \"Number\" Xyz Monster whose \"Number\" value in its name equals the combined \"Number\" values of the 4 other monsters, Special Summon that 5th \"Number\" monster (this is treated as an Xyz Summon), and attach the 4 chosen monsters to it as material, but you cannot Special Summon monsters, except \"Number\" Xyz Monsters, while you control that face-up monster.",
            Some(CardType::SPELL),
            None,
        );
        let eveil_attach = numbers_eveil
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Attach))
            .expect("Numbers Eveil Attach step");
        assert_eq!(
            eveil_attach.from_zones,
            vec![DuelZone::ExtraDeck],
            "Cluster #9: Numbers Eveil attach must source from ExtraDeck (not GY), got {:?}",
            eveil_attach.from_zones
        );

        let purrely = compile_card_text(
            "If this card is Normal or Special Summoned: You can excavate the top 3 cards of your Deck, and if you do, you can add 1 excavated \"Purrely\" Spell/Trap to your hand, also place the rest on the bottom of your Deck in any order. Once per turn, during your Main Phase: You can reveal 1 \"Purrely\" Quick-Play Spell in your hand, Special Summon 1 Xyz Monster from your Extra Deck that mentions that card, by using this card you control as material, and attach the revealed card to the Summoned monster. (This is treated as an Xyz Summon.)",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let purrely_attaches: Vec<_> = purrely
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.move_reason == Some(MoveReason::Attach))
            .collect();
        assert!(
            purrely_attaches
                .iter()
                .all(|s| !s.from_zones.contains(&DuelZone::GY)),
            "Cluster #9: Purrely must NOT emit GY -> XyzMaterial attach, got {purrely_attaches:?}"
        );
        assert!(
            purrely_attaches
                .iter()
                .any(|s| s.from_zones.contains(&DuelZone::Hand))
                && purrely_attaches.iter().any(|s| s
                    .from_zones
                    .iter()
                    .any(|z| matches!(z, DuelZone::Field | DuelZone::MonsterZone))),
            "Cluster #9: Purrely must emit both Hand -> XyzMaterial and OnField -> XyzMaterial attachments, got {purrely_attaches:?}"
        );
    }

    #[test]
    fn critic_round2_keep_deck_order_but_tail_link_pointer_and_single_spec_all_invariants() {
        use ygo_psct_core::lexer::Token;
        use ygo_psct_core::types::{CardData, TargetController};
        use ygo_psct_core::visualizer::VisualStep;

        // Defect 1: Non-shuffling top-of-Deck same-order preservation & top-return must emit
        // `ActionKind::RevealOrLook` + `SubActionDetail::KeepDeckOrder` (never `ShuffleDeck`),
        // while non-top Deck searches (`Top Share`) keep `PlaceOnTopOrBottomOfDeck` (`Deck -> Deck`),
        // and genuine shuffles (`Power Tool Dragon`, `Shooting Star Dragon`) keep `ShuffleDeck`.
        for (name, desc, ct, expected_ctrl) in [
            (
                "Hollowrokket Dragon",
                "When a Link Monster's effect is activated that targets this face-up card on the field (Quick Effect): You can destroy this card, then excavate up to 6 cards from the top of your opponent's Deck and banish 1 of them, and if you do, place the rest on top of the Deck in the same order. During the End Phase, if this card is in the GY because it was destroyed on the field by battle or card effect and sent there this turn: You can Special Summon 1 \"Rokket\" monster from your Deck, except \"Hollowrokket Dragon\". You can only use each effect of \"Hollowrokket Dragon\" once per turn.",
                CardType::MONSTER | CardType::EFFECT,
                TargetController::OpponentControl,
            ),
            (
                "Puppet Shark",
                "Detach 1 material from a monster on either field, and if you do, excavate the top 4 cards of your Deck, choose 1 of them, and apply the appropriate effect based on its card type, also place the rest on top of the Deck in the same order.\n● Monster/Spell: Add it to your hand.\n● Trap: Set it. It can be activated this turn.\nYou can only activate 1 \"Puppet Shark\" per turn.",
                CardType::TRAP,
                TargetController::SelfControl,
            ),
            (
                "Kashtira Ogre",
                "If you control no monsters, you can Special Summon this card (from your hand). You can only use each of the following effects of \"Kashtira Ogre\" once per turn. During your Main Phase: You can add 1 \"Kashtira\" Trap from your Deck to your hand. When this card declares an attack, or if your opponent activates a monster effect (except during the Damage Step): You can excavate up to 5 cards from the top of your opponent's Deck, banish 1 excavated card, face-down, and place the rest on the top of the Deck in the same order.",
                CardType::MONSTER | CardType::EFFECT,
                TargetController::OpponentControl,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            assert!(
                steps
                    .iter()
                    .all(|s| s.sub_detail != SubActionDetail::ShuffleDeck),
                "{name} must NOT classify 'in the same order' as ShuffleDeck, got {steps:?}"
            );
            let keep_step = steps
                .iter()
                .find(|s| s.sub_detail == SubActionDetail::KeepDeckOrder)
                .unwrap_or_else(|| {
                    panic!("{name} must emit KeepDeckOrder step, got {steps:?}");
                });
            assert_eq!(keep_step.action, ActionKind::RevealOrLook, "{name}");
            assert_eq!(keep_step.from_zones, vec![DuelZone::Deck], "{name}");
            assert_eq!(keep_step.to_zone, None, "{name}");
            assert_eq!(keep_step.from_controller, expected_ctrl, "{name}");
            assert_eq!(
                ygo_psct_core::board_aura::visual_step_action_verb(keep_step),
                "Keep Deck Order",
                "{name} verb label"
            );
            let card = CardData {
                id: 1,
                alias: 0,
                conditional_alias: None,
                name: name.to_string(),
                card_type: ct,
                atk: 0,
                def: 0,
                level: 4,
                race: ygo_psct_core::types::Race::empty(),
                attribute: ygo_psct_core::types::Attribute::empty(),
                setcode: 0,
                desc: desc.to_string(),
                art: None,
                release_date: 0,
            };
            let gist = ygo_psct_core::gist::extract_card_gist(&card, &doc, &steps);
            let gist_text: String = gist
                .recipes
                .iter()
                .map(|r| r.summary.as_str())
                .collect::<Vec<_>>()
                .join(" | ");
            assert!(
                !gist_text.contains("Shuffle Deck") && gist_text.contains("Deck order"),
                "{name} gist must describe keeping Deck order and never 'Shuffle Deck', got: {gist_text}"
            );
        }

        // Gishki Diviner: returning an already-top revealed card to the top of the Deck.
        {
            let desc = "Once per turn: You can declare 1 card name; reveal the top card of your Deck, and if it is the declared card, add it to your hand. Otherwise, return it to the top of the Deck.";
            let ct = CardType::MONSTER | CardType::EFFECT;
            let doc = compile_card_text(desc, Some(ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            assert!(
                steps
                    .iter()
                    .all(|s| s.sub_detail != SubActionDetail::ShuffleDeck),
                "Gishki Diviner must NOT emit ShuffleDeck, got {steps:?}"
            );
            let ret_top = steps
                .iter()
                .find(|s| s.sub_detail == SubActionDetail::KeepDeckOrder)
                .expect("Gishki Diviner KeepDeckOrder step");
            assert_eq!(ret_top.action, ActionKind::RevealOrLook);
            assert_eq!(ret_top.from_zones, vec![DuelZone::Deck]);
            assert_eq!(ret_top.to_zone, None);
            assert_eq!(
                ygo_psct_core::board_aura::visual_step_action_verb(ret_top),
                "Return to Top"
            );
        }

        // Top Share: revealing 1 card from anywhere in the Deck and placing it on top is a real
        // `Deck -> Deck` `PlaceOnTopOrBottomOfDeck` move for BOTH players.
        {
            let desc = "Reveal 1 card from your Deck and place it on top of your Deck, then your opponent reveals 1 card from their Deck and places it on top of their Deck. You can only activate 1 \"Top Share\" per turn.";
            let ct = CardType::SPELL;
            let doc = compile_card_text(desc, Some(ct), None);
            let steps: Vec<VisualStep> = doc.all_visual_steps().into_iter().cloned().collect();
            assert!(
                steps.iter().all(|s| !matches!(
                    s.sub_detail,
                    SubActionDetail::ShuffleDeck | SubActionDetail::KeepDeckOrder
                )),
                "Top Share must NOT emit ShuffleDeck or KeepDeckOrder, got {steps:?}"
            );
            let place_steps: Vec<&VisualStep> = steps
                .iter()
                .filter(|s| {
                    s.action == ActionKind::Move
                        && s.sub_detail == SubActionDetail::PlaceOnTopOrBottomOfDeck
                        && s.from_zones == vec![DuelZone::Deck]
                        && s.to_zone == Some(DuelZone::Deck)
                })
                .collect();
            assert_eq!(
                place_steps.len(),
                2,
                "Top Share must keep Deck -> Deck PlaceOnTopOrBottomOfDeck for BOTH players, got {steps:?}"
            );
        }

        // Defect 2: Coordinated affirmative drawbacks in a `but`-tail after a `cannot` conjunct
        // must NOT be suppressed by a clause-wide negation check.
        {
            let desc = "Tribute 1 \"Cyber Dragon\"; Special Summon 1 Fusion Monster from your Extra Deck that lists a \"Cyber Dragon\" monster as material, but it cannot attack directly, and is destroyed during the End Phase of the next turn. You can only activate 1 \"Cybernetic Revolution\" per turn.";
            let doc = compile_card_text(desc, Some(CardType::TRAP), None);
            let steps = doc.all_visual_steps();
            assert!(
                steps.iter().any(|s| s.timing == StepTiming::Resolution
                    && s.move_reason == Some(MoveReason::Destroy)
                    && s.from_zones.contains(&DuelZone::Field)
                    && s.to_zone == Some(DuelZone::GY)
                    && s.is_self_summon_drawback),
                "Cybernetic Revolution must emit delayed Destroy (Field -> GY) drawback, got {steps:?}"
            );
        }
        for (name, desc, ct) in [
            (
                "Fusion Armament",
                "Reveal 1 Fusion Monster in your Extra Deck, and Special Summon 1 of the Fusion Materials whose name is mentioned on that monster from your Extra Deck or GY, but until the end of your opponent's turn, it cannot attack and its effects (if any) are negated. You can only activate 1 \"Fusion Armament\" per turn.",
                CardType::SPELL,
            ),
            (
                "Spirit with Eyes of Blue",
                "1 Level 4 or lower Dragon or Spellcaster monster\nYou cannot Special Summon, except Dragon monsters. You can only use each of the following effects of \"Spirit with Eyes of Blue\" once per turn. If this card is Link Summoned: You can take 1 \"Mausoleum of White\" from your Deck and either add it to your hand or send it to the GY. You can Tribute this card; Special Summon 1 \"Blue-Eyes\" monster from your hand or GY, but if you Special Summoned an Effect Monster from your GY by this effect, it cannot attack and its effects are negated.",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            ),
            (
                "Superancient Deepsea King Coelacanth",
                "Once per turn: You can discard 1 card; Special Summon as many Level 4 or lower Fish monsters as possible from your Deck, but they cannot declare an attack and their effects are negated.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let steps = doc.all_visual_steps();
            assert!(
                steps.iter().any(|s| s.timing == StepTiming::Resolution
                    && s.action == ActionKind::Negate
                    && s.is_self_summon_drawback),
                "{name} must emit coordinated Negate drawback alongside 'cannot attack', got {steps:?}"
            );
        }
        // Negative controls for Defect 2: genuine prohibitions / relative mentions inside `cannot`
        // conjuncts must NOT emit spurious cleanup actions.
        {
            let soulfire = compile_card_text(
                "Target 1 \"Superheavy Samurai\" monster you control; its Level becomes 5, but cannot be destroyed by battle or by card effects.",
                Some(CardType::MONSTER | CardType::EFFECT),
                None,
            );
            assert!(
                soulfire
                    .all_visual_steps()
                    .iter()
                    .all(|s| s.move_reason != Some(MoveReason::Destroy)),
                "Negated 'but cannot be destroyed' must NOT emit Destroy step"
            );
            let vivid_tail = compile_card_text(
                "Target 1 card you control; return it to the hand, but for the rest of this turn, you cannot activate cards, or the effects of cards, with the same name that card had once it returned to the hand.",
                Some(CardType::TRAP),
                None,
            );
            assert_eq!(
                vivid_tail
                    .all_visual_steps()
                    .iter()
                    .filter(|s| s.move_reason == Some(MoveReason::Return))
                    .count(),
                1,
                "Vivid Tail must NOT emit a spurious second ReturnToHand from the negated 'cannot activate' conjunct"
            );
        }

        // Defect 3: Structural Link-pointer target controller inference preserves explicit
        // controllers on the target head NP while inferring `Either` for open Link-pointed targets.
        for (name, desc, ct, expected_ctrl) in [
            (
                "Backup Operator",
                "You can target 1 face-up monster that a Link Monster you control points to; Special Summon this card from your hand, and if you do, return that monster to the hand.",
                CardType::MONSTER | CardType::EFFECT,
                TargetController::Either,
            ),
            (
                "Trickstar Mandrake",
                "If this card is sent to the GY as Link Material for the Link Summon of a \"Trickstar\" monster: You can target 1 monster an opponent's Link Monster points to; destroy it.",
                CardType::MONSTER | CardType::EFFECT,
                TargetController::Either,
            ),
            (
                "Self-restricted Link-pointed target",
                "Target 1 monster you control that a Link Monster points to; it gains 1000 ATK until the end of this turn.",
                CardType::SPELL,
                TargetController::SelfControl,
            ),
            (
                "Opponent-restricted Link-pointed target",
                "Target 1 monster your opponent controls that a Link Monster you control points to; destroy it.",
                CardType::SPELL,
                TargetController::OpponentControl,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let cost = doc
                .monster_blocks
                .iter()
                .flat_map(|b| b.all_sentences())
                .find_map(|s| s.cost_or_target.as_ref().filter(|c| c.targets))
                .unwrap_or_else(|| panic!("{name}: missing targeting cost"));
            assert_eq!(
                cost.target_controller, expected_ctrl,
                "{name}: wrong cost.target_controller"
            );
        }
        // Verify OpponentControl propagates cleanly into the resolution Destroy step too.
        {
            let doc = compile_card_text(
                "Target 1 monster your opponent controls that a Link Monster you control points to; destroy it.",
                Some(CardType::SPELL),
                None,
            );
            let destroy = doc
                .all_visual_steps()
                .into_iter()
                .find(|s| s.move_reason == Some(MoveReason::Destroy))
                .expect("Destroy step");
            assert_eq!(destroy.from_controller, TargetController::OpponentControl);
        }

        // Defect 4: Single-spec `ChangeStat` / `Negate` followed by a trailing `, but all ...` or
        // `, and all ...` sibling protection/prohibition frame must NOT leak `CountSpec::All` or
        // the sibling frame's controller.
        {
            let doc = compile_card_text(
                "Target 1 face-up monster you control; it gains 1000 ATK, but all monsters you control cannot be destroyed by battle this turn.",
                Some(CardType::SPELL),
                None,
            );
            let stat_step = doc
                .all_visual_steps()
                .into_iter()
                .find(|s| s.action == ActionKind::ChangeStat)
                .expect("ChangeStat step");
            assert_eq!(
                stat_step.count,
                CountSpec::Exact(1),
                "Single-spec ChangeStat followed by ', but all ...' must stay CountSpec::Exact(1), got {stat_step:?}"
            );
            assert_eq!(stat_step.from_controller, TargetController::SelfControl);

            // Also confirm `bound_verb_arg_end` splits at `, but` even when `raw_end == tokens.len()`.
            let toks = ygo_psct_core::lexer::tokenize_psct(
                "it gains 1000 ATK, but all monsters you control cannot be destroyed by battle this turn.",
            );
            let bound = ygo_psct_core::query::bound_verb_arg_end(&toks, 1, toks.len());
            assert!(
                bound < toks.len() && toks[bound].tok == Token::Comma,
                "bound_verb_arg_end must stop before ', but' even when raw_end == tokens.len(), got {bound}"
            );
        }
        {
            let doc = compile_card_text(
                "Target 1 face-up monster your opponent controls; negate its effects, and all monsters you control are unaffected by Trap effects this turn.",
                Some(CardType::SPELL),
                None,
            );
            let neg_step = doc
                .all_visual_steps()
                .into_iter()
                .find(|s| s.action == ActionKind::Negate)
                .expect("Negate step");
            assert_eq!(
                neg_step.count,
                CountSpec::Exact(1),
                "Single-spec Negate followed by ', and all ... are unaffected' must stay CountSpec::Exact(1), got {neg_step:?}"
            );
            assert_eq!(
                neg_step.from_controller,
                TargetController::OpponentControl,
                "Single-spec Negate must preserve OpponentControl from target and NOT leak SelfControl from sibling frame, got {neg_step:?}"
            );
            assert_ne!(
                neg_step.affected_controller,
                TargetController::SelfControl,
                "Single-spec Negate must NOT leak SelfControl from sibling frame into affected_controller, got {neg_step:?}"
            );
        }
        // Positive control for universal `All` on the owning predicate frame itself.
        {
            let doc = compile_card_text(
                "All \"Gagaga\" monsters you currently control gain 500 ATK.",
                Some(CardType::SPELL),
                None,
            );
            let stat_step = doc
                .all_visual_steps()
                .into_iter()
                .find(|s| s.action == ActionKind::ChangeStat)
                .expect("Gagaga ChangeStat step");
            assert_eq!(stat_step.count, CountSpec::All);
        }
    }

    #[test]
    fn round3_unify_shuffle_deck_verb_and_asyndetic_but_tail_drawbacks() {
        use ygo_psct_core::board_aura::visual_step_action_verb;

        // 1. Unified `visual_step_action_verb` must return `"Shuffle Deck"` for `ShuffleDeck`.
        let shuffle_doc = compile_card_text(
            "Your opponent shuffles their Deck.",
            Some(CardType::SPELL),
            None,
        );
        let shuffle_step = shuffle_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| {
                s.action == ActionKind::DeclareOrRule
                    && s.sub_detail == SubActionDetail::ShuffleDeck
            })
            .expect("ShuffleDeck visual step");
        assert_eq!(visual_step_action_verb(shuffle_step), "Shuffle Deck");

        // 2. Asyndetic comma-coordinated drawback conjuncts in `split_but_tail_conjuncts`.
        let cattle_call = compile_card_text(
            "Send 1 face-up monster you control to the GY, whose original Type is Beast, Beast-Warrior, or Winged Beast; Special Summon 1 monster from your Extra Deck with the same original Type, but it cannot attack, its effects are negated, also it is destroyed during the End Phase. You can only activate 1 \"Cattle Call\" per turn.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let cc_steps = cattle_call.all_visual_steps();
        assert!(
            cc_steps.iter().any(|s| s.action == ActionKind::Negate),
            "Cattle Call must emit Negate drawback step: {cc_steps:?}"
        );
        assert!(
            cc_steps
                .iter()
                .any(|s| s.move_reason == Some(MoveReason::Destroy)),
            "Cattle Call must emit Destroy drawback step: {cc_steps:?}"
        );

        let lunalight_tiger = compile_card_text(
            "[ Pendulum Effect ]\nOnce per turn: You can target 1 \"Lunalight\" monster in your Graveyard; Special Summon it, but it cannot attack, its effects are negated, also it is destroyed during the End Phase.\n----------------------------------------\n[ Monster Effect ]\nIf this card on the field is destroyed by battle or card effect: You can target 1 \"Lunalight\" monster in your Graveyard; Special Summon it. You can only use this effect of \"Lunalight Tiger\" once per turn.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM),
            None,
        );
        let lt_steps = lunalight_tiger.all_visual_steps();
        assert!(
            lt_steps.iter().any(|s| s.action == ActionKind::Negate),
            "Lunalight Tiger must emit Negate drawback step: {lt_steps:?}"
        );
        assert!(
            lt_steps
                .iter()
                .any(|s| s.move_reason == Some(MoveReason::Destroy)),
            "Lunalight Tiger must emit Destroy drawback step: {lt_steps:?}"
        );

        let dark_creator = compile_card_text(
            "You can Special Summon this card (from your hand) by Tributing 2 Fiend and/or Fairy monsters. Cannot be destroyed by battle. Once per turn: You can Special Summon as many \"Dark Creator Tokens\" (Fiend/DARK/Level 10/ATK 3000/DEF 1000) as possible, but they cannot attack directly or be destroyed by battle, destroy them when this card is destroyed, also you cannot Special Summon for the rest of this turn. If a monster(s) is destroyed by battle: Inflict 700 damage to your opponent.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let dc_steps = dark_creator.all_visual_steps();
        assert!(
            dc_steps
                .iter()
                .any(|s| s.move_reason == Some(MoveReason::Destroy)),
            "Dark Creator must emit comma-coordinated Destroy drawback step: {dc_steps:?}"
        );

        // Controls: leading conditional/temporal comma clauses inside `but ...` must stay intact.
        let fusion_armament = compile_card_text(
            "Reveal 1 Fusion Monster in your Extra Deck and Special Summon 1 of the Fusion Materials whose name is mentioned on that card from your Extra Deck or GY, but until the end of your opponent's turn, it cannot attack, and its effects (if any) are negated. You can only activate 1 \"Fusion Armament\" per turn.",
            Some(CardType::SPELL),
            None,
        );
        assert!(
            fusion_armament
                .all_visual_steps()
                .iter()
                .any(|s| s.action == ActionKind::Negate),
            "Fusion Armament control must keep Negate drawback"
        );
    }

    #[test]
    fn pass_e1_aura_scope_onfield_precision_workstreams_a_and_b() {
        use ygo_psct_core::board_aura::extract_board_aura_state;

        let has_on_field = |zones: &[DuelZone]| {
            zones.iter().any(|z| {
                matches!(
                    z,
                    DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
                )
            })
        };

        // Workstream A: genuine continuous, lingering, bullet-state, and non-Equip equip auras
        // must emit an on-field zone into `aura_scope_zones`.
        let workstream_a: &[(&str, CardType, &str)] = &[
            (
                "Smile Universe",
                CardType::SPELL | CardType::QUICKPLAY,
                "Special Summon as many face-up Pendulum Monsters from your Extra Deck as possible, but they have their effects negated (if any), then your opponent gains LP equal to the total original ATK of those Special Summoned monsters. You cannot Normal or Special Summon other monsters, or attack, during the turn you activate this card.",
            ),
            (
                "Lose 1 Turn",
                CardType::TRAP | CardType::CONTINUOUS,
                "Activate only if you currently control no Special Summoned monsters. While a monster is face-up on the field, negate its effects during the turn that monster was Special Summoned. If an Effect Monster(s) is Special Summoned in Attack Position: Change it to Defense Position.",
            ),
            (
                "Beyond the Pendulum",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                "2 Effect Monsters, including a Pendulum Monster\nIf this card is Link Summoned in the Extra Monster Zone: You can pay 1200 LP; add 1 Pendulum Monster from your Deck to your hand, but for the rest of this turn, unless you Pendulum Summon after this effect resolves, you cannot activate monster effects, and the effects of any cards in your Pendulum Zones are negated. If 2 monsters with different original Levels are Pendulum Summoned at the same time to the zones this card points to: You can target 2 cards on the field; destroy them. You can only use this effect of \"Beyond the Pendulum\" once per turn.",
            ),
            (
                "Scrap Fist",
                CardType::SPELL | CardType::QUICKPLAY,
                "Target 1 \"Junk Warrior\" you control; if it battles an opponent's monster this turn while you control it, apply these effects.\n● Your opponent cannot activate cards or effects until the end of the Damage Step.\n● If it attacks a Defense Position monster, inflict piercing battle damage to your opponent.\n● Double any battle damage your opponent takes.\n● It cannot be destroyed by battle.\n● Destroy the opponent's monster that battled it at the end of the Damage Step.",
            ),
            (
                "Fiendsmith's Agnumday",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                "2+ monsters, including a LIGHT Fiend monster\nOnce per turn (Quick Effect): You can target 1 LIGHT non-Link Fiend monster in your GY; Special Summon it, and if you do, equip this card you control to that monster as an Equip Spell with the following effects.\n● The equipped monster gains ATK equal to the total Link Rating of Link Monsters equipped to it x 600.\n● If the equipped monster attacks a Defense Position monster, inflict piercing battle damage to your opponent.",
            ),
            (
                "Capacitor Stalker",
                CardType::MONSTER | CardType::EFFECT,
                "When this card is Normal Summoned: You can target 1 other Cyberse monster you control; while this face-up monster is on the field, that monster gains 800 ATK. If this card in the Monster Zone is destroyed by a card effect and sent to the GY: Each player takes 800 damage. You can only use this effect of \"Capacitor Stalker\" once per turn.",
            ),
            (
                "Morphtronic Scopen",
                CardType::MONSTER | CardType::EFFECT | CardType::TUNER,
                "● While in Attack Position: Once per turn, you can Special Summon 1 Level 4 \"Morphtronic\" monster from your hand. Destroy it during the End Phase.\n● While in Defense Position: While this card is in face-up Defense Position, it is Level 4.",
            ),
            (
                "Dark Magic Mirror Force",
                CardType::TRAP,
                "When an opponent's monster declares an attack, or an opponent's monster effect is activated that would destroy a monster(s) on the field, while a monster that mentions \"Shining Sarcophagus\" is on the field: Destroy as many Attack Position monsters your opponent controls as possible, then if you control \"Dark Magician\", inflict 500 damage to your opponent for each monster destroyed, also for the rest of this turn after this card resolves, the first time each monster you control that mentions \"Shining Sarcophagus\" would be destroyed by battle or card effect, it is not destroyed.",
            ),
        ];
        for &(name, ct, desc) in workstream_a {
            let doc = compile_card_text(desc, Some(ct), None);
            let aura = extract_board_aura_state(Some(&doc), None, &[], Some(ct), (0, 0));
            assert!(
                has_on_field(&aura.aura_scope_zones),
                "Workstream A ({name}) must emit an on-field aura scope zone, got {:?}",
                aura.aura_scope_zones
            );
        }

        // Workstream B: one-shot snapshots, target-attached per-card modifiers, player-only
        // rules, and GY-only auras must NOT emit an on-field zone into `aura_scope_zones`.
        let workstream_b: &[(&str, CardType, &str)] = &[
            (
                "Junora the Power Patron of Tuning",
                CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO,
                "1 Tuner + 2 non-Tuners\nFor this card's Synchro Summon, you can treat 1 monster in your center Main Monster Zone as a Tuner. If this card is Synchro Summoned: You can negate the effects of all face-up cards your opponent controls. (Quick Effect): You can activate this effect; monsters your opponent controls in the same column as the \"Elfnote\" monster(s) you control cannot be used as material for a Fusion, Synchro, Xyz, or Link Summon, until the end of this turn. You can only use this effect of \"Junora the Power Patron of Tuning\" once per turn.",
            ),
            (
                "Destiny HERO - Dangerous",
                CardType::MONSTER | CardType::EFFECT | CardType::FUSION,
                "1 \"Destiny HERO\" monster + 1 DARK Effect Monster\n(Quick Effect): You can discard 1 card; send 1 \"Destiny HERO\" monster from your hand or Deck to the GY, and if you do, \"Destiny HERO\" monsters you control gain 200 ATK for each \"Destiny HERO\" monster in your GY until the end of this turn. You can only use this effect of \"Destiny HERO - Dangerous\" once per turn.",
            ),
            (
                "Galaxy-Eyes Cipher X Dragon",
                CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
                "2 Level 10 monsters\nOnce per turn, you can also Xyz Summon \"Galaxy-Eyes Cipher X Dragon\" by using a \"Cipher Dragon\" monster you control as material. (Transfer its materials to this card.) You can detach 2 materials from this card; your opponent cannot target LIGHT monsters you control with card effects, until the end of your opponent's turn. Once per turn, during your Standby Phase: You can return 1 Rank 9 or lower Dragon Xyz Monster from your GY to the Extra Deck, then you can Special Summon that monster from your Extra Deck, by using this card you control as material. (This is treated as an Xyz Summon. Transfer this card's materials to the Summoned monster.)",
            ),
            (
                "Gouki The Master Ogre",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                "2+ \"Gouki\" monsters\nOnce per turn (Quick Effect): You can return to the hand any number of \"Gouki\" monsters you control that this card points to, then target the same number of face-up cards your opponent controls; they have their effects negated until the end of this turn. This card can attack all monsters your opponent controls, once each. If your opponent controls a face-up monster(s), this card can only target their monster with the highest ATK for attacks (your choice, if tied).",
            ),
            (
                "Raidraptor - Rudder Strix",
                CardType::MONSTER | CardType::EFFECT,
                "If this card is Special Summoned from the hand by the effect of a \"Raidraptor\" card, or Normal Summoned: You can inflict 600 damage to your opponent. When an opponent's monster declares an attack that targets this card: You can Special Summon up to 2 \"Raidraptor\" monsters from your hand, and if you do, monsters your opponent controls cannot target those monsters for attacks this turn.",
            ),
            (
                "Head Judging",
                CardType::TRAP | CardType::CONTINUOUS,
                "When a monster on the field activates its effect: You can make the activating player toss a coin and call it. If they call it right, send this card to the GY. If they call it wrong, negate that effect's activation, and if you do, change control of that monster to their opponent. You can only use this effect of \"Head Judging\" once per turn.",
            ),
            (
                "Ocean Dragon Lord - Kairyu-Shin",
                CardType::MONSTER | CardType::EFFECT,
                "While \"Umi\" is on the field, each player can only control 1 face-up non-WATER monster. (If a player controls 2 or more, they must send some to the GY so they only control 1.) During your Main Phase: You can add from your Deck to your hand 1 \"Umi\", 1 \"Kairyu-Shin\" Spell/Trap, or 1 \"Sea Stealth\" Spell/Trap. You can only use this effect of \"Ocean Dragon Lord - Kairyu-Shin\" once per turn.",
            ),
            (
                "Photon Thrasher",
                CardType::MONSTER | CardType::EFFECT | CardType::SPSUMMON,
                "Cannot be Normal Summoned/Set. Must first be Special Summoned (from your hand) while you control no monsters. Cannot attack if you control another monster.",
            ),
            (
                "Dark Snake Syndrome",
                CardType::SPELL | CardType::CONTINUOUS,
                "During each of your Standby Phases: Inflict damage to both players. This damage begins at 200 and is doubled during each of your following Standby Phases.",
            ),
            (
                "Gravekeeper's Chief",
                CardType::MONSTER | CardType::EFFECT,
                "You can only control 1 face-up \"Gravekeeper's Chief\". Your GY is unaffected by \"Necrovalley\". When this card is Tribute Summoned: You can target 1 \"Gravekeeper's\" monster in your GY; Special Summon that target.",
            ),
        ];
        for &(name, ct, desc) in workstream_b {
            let doc = compile_card_text(desc, Some(ct), None);
            let aura = extract_board_aura_state(Some(&doc), None, &[], Some(ct), (0, 0));
            assert!(
                !has_on_field(&aura.aura_scope_zones),
                "Workstream B ({name}) must NOT emit an on-field aura scope zone, got {:?}",
                aura.aura_scope_zones
            );
        }
    }

    #[test]
    fn pass_e1_critic_fixes_lingering_negate_equipped_condition_and_plural_field_group() {
        let has_on_field = |zones: &[DuelZone]| {
            zones.iter().any(|z| {
                matches!(
                    z,
                    DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
                )
            })
        };

        // Defect 1: `Rank-Down-Magic Numeron Fall` must NOT emit an on-field aura FP,
        // while `Future Drive` must continue emitting its on-field aura scope.
        let rdm_ct = CardType::SPELL;
        let rdm_doc = compile_card_text(
            "Target 1 \"Utopia\" monster you control; Special Summon from your Extra Deck, 1 \"Utopia\" monster with a lower Rank than that monster you control, by using it as the Xyz Material. (This Special Summon is treated as an Xyz Summon. Xyz Materials attached to it also become Xyz Materials on the Summoned monster.) The monster Xyz Summoned by this effect gains this effect.\n● If this card attacks, or is attacked by, an opponent's monster, the opponent's monster's effects are negated during the Battle Phase only.",
            Some(rdm_ct),
            None,
        );
        let rdm_aura = extract_board_aura_state(Some(&rdm_doc), None, &[], Some(rdm_ct), (0, 0));
        assert!(
            !has_on_field(&rdm_aura.aura_scope_zones),
            "Rank-Down-Magic Numeron Fall must not emit on-field aura scope, got {:?}",
            rdm_aura.aura_scope_zones
        );

        let fd_ct = CardType::SPELL;
        let fd_doc = compile_card_text(
            "Target 1 \"Utopic Future\" Xyz Monster you control; apply the following effect(s) to that monster you control for the rest of this turn.\n● It can attack all monsters your opponent controls once each.\n● If it battles an opponent's monster, that monster's effects are negated during the Damage Step only.\n● Each time it destroys an opponent's monster by battle, inflict damage to your opponent equal to the destroyed monster's original ATK.\nYou can only activate 1 \"Future Drive\" per turn.",
            Some(fd_ct),
            None,
        );
        let fd_aura = extract_board_aura_state(Some(&fd_doc), None, &[], Some(fd_ct), (0, 0));
        assert!(
            has_on_field(&fd_aura.aura_scope_zones),
            "Future Drive must retain its on-field aura scope, got {:?}",
            fd_aura.aura_scope_zones
        );

        // Defect 2: Both Trap Monster (`Powerhold the Moving Battery`) and non-Trap-Monster
        // summon-method self-stat formulas referencing `"of the equipped monster"` must NOT
        // falsely trigger `is_while_equipped_condition` / on-field aura scope.
        for &(name, ct, desc) in &[
            (
                "Powerhold the Moving Battery",
                CardType::TRAP | CardType::CONTINUOUS,
                "Special Summon this card as an Effect Monster (Machine/EARTH/Level 4/ATK 0/DEF 2000), then, you can equip 1 Level 4 Machine \"Gadget\" monster from your hand or Deck to this card. (This card is also still a Trap.) If Summoned this way, this card gains ATK equal to double the ATK of the monster equipped to it by this effect.",
            ),
            (
                "Non-Trap-Monster Equipped Self-Stat Formula",
                CardType::MONSTER | CardType::EFFECT,
                "If Summoned this way, this card gains ATK equal to half the ATK of the equipped monster.",
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let aura = extract_board_aura_state(Some(&doc), None, &[], Some(ct), (0, 0));
            assert!(
                !has_on_field(&aura.aura_scope_zones),
                "{name} must not emit on-field aura scope, got {:?}",
                aura.aura_scope_zones
            );
        }

        // Defect 3: `Shooting Star Dragon` and `Shootingcode Talker` must NOT falsely trigger
        // `is_plural_field_group` from right-hand scalar counts or attack objects.
        for &(name, ct, desc) in &[
            (
                "Shooting Star Dragon",
                CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO,
                "1 Tuner Synchro Monster + \"Stardust Dragon\"\nOnce per turn: You can excavate the top 5 cards of your Deck, shuffle them back in, also this card's maximum number of attacks per Battle Phase this turn equals the number of Tuner monsters excavated. Once per turn, when a card or effect is activated that would destroy a card(s) on the field (Quick Effect): You can negate the effect, and if you do, destroy it. Once per turn, when an opponent's monster declares an attack: You can target the attacking monster; banish this card, and if you do, negate that attack. During the next End Phase: Special Summon this card banished by this effect.",
            ),
            (
                "Shootingcode Talker",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                "2+ Cyberse monsters\nAt the start of your Battle Phase: You can activate this effect; this Battle Phase, this card can make attacks on your opponent's monsters, up to the number of monsters this card currently points to +1, but this turn, when it attacks your opponent's only monster, this card loses 400 ATK during that damage calculation only. At the end of each Battle Phase: You can draw cards equal to the number of monsters this card destroyed by battle this turn.",
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let aura = extract_board_aura_state(Some(&doc), None, &[], Some(ct), (0, 0));
            assert!(
                !has_on_field(&aura.aura_scope_zones),
                "{name} must not emit on-field aura scope, got {:?}",
                aura.aura_scope_zones
            );
        }
    }

    #[test]
    fn pass_e2_workstream_a_cross_clause_provenance_and_multi_target_group_binding() {
        use ygo_psct_core::types::Block;
        use ygo_psct_core::visualizer::{MoveReason, StepTiming};

        // 1. Penguin Cleric: post-event GY provenance propagates onto target + SpecialSummon.
        let cleric = compile_card_text(
            "If a \"Penguin\" monster(s) is sent from your Monster Zone to your GY by an opponent's card, even during the Damage Step: You can target 1 of them; discard this card, and if you do, Special Summon that monster in face-down Defense Position. You can only use this effect of \"Penguin Cleric\" once per turn. Once per turn: You can target 1 \"Penguin\" monster you control; it gains 600 ATK until the end of the turn, and you gain 600 LP.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let cleric_steps = cleric.all_visual_steps();
        let cleric_ss = cleric_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Penguin Cleric must have a SpecialSummon step");
        assert_eq!(cleric_ss.from_zones, vec![DuelZone::GY]);
        let cleric_first_target = cleric
            .monster_blocks
            .iter()
            .find_map(|b| match b {
                Block::NumberedEffect { sentences, .. } => {
                    sentences.first().and_then(|s| s.cost_or_target.as_ref())
                }
                _ => None,
            })
            .expect("Penguin Cleric first sentence target");
        assert_eq!(cleric_first_target.target_zones, vec![DuelZone::GY]);

        // 2. Quill Pen of Gulldos: distinct multi-target groups bind GY->Deck and OnField->Hand
        //    without cartesian cross-product edges.
        let quill = compile_card_text(
            "Target 2 WIND monsters in your GY and 1 card on the field; shuffle both of those first 2 targets into your Deck, and if you do, return the other to the hand.",
            Some(CardType::SPELL),
            None,
        );
        let quill_steps = quill.all_visual_steps();
        let to_deck = quill_steps
            .iter()
            .find(|s| {
                s.move_reason == Some(MoveReason::Return) && s.to_zone == Some(DuelZone::Deck)
            })
            .expect("Quill Pen shuffle-to-Deck step");
        let to_hand = quill_steps
            .iter()
            .find(|s| {
                s.move_reason == Some(MoveReason::Return) && s.to_zone == Some(DuelZone::Hand)
            })
            .expect("Quill Pen return-to-Hand step");
        assert_eq!(to_deck.from_zones, vec![DuelZone::GY]);
        assert!(
            to_hand.from_zones.iter().all(|z| matches!(
                z,
                DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
            )) && !to_hand.from_zones.is_empty(),
            "Quill Pen return-to-hand must source from Field only, got {:?}",
            to_hand.from_zones
        );

        // 3. Infinitrack River Stormer: battle-destroyed monster attaches from GY, not Field.
        let stormer = compile_card_text(
            "2 Level 5 monsters\nWhen this card destroys an opponent's monster by battle: You can attach that monster to this card as material. You can only use each of the following effects of \"Infinitrack River Stormer\" once per turn.\n● You can detach 1 material from this card; take 1 EARTH Machine monster from your Deck, and either add it to your hand or send it to the GY.\n● If this card is in your GY: You can Tribute 1 Machine Link Monster; Special Summon this card in Defense Position.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::XYZ),
            None,
        );
        let stormer_attach = stormer
            .all_visual_steps()
            .into_iter()
            .find(|s| {
                s.move_reason == Some(MoveReason::Attach) && s.timing == StepTiming::Resolution
            })
            .expect("Infinitrack River Stormer attach step");
        assert_eq!(stormer_attach.from_zones, vec![DuelZone::GY]);

        // 4. Neo-Spacian Aqua Dolphin: destroying the chosen hand monster moves from Hand -> GY.
        let dolphin = compile_card_text(
            "Once per turn: You can discard 1 card; look at your opponent's hand and choose 1 monster. If you control a monster with ATK greater than or equal to the ATK of the chosen card, destroy the chosen card, and if you do, inflict 500 damage to your opponent. Otherwise, take 500 damage.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let dolphin_destroy = dolphin
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Aqua Dolphin destroy step");
        assert_eq!(dolphin_destroy.from_zones, vec![DuelZone::Hand]);
    }

    #[test]
    fn pass_e2_workstream_b_default_zone_and_self_range_leakage_elimination() {
        use ygo_psct_core::types::Block;
        use ygo_psct_core::visualizer::{MoveReason, StepTiming, SubActionDetail};

        // 1. Zap Mustung & Red-Eyes Black Fullmetal Dragon: pure summon restrictions must NOT
        //    set `has_inherent_summon_proc` or fabricate Hand->OnField / Tribute cost steps.
        let zap = compile_card_text(
            "Cannot be Normal Summoned/Set. Must be Special Summoned by a card effect during your Main Phase 1, cannot be Special Summoned by other ways, and cannot be Special Summoned if you have Special Summoned this turn. Twice per turn, this card cannot be destroyed by battle. Each turn, the turn player can only Special Summon a number of times up to their number of attacks conducted (and reached the Damage Step) this turn.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::SPSUMMON),
            None,
        );
        assert!(
            zap.monster_blocks.iter().all(|b| !matches!(
                b,
                Block::SummonCondition {
                    has_inherent_summon_proc: true,
                    ..
                }
            )),
            "Zap Mustung must not have has_inherent_summon_proc=true"
        );
        assert!(
            zap.all_visual_steps()
                .iter()
                .all(|s| s.move_reason != Some(MoveReason::SpecialSummon)),
            "Zap Mustung must not fabricate SpecialSummon steps"
        );

        let fullmetal = compile_card_text(
            "Cannot be Normal Summoned/Set. Must first be Special Summoned with \"Max Metalmorph\" that was activated by Tributing a Level 5 or higher Dragon monster. You can reveal this card in your hand; Set 1 \"Metalmorph\" Trap from your Deck, and if you do, shuffle this card into the Deck. When your opponent activates a card or effect (Quick Effect): You can negate the activation, then you can inflict damage to your opponent equal to the original ATK of 1 Attack Position monster your opponent controls. You can only use each effect of \"Red-Eyes Black Fullmetal Dragon\" once per turn.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::SPSUMMON),
            None,
        );
        assert!(
            fullmetal.monster_blocks.iter().all(|b| !matches!(
                b,
                Block::SummonCondition {
                    has_inherent_summon_proc: true,
                    ..
                }
            )),
            "Red-Eyes Black Fullmetal Dragon must not have has_inherent_summon_proc=true"
        );
        assert!(
            fullmetal.all_visual_steps().iter().all(|s| {
                s.move_reason != Some(MoveReason::Tribute)
                    && s.move_reason != Some(MoveReason::SpecialSummon)
            }),
            "Red-Eyes Black Fullmetal Dragon must not fabricate Tribute or SpecialSummon steps"
        );

        // 2. Rage with Eyes of Blue: compound self+other resolution banish isolates `this card`
        //    so Hand/GY never leak onto `targets_self`.
        let rage = compile_card_text(
            "Banish this card, and as many cards as possible from your hand, field, and GY, face-down, and if you do, Special Summon up to 3 copies of \"Blue-Eyes White Dragon\" from your Deck. You cannot Normal or Special Summon monsters the turn you activate this card, except \"Blue-Eyes White Dragon\".",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let rage_steps = rage.all_visual_steps();
        let self_banish = rage_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Banish) && s.targets_self)
            .expect("Rage with Eyes of Blue self-banish step");
        assert!(
            !self_banish.from_zones.contains(&DuelZone::Hand)
                && !self_banish.from_zones.contains(&DuelZone::GY),
            "Rage with Eyes of Blue self-banish must not leak Hand/GY, got {:?}",
            self_banish.from_zones
        );

        // 3. Latency: prior-location `"added from your GY to your hand"` sets self_in_hand only.
        let latency = compile_card_text(
            "If this card is added from your GY to your hand by a card effect: You can Special Summon it from your hand. If this card Summoned this way is sent to the GY as Link Material: You can draw 1 card. You can only use each effect of \"Latency\" once per turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let latency_cond1 = latency
            .monster_blocks
            .iter()
            .find_map(|b| match b {
                Block::NumberedEffect { sentences, .. } => {
                    sentences.first().and_then(|s| s.condition.as_ref())
                }
                _ => None,
            })
            .expect("Latency sentence 1 condition");
        assert!(latency_cond1.self_in_hand);
        assert!(!latency_cond1.self_in_gy);

        // 4. Enneapolis: `"place it in your Pendulum Zone"` from an on-field flipped monster
        //    must originate from on-field rather than falling back to `[Hand, Deck, GY]`.
        let enneapolis = compile_card_text(
            "(This card is always treated as an \"Enneacraft\" card.)\nOnce per turn, during the End Phase: Remove all E.C. Counters from your field, and if you do, your opponent takes 900 damage for each. You can only use each of the following effects of \"Enneapolis\" once per turn. You can target any number of \"Enneacraft\" Pendulum Monster Cards you control; return them to the hand. If an \"Enneacraft\" Pendulum Monster(s) you control is flipped face-up during the Main Phase: You can choose 1 of them and either return it to the hand or place it in your Pendulum Zone.",
            Some(CardType::SPELL | CardType::FIELD),
            None,
        );
        let place_pend = enneapolis
            .all_visual_steps()
            .into_iter()
            .find(|s| {
                s.timing == StepTiming::Resolution
                    && s.to_zone == Some(DuelZone::SpellTrapZone)
                    && s.sub_detail == SubActionDetail::PlaceInPendulumZone
            })
            .expect("Enneapolis place-in-Pendulum-Zone step");
        assert!(
            !place_pend.from_zones.contains(&DuelZone::Hand)
                && !place_pend.from_zones.contains(&DuelZone::Deck)
                && !place_pend.from_zones.contains(&DuelZone::GY),
            "Enneapolis place-in-Pendulum-Zone must not fall back to Hand/Deck/GY, got {:?}",
            place_pend.from_zones
        );
    }

    #[test]
    fn pass_e2_critic_four_defects_regressions() {
        use ygo_psct_core::visualizer::{MoveReason, StepTiming};

        // Defect 1: Scope `resolve_multi_target_group_zones` to the verb's direct object
        // (before destination `"to"` obliques) + recognize definite Spell/Trap object forms.
        let bufo = compile_card_text(
            "When this card is Normal Summoned: You can target 1 \"Attraction\" Trap in your GY and 1 face-up monster your opponent controls; equip that Trap to your opponent's monster. Once per turn (Quick Effect): You can target 1 of your \"Attraction\" Traps equipped to a monster; equip it to 1 \"Amazement\" monster you control or 1 face-up monster your opponent controls.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let bufo_first_equip = bufo
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Equip))
            .expect("Amazement Ambassador Bufo first Equip step");
        assert_eq!(
            bufo_first_equip.from_zones,
            vec![DuelZone::GY],
            "Amazement Ambassador Bufo must equip Trap from [GY], not MonsterZone"
        );

        let swords = compile_card_text(
            "Target 1 Equip Spell Card in your Graveyard and 1 appropriate face-up monster on the field; Special Summon this card as an Effect Monster (Spellcaster-Type/LIGHT/Level 4/ATK 0/DEF 0), and if you do, equip the Equip Spell Card to that monster. (This card is also still a Trap Card.) If this card leaves the field, destroy that Equip Spell Card.",
            Some(CardType::TRAP),
            None,
        );
        let swords_equip = swords
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Equip))
            .expect("Swords at Dawn Equip step");
        assert_eq!(
            swords_equip.from_zones,
            vec![DuelZone::GY],
            "Swords at Dawn must equip the Equip Spell Card from [GY], not Field"
        );

        // Defect 2: Possessive anaphoric `"your targeted monster"` does NOT fabricate MonsterZone
        // and resolves through `resolve_multi_target_group_zones` to `[Banished]`.
        let keaf = compile_card_text(
            "If a Fish monster is on the field: You can Special Summon this card from your hand. If a monster(s) is Special Summoned to your opponent's field (except during the Damage Step): You can target 1 of those monsters and 1 of your banished Level 6 or lower Fish monsters; banish both that opponent's monster and this card, and if you do, Special Summon your targeted monster. During the Standby Phase of the next turn after this card was banished: You can Special Summon this banished card. You can only use each effect of \"Keaf, Murk of the Ghoti\" once per turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let keaf_non_self_ss = keaf
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon) && !s.targets_self)
            .expect("Keaf non-self SpecialSummon step");
        assert_eq!(
            keaf_non_self_ss.from_zones,
            vec![DuelZone::Banished],
            "Keaf 'Special Summon your targeted monster' must source from [Banished]"
        );

        // Defect 3: Preserve cross-player Hand->Hand (`Magical Contract Door`) while preventing
        // self-to-self Hand->Hand leakage (`Gunkan Suship Daily Special`).
        let contract_door = compile_card_text(
            "Add 1 Spell Card from your hand to your opponent's hand, then add 1 Level 7 or 8 DARK monster from your Deck to your hand.",
            Some(CardType::SPELL),
            None,
        );
        assert!(
            contract_door.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Resolution
                    && s.from_zones == vec![DuelZone::Hand]
                    && s.to_zone == Some(DuelZone::Hand)
            }),
            "Magical Contract Door must preserve cross-player Hand -> Hand transfer"
        );

        let gunkan = compile_card_text(
            "When you activate this card, you can also reveal 1 \"Gunkan Suship Shari\" in your hand; reveal 3 \"Gunkan\" monsters from your Deck, your opponent chooses 1 for you to add to your hand, and you shuffle the rest into your Deck. If you revealed \"Gunkan Suship Shari\" in your hand at activation, you can choose the card to add to your hand, instead of your opponent choosing.",
            Some(CardType::TRAP),
            None,
        );
        assert!(
            gunkan.all_visual_steps().into_iter().all(|s| {
                !(s.timing == StepTiming::Resolution
                    && s.from_zones.contains(&DuelZone::Hand)
                    && s.to_zone == Some(DuelZone::Hand))
            }),
            "Gunkan Suship Daily Special must emit zero Hand -> Hand steps"
        );

        // Defect 4: Compound self+other split preserves sibling zones when explicitly named
        // (`Rage with Eyes of Blue` keeps Field on other_step; `Mirror Force Launcher` keeps GY).
        let rage = compile_card_text(
            "Banish this card, and as many cards as possible from your hand, field, and GY, face-down, and if you do, Special Summon up to 3 copies of \"Blue-Eyes White Dragon\" from your Deck. You cannot Normal or Special Summon monsters the turn you activate this card, except \"Blue-Eyes White Dragon\".",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let rage_other_banish = rage
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Banish) && !s.targets_self)
            .expect("Rage with Eyes of Blue non-self Banish step");
        assert!(
            rage_other_banish.from_zones.contains(&DuelZone::Hand)
                && rage_other_banish.from_zones.contains(&DuelZone::GY)
                && rage_other_banish.from_zones.iter().any(|z| matches!(
                    z,
                    DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
                )),
            "Rage with Eyes of Blue non-self Banish must preserve Hand, Field, and GY, got {:?}",
            rage_other_banish.from_zones
        );

        let mf_launcher = compile_card_text(
            "Once per turn, during your Main Phase: You can discard 1 monster; add 1 \"Mirror Force\" from your Deck or GY to your hand. If this Set card is destroyed by an opponent's card effect and sent to your GY: You can Set this card from your GY and 1 \"Mirror Force\" from your hand, Deck, or GY. They can be activated this turn.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let mf_other_set = mf_launcher
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Set) && !s.targets_self)
            .expect("Mirror Force Launcher non-self Set step");
        assert!(
            mf_other_set.from_zones.contains(&DuelZone::Hand)
                && mf_other_set.from_zones.contains(&DuelZone::Deck)
                && mf_other_set.from_zones.contains(&DuelZone::GY),
            "Mirror Force Launcher non-self Set must preserve Hand, Deck, and GY, got {:?}",
            mf_other_set.from_zones
        );
    }

    #[test]
    fn pass_e3_aura_controller_and_summon_routing_invariants() {
        use ygo_psct_core::board_aura::extract_board_aura_state;
        use ygo_psct_core::types::TargetController;
        use ygo_psct_core::visualizer::{MoveReason, StepTiming, SubActionDetail};

        let has_on_field = |zones: &[DuelZone]| {
            zones.iter().any(|z| {
                matches!(
                    z,
                    DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
                )
            })
        };

        // Workstream A: Aura scope precision (genuine OnField auras vs non-aura FPs).
        for &(name, ct, desc) in &[
            (
                "Clear World",
                CardType::SPELL | CardType::FIELD,
                "Once per turn, during your End Phase, pay 500 LP or destroy this card. Each player receives effects, depending on the monster Attributes they control.\n● LIGHT: Play with your hand revealed at all times.\n● DARK: If you control 2 or more monsters, you cannot declare an attack.",
            ),
            (
                "Samurai Destroyer",
                CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO,
                "1 Tuner + 1+ non-Tuner monsters\nIf this card battles an opponent's monster, your opponent cannot activate cards or effects until the end of the Damage Step, also that opponent's monster has its effects negated during the Battle Phase only.",
            ),
            (
                "Stardust Wish",
                CardType::TRAP | CardType::CONTINUOUS,
                "Once per turn, if a \"Stardust\" Synchro Monster you control is Tributed to activate its own effect (except during the Damage Step): You can target that monster; Special Summon it. Your opponent cannot activate cards or effects in response to this effect's activation. Monsters Special Summoned by this effect cannot be destroyed by battle while in Attack Position.",
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let aura = extract_board_aura_state(Some(&doc), None, &[], Some(ct), (0, 0));
            assert!(
                has_on_field(&aura.aura_scope_zones),
                "Workstream A ({name}) must emit an on-field aura scope zone, got {:?}",
                aura.aura_scope_zones
            );
        }

        for &(name, ct, desc) in &[
            (
                "Destiny HERO - Doom Lord",
                CardType::MONSTER | CardType::EFFECT,
                "Once per turn: You can target 1 monster your opponent controls; banish that target. You cannot declare an attack the turn you activate this effect. You must control this face-up Attack Position card to activate and to resolve this effect.",
            ),
            (
                "Dragunity Angusticlavii",
                CardType::MONSTER | CardType::EFFECT,
                "If this card attacks a Defense Position monster while equipped with a Dragon \"Dragunity\" monster, inflict piercing battle damage.",
            ),
            (
                "Junk Warrior Extreme",
                CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO,
                "\"Junk Synchron\" + 1+ non-Tuner monsters\nIf this card is Synchro Summoned: You can Special Summon as many Level 2 or lower monsters from your GY as possible in Defense Position, but neither player can activate their effects this turn.",
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let aura = extract_board_aura_state(Some(&doc), None, &[], Some(ct), (0, 0));
            assert!(
                !has_on_field(&aura.aura_scope_zones),
                "Workstream A FP ({name}) must NOT emit an on-field aura scope zone, got {:?}",
                aura.aura_scope_zones
            );
        }

        let shadow_sealing_ct = CardType::TRAP | CardType::CONTINUOUS;
        let shadow_sealing = compile_card_text(
            "Tribute 1 \"Ninja\" monster, then target 1 monster your opponent controls; banish that target. While that card is banished, its Monster Zone cannot be used. When this card leaves the field, return the card banished by this effect to the same Monster Zone, in the same battle position.",
            Some(shadow_sealing_ct),
            None,
        );
        let shadow_sealing_aura = extract_board_aura_state(
            Some(&shadow_sealing),
            None,
            &[],
            Some(shadow_sealing_ct),
            (0, 0),
        );
        assert!(
            !shadow_sealing_aura
                .aura_scope_zones
                .contains(&DuelZone::Banished),
            "Ninjitsu Art of Shadow Sealing must NOT leak Banished into aura_scope_zones, got {:?}",
            shadow_sealing_aura.aura_scope_zones
        );

        // Workstream B: Paired-side target controllers & active SpecialSummon with trailing battle-pos drawback.
        let noma = compile_card_text(
            "You can target 1 card each from your GY and your opponent's GY; banish them.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let noma_ctrls: Vec<TargetController> = noma
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .map(|s| s.from_controller)
            .collect();
        assert!(
            noma_ctrls.contains(&TargetController::SelfControl)
                && noma_ctrls.contains(&TargetController::OpponentControl),
            "GMX Associate Noma paired GY targets must emit SelfControl + OpponentControl, got {noma_ctrls:?}"
        );

        let enkindling = compile_card_text(
            "When a monster you control is destroyed by battle and sent to the GY: Each player targets 1 monster in their GY; each player Special Summons their monster in Defense Position, but those monsters cannot change their battle positions.",
            Some(CardType::TRAP),
            None,
        );
        assert!(
            enkindling.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Resolution
                    && s.move_reason == Some(MoveReason::SpecialSummon)
                    && s.from_zones.contains(&DuelZone::GY)
            }),
            "The Grave of Enkindling must preserve active GY -> OnField SpecialSummon despite trailing battle-position drawback"
        );

        // Workstream C: Alternate Fusion proc timing (`Cost`), Contact/Deck(s) ExtraDeck return,
        // non-action suppression, destroyed-on-field self-GY guard, PlaceInZone & ExtraDeck modifier leaks.
        let colossus = compile_card_text(
            "\"Thunder Dragon\" + 1 Thunder monster\nMust be either Fusion Summoned, or Special Summoned during the turn a Thunder monster's effect was activated in the hand, by Tributing 1 Thunder Effect non-Fusion Monster (in which case you do not use \"Polymerization\").",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::FUSION),
            None,
        );
        assert!(
            colossus.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Cost && s.move_reason == Some(MoveReason::Tribute)
            }),
            "Thunder Dragon Colossus alternate summon Tribute must have StepTiming::Cost"
        );

        let marine_neos = compile_card_text(
            "\"Elemental HERO Neos\" + \"Neo-Spacian Marine Dolphin\"\nMust first be Special Summoned (from your Extra Deck) by shuffling the above cards you control into the Deck.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::FUSION),
            None,
        );
        assert!(
            marine_neos
                .all_visual_steps()
                .into_iter()
                .any(|s| s.to_zone == Some(DuelZone::ExtraDeck)),
            "Elemental HERO Marine Neos contact shuffle must include ExtraDeck destination"
        );

        let branded_loss = compile_card_text(
            "Target 1 monster your opponent controls that was Special Summoned from the Extra Deck and 1 Fusion Monster you control; shuffle them into the Deck(s), also, during the End Phase of this turn, each player can Special Summon 1 Fusion Monster that mentions \"Fallen of Albaz\" as material from their own Extra Deck.",
            Some(CardType::SPELL),
            None,
        );
        assert!(
            branded_loss.all_visual_steps().into_iter().any(|s| {
                s.move_reason == Some(MoveReason::Return) && s.to_zone == Some(DuelZone::ExtraDeck)
            }),
            "Branded Loss 'shuffle them into the Deck(s)' must emit companion ExtraDeck return"
        );

        let vip_whale = compile_card_text(
            "You can Tribute additional monsters when you Tribute Summon this card face-up.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            vip_whale.all_visual_steps().into_iter().any(|s| {
                s.move_reason == Some(MoveReason::NormalSummon)
                    && s.from_zones.contains(&DuelZone::Hand)
            }),
            "VIP Whale alternate Tribute Summon proc must emit Hand -> OnField NormalSummon"
        );

        let non_aggression = compile_card_text(
            "You can only activate this card during your Standby Phase. Discard 1 card from your hand to the Graveyard. Your opponent cannot Normal Summon, Set and/or Special Summon during the next turn.",
            Some(CardType::TRAP),
            None,
        );
        assert!(
            non_aggression.all_visual_steps().into_iter().all(|s| {
                !matches!(
                    s.move_reason,
                    Some(MoveReason::NormalSummon | MoveReason::SpecialSummon | MoveReason::Set)
                )
            }),
            "Non Aggression Area prohibition must not emit active Summon/Set moves"
        );

        let hidden_springs = compile_card_text(
            "Once per turn, during the Main Phase 2: The turn player can activate this effect; they gain 500 LP, and until the end of this turn apply these effects.\n● The Normal and Special Summons of their monsters cannot be negated.\n● If they activate a Spell/Trap Card, or monster effect, that includes an effect that Special Summons a monster, that activation cannot be negated.\n● Their opponent cannot target Set Spells/Traps they control with card effects, also they cannot be destroyed by their opponent's card effects.\nYou can only activate 1 \"Hidden Springs of the Far East\" per turn.",
            Some(CardType::SPELL | CardType::FIELD),
            None,
        );
        assert!(
            hidden_springs
                .all_visual_steps()
                .into_iter()
                .all(|s| s.move_reason != Some(MoveReason::SpecialSummon)),
            "Hidden Springs of the Far East complete text must not emit SpecialSummon"
        );
        let shiranui_solemnity = compile_card_text(
            "This card's name becomes \"Shiranui Style Synthesis\" while in the Spell & Trap Zone. Once per turn, you can activate 1 of these effects.\n● Banish 1 Zombie monster from your GY; the Normal and Special Summons of your Zombie monsters cannot be negated for the rest of this turn (even if this card leaves the field).\n● Target 1 Zombie monster you control; banish it, then you can send 1 Zombie monster with 0 DEF from your Deck to the GY.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        assert!(
            shiranui_solemnity
                .all_visual_steps()
                .into_iter()
                .all(|s| s.move_reason != Some(MoveReason::SpecialSummon)),
            "Shiranui Style Solemnity 'the Normal and Special Summons of' must not emit SpecialSummon"
        );

        let hugin = compile_card_text(
            "2 \"Runick\" monsters\nIf this card on the field is destroyed by battle or card effect: Return this card to the Extra Deck.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::FUSION),
            None,
        );
        let hugin_ret = hugin
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Return))
            .expect("Hugin return step");
        assert!(
            !hugin_ret.from_zones.contains(&DuelZone::GY),
            "Hugin 'If this card on the field is destroyed' must not infer GY self source, got {:?}",
            hugin_ret.from_zones
        );

        let crystal_tree = compile_card_text(
            "Each time a \"Crystal Beast\" monster(s) is placed in either player's Spell & Trap Zone, place 1 Crystal Counter on this card. You can send this card to the GY; take a number of \"Crystal Beast\" monsters from your Deck equal to the number of Crystal Counters that were on this card, then place those monsters face-up in your Spell & Trap Zone as Continuous Spells.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        assert!(
            crystal_tree.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Resolution
                    && s.from_zones == vec![DuelZone::Deck]
                    && s.to_zone == Some(DuelZone::SpellTrapZone)
            }),
            "Crystal Tree must preserve Deck -> SpellTrapZone placement"
        );

        let raging = compile_card_text(
            "[ Monster Effect ]\n2 Level 7 Dragon-Type monsters\nIf this card in the Monster Zone is destroyed: You can place it in your Pendulum Zone.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::XYZ | CardType::PENDULUM),
            None,
        );
        let raging_place = raging
            .all_visual_steps()
            .into_iter()
            .find(|s| {
                s.timing == StepTiming::Resolution && s.to_zone == Some(DuelZone::SpellTrapZone)
            })
            .expect("Odd-Eyes Raging Dragon PlaceInZone step");
        assert_eq!(
            raging_place.from_zones,
            vec![DuelZone::MonsterZone],
            "Odd-Eyes Raging Dragon self-placement must move MonsterZone -> SpellTrapZone"
        );

        let trap_globe = compile_card_text(
            "Shuffle into the Deck, 5 of your \"World Legacy\" cards with different names that are banished, in your hand or GY, and/or face-up on your field, except \"World Legacy Trap Globe\", then draw 2 cards.",
            Some(CardType::TRAP),
            None,
        );
        let globe_shuf = trap_globe
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::ShuffleIntoDeck)
            .expect("World Legacy Trap Globe shuffle step");
        assert!(
            globe_shuf.from_zones.contains(&DuelZone::Banished),
            "World Legacy Trap Globe 'that are banished' must include Banished in from_zones, got {:?}",
            globe_shuf.from_zones
        );

        let gmx55 = compile_card_text(
            "Excavate the top cards of your Deck until you have excavated a \"GMX\" monster and a Dinosaur monster, lose 400 LP for each excavated card, then you can Fusion Summon 1 \"GMX\" Fusion Monster from your Extra Deck, using any excavated monsters as material, also shuffle the rest into the Deck.",
            Some(CardType::SPELL),
            None,
        );
        assert!(
            gmx55.all_visual_steps().into_iter().any(|s| {
                s.sub_detail == SubActionDetail::CompanionMaterialMove
                    && s.from_zones == vec![DuelZone::Deck]
                    && s.to_zone == Some(DuelZone::GY)
            }),
            "GMX Applied Experiment #55 excavated Fusion materials must source from [Deck]"
        );

        let psychic_laser = compile_card_text(
            "Send 1 monster your opponent controls that was Special Summoned from the Extra Deck to the GY, then your opponent gains LP equal to its original ATK or DEF (whichever is higher).",
            Some(CardType::SPELL),
            None,
        );
        let laser_send = psychic_laser
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Send))
            .expect("Psychic Eraser Laser Send step");
        assert!(
            !laser_send.from_zones.contains(&DuelZone::ExtraDeck),
            "Psychic Eraser Laser must not leak ExtraDeck from past-participle modifier, got {:?}",
            laser_send.from_zones
        );
    }

    #[test]
    fn pass_e3_adversarial_critic_defect_fixes_invariants() {
        use ygo_psct_core::types::TargetController;

        let is_field_zone = |z: DuelZone| {
            matches!(
                z,
                DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
            )
        };

        // Defect 1 & Defect 5: Negative-control continuous aura scope assertions
        let aura_neg_controls: &[(&str, &str, CardType)] = &[
            (
                "Vision Fusion",
                "Fusion Summon 1 \"HERO\" Fusion Monster from your Extra Deck, using monsters from your hand or field as Fusion Material. You can also use up to 2 monsters in your Spell & Trap Zone that are being treated as Continuous Traps as Fusion Material, by banishing them. You can only activate 1 \"Vision Fusion\" per turn.",
                CardType::SPELL,
            ),
            (
                "Aroma Jar",
                "If this card is flipped face-up, this card cannot be destroyed by battle while it is face-up on the field. If this card is flipped face-up, during each player's End Phase: You gain 500 LP.",
                CardType::MONSTER | CardType::EFFECT | CardType::FLIP,
            ),
            (
                "Storagepod",
                "\"Trifortressops\" or \"Stegocyber\" + 1 Machine or Dinosaur monster\nCannot be destroyed by battle while a monster Special Summoned from the GY is on the field. If a monster(s) is Special Summoned from the hand while this monster is on the field (except during the Damage Step): You can target 1 card you control and 1 card your opponent controls; destroy them. You can only use this effect of \"Storagepod\" once per turn.",
                CardType::MONSTER | CardType::EFFECT | CardType::FUSION,
            ),
            (
                "Viser Des",
                "If this card is Normal Summoned: Target 1 monster your opponent controls; during your third Standby Phase after this effect's activation, destroy that monster. This card cannot be destroyed by battle while the targeted monster is on the field.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Flower Cardian Lightflare",
                "1 Tuner + 4 non-Tuner monsters\nOnce per turn, when your opponent activates a Spell/Trap Card (Quick Effect): You can negate the activation, and if you do, destroy that card. If a \"Flower Cardian\" monster you control battles an opponent's monster, that opponent's monster has its effects negated during the Battle Phase only. If this Synchro Summoned card is destroyed by battle, or leaves the field because of an opponent's card effect while its owner controls it: You can Special Summon 1 \"Flower Cardian\" Synchro Monster from your Extra Deck, except \"Flower Cardian Lightflare\".",
                CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO,
            ),
            (
                "Performapal Duelist Extraordinaire",
                "[ Pendulum Effect ]\nOnce per turn, at the start of the Damage Step, if a monster battles a monster: You can return this card to the hand, and if you do, banish 1 Spell from your Deck. For that battle, your monster cannot be destroyed, also the battle damage you take is halved.\n----------------------------------------\n[ Monster Effect ]\nWhen this card inflicts battle damage to your opponent: You can add 1 \"Supreme King Dragon\" monster, \"Supreme King Gate\" monster, or \"Soul of the Supreme King\" from your Deck to your hand. Once per turn, during the Standby Phase: Activate this effect; each player can banish 1 Spell from their Deck. Once per turn, when a monster declares an attack: Activate this effect; the attacked player can apply the following effect.\n● Add 1 of your banished Spells to your hand, then discard it, and if you do, negate that attack.",
                CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM,
            ),
        ];
        for &(name, text, ct) in aura_neg_controls {
            let doc = compile_card_text(text, Some(ct), None);
            let steps = collect_owned_steps(&doc);
            let aura = extract_board_aura_state(Some(&doc), None, &steps, Some(ct), (0, 0));
            assert!(
                !aura.aura_scope_zones.iter().copied().any(is_field_zone),
                "{name} must not emit a continuous OnField aura, got {:?}",
                aura.aura_scope_zones
            );
        }

        // Defect 2: Salamangreat Raccoon demonstrative plural numeral anaphora
        let raccoon = compile_card_text(
            "When your \"Salamangreat\" monster is targeted for an attack by an opponent's monster: You can send this card from your hand to the GY, then target those 2 monsters that would battle; gain LP equal to the ATK of that opponent's monster, also your targeted monster cannot be destroyed by battle this turn. When your \"Salamangreat\" monster destroys an opponent's monster by battle and sends it to the GY, while this card is in your GY: You can add this card to your hand. You can only use this effect of \"Salamangreat Raccoon\" once per turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let raccoon_targets: Vec<TargetController> = raccoon
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::Target)
            .map(|s| s.from_controller)
            .collect();
        assert!(
            raccoon_targets.contains(&TargetController::SelfControl)
                && raccoon_targets.contains(&TargetController::OpponentControl),
            "Salamangreat Raccoon must emit both SelfControl and OpponentControl target steps, got {:?}",
            raccoon_targets
        );

        // Defect 4: Goddess Urd's Verdict RevealOrLook & Banish must source from Field, never Deck
        let urd = compile_card_text(
            "Your opponent cannot target \"Valkyrie\" monsters you control with card effects, also they cannot be destroyed by your opponent's card effects. Once per turn: You can declare 1 card name, then target 1 Set card your opponent controls; reveal the Set card, and if it was the declared card, banish it. Otherwise, banish 1 card you control.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let urd_reveal = urd
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RevealOrLook)
            .expect("Goddess Urd's Verdict RevealOrLook step");
        assert_eq!(
            urd_reveal.from_zones,
            vec![DuelZone::Field],
            "Goddess Urd's Verdict RevealOrLook must source from [Field], not Deck"
        );
        for banish_step in urd
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.move_reason == Some(MoveReason::Banish))
        {
            assert!(
                !banish_step.from_zones.contains(&DuelZone::Deck),
                "Goddess Urd's Verdict Banish must never source from Deck, got {:?}",
                banish_step.from_zones
            );
            assert!(
                banish_step.from_zones.iter().copied().any(is_field_zone),
                "Goddess Urd's Verdict Banish must source from Field, got {:?}",
                banish_step.from_zones
            );
        }
    }

    #[test]
    fn pass_e4_stateful_provenance_and_predicate_scoping_invariants() {
        let is_field_zone = |z: DuelZone| {
            matches!(
                z,
                DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
            )
        };

        // 1. Sloppy Stasher Squirrel: Banish -> ShuffleIntoDeck advances target provenance GY -> Banished
        let squirrel = compile_card_text(
            "During the Main Phase (Quick Effect): You can target up to 3 Spells/Traps in your GY; banish them, and if you do, shuffle them into the Deck during the End Phase of the next turn. During your Standby Phase: You can target 1 of your banished Spells/Traps; Set it. You can only use each effect of \"Sloppy Stasher Squirrel\" once per turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            squirrel.all_visual_steps().into_iter().any(|s| {
                s.sub_detail == SubActionDetail::ShuffleIntoDeck
                    && s.from_zones == vec![DuelZone::Banished]
                    && s.to_zone == Some(DuelZone::Deck)
            }),
            "Sloppy Stasher Squirrel delayed shuffle must move Banished -> Deck"
        );

        // 2. Ally of Justice Omni-Weapon: Draw -> Special Summon advances drawn card to Hand
        let omni = compile_card_text(
            "If this card destroys a LIGHT monster by battle and sends it to the GY: Draw 1 card, then if you drew a Level 4 or lower DARK monster, you can reveal that card and Special Summon it.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            omni.all_visual_steps().into_iter().any(|s| {
                s.move_reason == Some(MoveReason::SpecialSummon)
                    && s.from_zones == vec![DuelZone::Hand]
                    && s.to_zone == Some(DuelZone::MonsterZone)
            }),
            "Ally of Justice Omni-Weapon must Special Summon drawn card Hand -> MonsterZone"
        );

        // 3. Land Flipping: Banish -> PlaceFieldSpell moves Banished -> SpellTrapZone
        let land_flip = compile_card_text(
            "Target 1 face-up card in a Field Zone; banish it, then place it face-up in the other Field Zone, then, you can choose 1 Field Spell with a different original name in the current controller's GY, and place it face-up in the Field Zone of the player whose card was banished. You can only activate 1 \"Land Flipping\" per turn.",
            Some(CardType::SPELL),
            None,
        );
        assert!(
            land_flip.all_visual_steps().into_iter().any(|s| {
                s.sub_detail == SubActionDetail::PlaceInFieldZone
                    && s.from_zones == vec![DuelZone::Banished]
            }),
            "Land Flipping must place banished Field Spell from Banished -> Field Zone"
        );

        // 4. Frozen Domain of the Ice Barrier: ExtraDeck trigger & Reveal never leak into Return or self-Destroy
        let frozen_domain = compile_card_text(
            "Your opponent cannot activate cards or effects in response to the activation of your \"Ice Barrier\" monster effects. If a monster(s) is Special Summoned from the Extra Deck (except during the Damage Step): You can return to the hand or shuffle into the Deck, 1 \"Ice Barrier\" monster you control, then you can place 1 card from the field or either GY on the bottom of the Deck. You can only use this effect of \"Frozen Domain of the Ice Barrier\" once per turn. Once per turn, during your End Phase: Reveal 3 \"Ice Barrier\" monsters with different names in your Extra Deck or destroy this card.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        for step in frozen_domain.all_visual_steps() {
            if matches!(
                step.move_reason,
                Some(MoveReason::Destroy | MoveReason::Return)
            ) {
                assert!(
                    !step.from_zones.contains(&DuelZone::ExtraDeck),
                    "Frozen Domain Return/Destroy must not leak ExtraDeck, got {:?}",
                    step.from_zones
                );
            }
        }
        assert!(
            frozen_domain.all_visual_steps().into_iter().any(|s| {
                s.move_reason == Some(MoveReason::Destroy)
                    && s.from_zones.iter().copied().any(is_field_zone)
            }),
            "Frozen Domain 'or destroy this card' must destroy from OnField"
        );

        // 5. The Gaze of Timaeus: target(Field|GY) shuffled as Fusion Material
        let gaze = compile_card_text(
            "Target 1 \"Dark Magician\" or \"Dark Magician Girl\" in your field or GY; Fusion Summon 1 Fusion Monster from your Extra Deck that mentions that monster as material, by shuffling it into the Deck as material (this is treated as a Fusion Summon with \"The Eye of Timaeus\"), but banish it during the End Phase of the next turn. You can only activate 1 \"The Gaze of Timaeus\" per turn.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        assert!(
            gaze.all_visual_steps().into_iter().any(|s| {
                s.move_reason == Some(MoveReason::Return)
                    && s.to_zone == Some(DuelZone::Deck)
                    && s.from_zones.contains(&DuelZone::GY)
                    && s.from_zones.iter().copied().any(is_field_zone)
            }),
            "The Gaze of Timaeus must shuffle targeted [Field, GY] material into Deck"
        );

        // 6. Void Cauldron: hand-count condition never leaks Hand into self-Send
        let void_cauldron = compile_card_text(
            "This card is sent to the GY if you have any cards in your hand. If an \"Infernity\" monster(s) and/or a Level 8 DARK Dragon Synchro Monster(s) you control would be destroyed by your opponent's card effect, you can banish 1 \"Infernity\" card from your GY instead.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let vc_send = void_cauldron
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Send))
            .expect("Void Cauldron self Send step");
        assert!(
            !vc_send.from_zones.contains(&DuelZone::Hand)
                && vc_send.from_zones.iter().copied().any(is_field_zone),
            "Void Cauldron self-send must source from OnField, never Hand, got {:?}",
            vc_send.from_zones
        );

        // 7. Flint: Equip Spell "is destroyed" trigger registers GY self activation range
        let flint_ct = CardType::SPELL | CardType::EQUIP;
        let flint = compile_card_text(
            "The equipped monster loses 300 ATK and cannot change its battle position or declare an attack. If this card is destroyed because the equipped monster is destroyed: Target 1 monster on the field; equip this card to that monster.",
            Some(flint_ct),
            None,
        );
        let flint_steps = collect_owned_steps(&flint);
        let flint_aura =
            extract_board_aura_state(Some(&flint), None, &flint_steps, Some(flint_ct), (0, 0));
        assert!(
            flint_aura
                .origin_beacons
                .contains(&ygo_psct_core::board_aura::SelfOriginKind::Gy),
            "Flint destroyed-equip trigger must include GY in origin_beacons, got {:?}",
            flint_aura.origin_beacons
        );

        // 8. Myutant Fusion & Ancient Gear Fusion: cross-sentence Fusion extra-material destination
        let myutant_fusion = compile_card_text(
            "Fusion Summon 1 \"Myutant\" Fusion Monster from your Extra Deck, by banishing Fusion Materials listed on it from your hand or field. If your opponent has activated a card or effect this turn, you can use up to 1 monster each from your Deck and GY as Fusion Material. You can only activate 1 \"Myutant Fusion\" per turn.",
            Some(CardType::SPELL),
            None,
        );
        assert!(
            myutant_fusion.all_visual_steps().into_iter().any(|s| {
                s.move_reason == Some(MoveReason::Banish)
                    && s.to_zone == Some(DuelZone::Banished)
                    && s.from_zones.contains(&DuelZone::Deck)
                    && s.from_zones.contains(&DuelZone::GY)
            }),
            "Myutant Fusion cross-sentence material extension must banish from [Deck, GY]"
        );

        let ag_fusion = compile_card_text(
            "Fusion Summon 1 \"Ancient Gear\" Fusion Monster from your Extra Deck, using monsters from your hand or field as Fusion Material. If you use \"Ancient Gear Golem\" or \"Ancient Gear Golem - Ultimate Pound\" you control as Fusion Material, you can also use monsters from your Deck as material.",
            Some(CardType::SPELL),
            None,
        );
        assert!(
            ag_fusion.all_visual_steps().into_iter().any(|s| {
                s.move_reason == Some(MoveReason::Send)
                    && s.to_zone == Some(DuelZone::GY)
                    && s.from_zones.contains(&DuelZone::Deck)
            }),
            "Ancient Gear Fusion cross-sentence material extension must send from [Deck] -> GY"
        );

        // 9. Yad'al-Hecahands: Destroy -> Set resolves destroyed Spell/Trap from GY
        let yadal = compile_card_text(
            "When your opponent activates a Spell/Trap Card, while you control a \"Hecahands\" monster: Negate the activation, and if you do, destroy that card, then you can Set the destroyed Spell/Trap to your field. You can only activate 1 \"Yad'al-Hecahands\" per turn.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        assert!(
            yadal.all_visual_steps().into_iter().any(|s| {
                s.move_reason == Some(MoveReason::Set)
                    && s.from_zones == vec![DuelZone::GY]
                    && s.to_zone == Some(DuelZone::SpellTrapZone)
            }),
            "Yad'al-Hecahands must Set the destroyed Spell/Trap from GY -> SpellTrapZone"
        );

        // 10. Additional Part 2 Stateful Provenance & Predicate-Scoped invariants
        let apex_avian = compile_card_text(
            "Once per Chain, when a card or effect is activated (Quick Effect): You can target 1 \"Mist Valley\" card you control; return that target to the hand, and if you do, negate the activation, and if you do that, destroy it.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let avian_des = apex_avian
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Mist Valley Apex Avian Destroy step");
        assert!(
            !avian_des.from_zones.contains(&DuelZone::Hand)
                && avian_des.from_zones.iter().copied().any(is_field_zone),
            "Mist Valley Apex Avian Destroy after Negate must not inherit bounced Hand zone, got {:?}",
            avian_des.from_zones
        );

        let sea_stealth_2 = compile_card_text(
            "This card's name becomes \"Umi\" while on the field or in the GY. Your opponent cannot target WATER monsters you control with non-WATER monster effects. At the start of the Battle Phase: You can Special Summon from your hand or GY, 1 monster that mentions \"Umi\", or 1 WATER Normal Monster, in Defense Position, but destroy it at the end of this Battle Phase. You can only use this effect of \"Sea Stealth II\" once per turn.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let ss2_des = sea_stealth_2
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Sea Stealth II Destroy step");
        assert!(
            !ss2_des.from_zones.contains(&DuelZone::Hand)
                && ss2_des.from_zones.iter().copied().any(is_field_zone),
            "Sea Stealth II delayed ', but destroy it' must source from OnField, not Hand, got {:?}",
            ss2_des.from_zones
        );

        let blizzard = compile_card_text(
            "Target 1 face-up Spell your opponent controls; this turn, negate the activated effects of that Spell and all Spells on the field with that same original name. If the targeted card would be sent to the opponent's GY this turn, it is added to their hand instead. You can only activate 1 \"Blizzard\" per turn.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let bliz_add = blizzard
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::AddToHand))
            .expect("Blizzard AddToHand step");
        assert!(
            !bliz_add.from_zones.contains(&DuelZone::Deck)
                && bliz_add.from_zones.iter().copied().any(is_field_zone),
            "Blizzard cross-sentence 'If the targeted card' must add from OnField, not Deck, got {:?}",
            bliz_add.from_zones
        );

        let slash_draw = compile_card_text(
            "Discard 1 card; send cards from the top of your Deck to the GY, equal to the number of cards your opponent controls, then draw 1 card and show it. Then, if it was \"Slash Draw\", send it to the GY, and if you do, destroy as many cards on the field as possible, then inflict 2000 damage to your opponent for each card destroyed and sent to the GY by this effect. If the card you drew was not \"Slash Draw\", shuffle cards from your GY into your Deck, equal to the number of cards sent from your Deck to the GY by this effect. You can only activate 1 \"Slash Draw\" per turn.",
            Some(CardType::SPELL),
            None,
        );
        let slash_shuf = slash_draw
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::ShuffleIntoDeck)
            .expect("Slash Draw ShuffleIntoDeck step");
        assert_eq!(
            slash_shuf.from_zones,
            vec![DuelZone::GY],
            "Slash Draw 'If the card you drew..., shuffle cards from your GY' must preserve [GY]"
        );

        let level_up = compile_card_text(
            "Send 1 face-up \"LV\" monster you control to the GY; Special Summon 1 \"LV\" monster that is mentioned in the sent monster's text from your hand or Deck, ignoring its Summoning conditions.",
            Some(CardType::SPELL),
            None,
        );
        let lu_ss = level_up
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Level Up! SpecialSummon step");
        assert!(
            lu_ss.from_zones.contains(&DuelZone::Hand) && lu_ss.from_zones.contains(&DuelZone::Deck),
            "Level Up! must parse both Hand and Deck past possessive prenominal participle, got {:?}",
            lu_ss.from_zones
        );
    }

    #[test]
    fn pass_e4_seven_critic_defects_regressions() {
        use ygo_psct_core::board_aura::SelfOriginKind;
        use ygo_psct_core::types::TargetController;

        let is_field_zone = |z: DuelZone| {
            matches!(
                z,
                DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
            )
        };

        // Defect 1: Continuous Spell Fusion-material extension must NOT emit MonsterZone aura,
        // while Samurai Destroyer, Stardust Wish, Clear World, and Flower Cardian Lightflare stay accurate.
        let cont_fusion_ext_ct = CardType::SPELL | CardType::CONTINUOUS;
        let cont_fusion_ext = compile_card_text(
            "If you Fusion Summon a Fusion Monster, you can also use monsters in your Spell & Trap Zone as Fusion Material.",
            Some(cont_fusion_ext_ct),
            None,
        );
        let cont_fusion_ext_steps = collect_owned_steps(&cont_fusion_ext);
        let cont_fusion_ext_aura = extract_board_aura_state(
            Some(&cont_fusion_ext),
            None,
            &cont_fusion_ext_steps,
            Some(cont_fusion_ext_ct),
            (0, 0),
        );
        assert!(
            !cont_fusion_ext_aura
                .aura_scope_zones
                .contains(&DuelZone::MonsterZone),
            "Continuous Spell Fusion-material extension must not emit MonsterZone aura, got {:?}",
            cont_fusion_ext_aura.aura_scope_zones
        );

        let samurai_ct = CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO;
        let samurai = compile_card_text(
            "1 Tuner + 1+ non-Tuner monsters\nIf this card battles an opponent's monster, your opponent cannot activate cards or effects until the end of the Damage Step, also that opponent's monster has its effects negated during the Battle Phase only. If this face-up card in its owner's control leaves the field because of an opponent's card effect: You can target 1 Machine monster in your GY; Special Summon it.",
            Some(samurai_ct),
            None,
        );
        let samurai_steps = collect_owned_steps(&samurai);
        let samurai_aura = extract_board_aura_state(
            Some(&samurai),
            None,
            &samurai_steps,
            Some(samurai_ct),
            (0, 0),
        );
        assert!(
            samurai_aura
                .aura_scope_zones
                .iter()
                .copied()
                .any(is_field_zone),
            "Samurai Destroyer must emit OnField aura scope, got {:?}",
            samurai_aura.aura_scope_zones
        );

        let stardust_wish_ct = CardType::TRAP | CardType::CONTINUOUS;
        let stardust_wish = compile_card_text(
            "Once per turn, if a \"Stardust\" Synchro Monster you control is Tributed to activate its own effect (except during the Damage Step): You can target that monster; Special Summon it. Your opponent cannot activate cards or effects in response to this effect's activation. Monsters Special Summoned by this effect cannot be destroyed by battle while in Attack Position.",
            Some(stardust_wish_ct),
            None,
        );
        let sw_steps = collect_owned_steps(&stardust_wish);
        let sw_aura = extract_board_aura_state(
            Some(&stardust_wish),
            None,
            &sw_steps,
            Some(stardust_wish_ct),
            (0, 0),
        );
        assert!(
            sw_aura.aura_scope_zones.iter().copied().any(is_field_zone),
            "Stardust Wish must emit OnField aura scope, got {:?}",
            sw_aura.aura_scope_zones
        );

        let clear_world_ct = CardType::SPELL | CardType::FIELD;
        let clear_world = compile_card_text(
            "Once per turn, during your End Phase, pay 500 LP or destroy this card. Each player receives effects, depending on the monster Attributes they control.\n● LIGHT: Play with your hand revealed at all times.\n● DARK: If you control 2 or more monsters, you cannot declare an attack.\n● EARTH: During your Standby Phase, destroy 1 face-up Defense Position monster you control.\n● WATER: During your End Phase, discard 1 card.\n● FIRE: During your End Phase, take 1000 damage.\n● WIND: You must pay 500 LP to activate a Spell Card.",
            Some(clear_world_ct),
            None,
        );
        let cw_steps = collect_owned_steps(&clear_world);
        let cw_aura = extract_board_aura_state(
            Some(&clear_world),
            None,
            &cw_steps,
            Some(clear_world_ct),
            (0, 0),
        );
        assert!(
            cw_aura.aura_scope_zones.contains(&DuelZone::Hand),
            "Clear World must emit Hand aura scope, got {:?}",
            cw_aura.aura_scope_zones
        );

        let lightflare_ct = CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO;
        let lightflare = compile_card_text(
            "1 Tuner + 4 non-Tuner monsters\nOnce per turn, when your opponent activates a Spell/Trap Card (Quick Effect): You can negate the activation, and if you do, destroy that card. If a \"Flower Cardian\" monster you control battles an opponent's monster, that opponent's monster has its effects negated during the Battle Phase only. If this Synchro Summoned card is destroyed by battle, or leaves the field because of an opponent's card effect while its owner controls it: You can Special Summon 1 \"Flower Cardian\" Synchro Monster from your Extra Deck, except \"Flower Cardian Lightflare\".",
            Some(lightflare_ct),
            None,
        );
        let lf_steps = collect_owned_steps(&lightflare);
        let lf_aura = extract_board_aura_state(
            Some(&lightflare),
            None,
            &lf_steps,
            Some(lightflare_ct),
            (0, 0),
        );
        assert!(
            !lf_aura.aura_scope_zones.iter().copied().any(is_field_zone),
            "Flower Cardian Lightflare must not emit OnField aura scope, got {:?}",
            lf_aura.aura_scope_zones
        );

        // Defect 2: Drawn-card provenance separated from live cost-target provenance
        let scrapstorm = compile_card_text(
            "Target 1 \"Scrap\" monster you control; send 1 \"Scrap\" monster from your Deck to the Graveyard, then draw 1 card, then destroy that monster.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let scrap_des = scrapstorm
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Scrapstorm Destroy step");
        assert_eq!(
            scrap_des.from_zones,
            vec![DuelZone::MonsterZone],
            "Scrapstorm must destroy the targeted monster from [MonsterZone], never drawn Hand"
        );

        let monster_slots = compile_card_text(
            "Target 1 face-up monster you control and 1 monster in your Graveyard with the same Level; banish the target from the Graveyard, then draw 1 card and reveal it, then if the card you drew is a monster with the same Level as the monster on the field, Special Summon it.",
            Some(CardType::SPELL),
            None,
        );
        let slots_ss = monster_slots
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Monster Slots SpecialSummon step");
        assert_eq!(
            slots_ss.from_zones,
            vec![DuelZone::Hand],
            "Monster Slots explicit 'if the card you drew ... Special Summon it' must summon from [Hand]"
        );

        let fragrance_storm = compile_card_text(
            "Target 1 Plant-Type monster on the field; destroy that target, and if you do, draw 1 card, then if that card is a Plant-Type monster, you can reveal it and draw 1 more card.",
            Some(CardType::SPELL),
            None,
        );
        let frag_reveal = fragrance_storm
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RevealOrLook)
            .expect("Fragrance Storm RevealOrLook step");
        assert_eq!(
            frag_reveal.from_zones,
            vec![DuelZone::Hand],
            "Fragrance Storm post-destroy draw+reveal must reveal the drawn card in [Hand]"
        );

        let synth_draw_destroy = compile_card_text(
            "Target 1 monster your opponent controls; draw 1 card, then destroy it.",
            Some(CardType::SPELL),
            None,
        );
        let synth_des = synth_draw_destroy
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Synthetic draw-then-destroy Destroy step");
        assert_eq!(
            synth_des.from_zones,
            vec![DuelZone::MonsterZone],
            "Synthetic draw-then-destroy must destroy targeted monster from [MonsterZone]"
        );
        assert_eq!(
            synth_des.from_controller,
            TargetController::OpponentControl,
            "Synthetic draw-then-destroy must preserve OpponentControl on the live target"
        );

        // Defect 3: Multi-target partial relocation preserves remaining target's original zone
        let partial_field = compile_card_text(
            "Target 2 monsters on the field; return 1 to the hand, then destroy the other.",
            Some(CardType::SPELL),
            None,
        );
        let pf_des = partial_field
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Partial field relocation Destroy step");
        assert!(
            pf_des.from_zones.iter().copied().any(is_field_zone)
                && !pf_des.from_zones.contains(&DuelZone::Hand),
            "Partial relocation 'return 1 to the hand, then destroy the other' must destroy from Field, not Hand, got {:?}",
            pf_des.from_zones
        );

        let partial_gy = compile_card_text(
            "Target 2 monsters in your GY; add 1 to your hand, then banish the other.",
            Some(CardType::SPELL),
            None,
        );
        let pgy_ban = partial_gy
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Banish))
            .expect("Partial GY relocation Banish step");
        assert_eq!(
            pgy_ban.from_zones,
            vec![DuelZone::GY],
            "Partial relocation 'add 1 to your hand, then banish the other' must banish from [GY]"
        );

        // Defect 4: Pendulum negative controls for trigger-implied SelfOriginKind::Gy
        let pend_ct = CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM;
        for (label, text) in [
            (
                "Pendulum Tributed End Phase",
                "[ Monster Effect ]\nOnce per turn, during the End Phase, if this card was Tributed this turn: Draw 1 card.",
            ),
            (
                "Pendulum destroyed while equipped",
                "When this card is destroyed by a card effect while equipped to a monster: Draw 1 card.",
            ),
        ] {
            let doc = compile_card_text(text, Some(pend_ct), None);
            let steps = collect_owned_steps(&doc);
            let aura = extract_board_aura_state(Some(&doc), None, &steps, Some(pend_ct), (0, 0));
            assert!(
                !aura.origin_beacons.contains(&SelfOriginKind::Gy),
                "{label} must NOT infer SelfOriginKind::Gy on a Pendulum monster, got {:?}",
                aura.origin_beacons
            );
        }

        // Defect 5: BlockContinuationCarryover Fusion-banish must NOT leak into Link hand material
        let fusion_then_link = compile_card_text(
            "Fusion Summon 1 Fusion Monster from your Extra Deck, by banishing Fusion Materials listed on it from your GY. Monsters in your hand can be used as Link Material for a Link Summon.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let link_hand_steps: Vec<_> = fusion_then_link
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.from_zones.contains(&DuelZone::Hand))
            .collect();
        assert!(
            link_hand_steps
                .iter()
                .any(|s| s.move_reason == Some(MoveReason::Send) && s.to_zone == Some(DuelZone::GY)),
            "Link hand-material sentence must emit Send [Hand] -> GY, got {:?}",
            link_hand_steps
        );
        assert!(
            !link_hand_steps
                .iter()
                .any(|s| s.move_reason == Some(MoveReason::Banish)),
            "Fusion banish carryover must NOT leak Banish into Link hand-material sentence, got {:?}",
            link_hand_steps
        );

        // Defect 6: Structural paired-battling target check in opponent-subject order
        for (label, text) in [
            (
                "Opponent-subject attack declaration",
                "When an opponent's monster declares an attack on your monster: Target those 2 monsters; banish them.",
            ),
            (
                "Opponent-subject battle",
                "When an opponent's monster battles a monster you control: Target those 2 monsters; banish them.",
            ),
        ] {
            let doc = compile_card_text(text, Some(CardType::TRAP), None);
            let target_ctrls: Vec<TargetController> = doc
                .all_visual_steps()
                .into_iter()
                .filter(|s| s.action == ActionKind::Target)
                .map(|s| s.from_controller)
                .collect();
            assert!(
                target_ctrls.contains(&TargetController::SelfControl)
                    && target_ctrls.contains(&TargetController::OpponentControl),
                "{label} must emit BOTH SelfControl and OpponentControl target steps, got {:?}",
                target_ctrls
            );
        }

        // Defect 7: Trailing "when" and "unless" guards must not leak trailing zones into from_zones
        let trailing_when = compile_card_text(
            "This card is sent to the GY when you have a card in your hand.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let tw_send = trailing_when
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Send))
            .expect("Trailing 'when' self-Send step");
        assert!(
            tw_send.from_zones.iter().copied().any(is_field_zone)
                && !tw_send.from_zones.contains(&DuelZone::Hand),
            "Trailing 'when you have a card in your hand' must emit from=[SpellTrapZone] -> GY, never Hand, got {:?}",
            tw_send.from_zones
        );

        let trailing_unless = compile_card_text(
            "Destroy this card unless you have a card in your hand.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let tu_des = trailing_unless
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Trailing 'unless' self-Destroy step");
        assert!(
            tu_des.from_zones.iter().copied().any(is_field_zone)
                && !tu_des.from_zones.contains(&DuelZone::Hand),
            "Trailing 'unless you have a card in your hand' must not leak Hand into from_zones, got {:?}",
            tu_des.from_zones
        );
    }

    #[test]
    fn pass_e5_phase1_workstream_a_and_b_invariants() {
        let is_field_zone = |z: DuelZone| {
            matches!(
                z,
                DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
            )
        };

        // Workstream A.1: "Cannot declare an attack unless you send..." preserves active Move step
        let bullet_train = compile_card_text(
            "Cannot declare an attack unless you send 2 other cards you control to the GY. You can only use each of these effects of \"Super Express Bullet Train\" once per turn.\n● If all monsters you control are EARTH Machines (min. 1): You can Special Summon this card from your hand.\n● During the End Phase, if this card is in the GY because it was sent there this turn: You can target 1 Machine monster in your GY, except \"Super Express Bullet Train\"; add it to your hand.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            bullet_train.all_visual_steps().into_iter().any(|s| {
                s.move_reason == Some(MoveReason::Send)
                    && s.to_zone == Some(DuelZone::GY)
                    && s.from_zones.iter().copied().any(is_field_zone)
            }),
            "Super Express Bullet Train must emit OnField -> GY Send step from 'unless you send 2 other cards you control to the GY'"
        );

        // Workstream A.1: Standalone actionable parenthetical resolution sentence
        let kairyu_shin = compile_card_text(
            "While \"Umi\" is on the field, each player can only control 1 face-up non-WATER monster. (If a player controls 2 or more, they must send some to the GY so they only control 1.) During your Main Phase: You can add from your Deck to your hand 1 \"Umi\", 1 \"Kairyu-Shin\" Spell/Trap, or 1 \"Sea Stealth\" Spell/Trap. You can only use this effect of \"Ocean Dragon Lord - Kairyu-Shin\" once per turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            kairyu_shin.all_visual_steps().into_iter().any(|s| {
                s.move_reason == Some(MoveReason::Send)
                    && s.to_zone == Some(DuelZone::GY)
                    && s.from_zones.iter().copied().any(is_field_zone)
            }),
            "Ocean Dragon Lord - Kairyu-Shin parenthetical must emit OnField -> GY Send step"
        );

        // Workstream A.2: Swap Deck and GY (Exchange of the Spirit)
        let exchange = compile_card_text(
            "If both players have 15 or more cards in their GYs: Pay 1000 LP; each player swaps the cards in their GY with the cards in their Deck, then shuffles their Deck. You can only activate 1 \"Exchange of the Spirit\" per Duel.",
            Some(CardType::TRAP),
            None,
        );
        let ex_steps = exchange.all_visual_steps();
        assert!(
            ex_steps
                .iter()
                .any(|s| s.from_zones.contains(&DuelZone::Deck) && s.to_zone == Some(DuelZone::GY))
                && ex_steps
                    .iter()
                    .any(|s| s.from_zones.contains(&DuelZone::GY) && s.to_zone == Some(DuelZone::Deck)),
            "Exchange of the Spirit must emit both Deck -> GY and GY -> Deck swap transitions, got {:?}",
            ex_steps
        );

        // Workstream A.2: Duel.SendtoExtraP dual-object move (GranSolfachord Musecia)
        let musecia = compile_card_text(
            "2 Pendulum Monsters\nDuring your Main Phase: You can add 1 Pendulum Monster from your hand to the Extra Deck face-up, and 1 face-up Pendulum Monster from your Extra Deck to the hand, as long as one of them has an even Pendulum Scale, and the other has an odd Pendulum Scale. When you Pendulum Summon a \"Solfachord\" monster(s): You can target 1 of them; add 1 \"Solfachord\" Pendulum Monster from your Deck to your hand, whose Level equals the Pendulum Scale of that monster. You can only use each effect of \"GranSolfachord Musecia\" once per turn.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::LINK),
            None,
        );
        let mus_steps = musecia.all_visual_steps();
        assert!(
            mus_steps.iter().any(|s| {
                s.from_zones.contains(&DuelZone::Hand) && s.to_zone == Some(DuelZone::ExtraDeck)
            }),
            "GranSolfachord Musecia must emit Hand -> ExtraDeck transition, got {:?}",
            mus_steps
        );
        assert!(
            mus_steps.iter().any(|s| {
                s.from_zones.contains(&DuelZone::ExtraDeck) && s.to_zone == Some(DuelZone::Hand)
            }),
            "GranSolfachord Musecia must emit ExtraDeck -> Hand transition, got {:?}",
            mus_steps
        );

        // Workstream A.2: Multi-zone fronted Set (Toy Box)
        let toy_box = compile_card_text(
            "Once per turn, when an opponent's monster declares an attack: You can send 1 face-down card you control to the GY; destroy that opponent's monster. Once per turn: You can activate 1 of these effects;\n● From your hand, Deck, face-up Monster Zone, and/or GY, choose up to 2 monsters with \"Toy\" in their original names that can Set themselves from the hand as a Spell, and Set them in your Spell & Trap Zone as Spells.\n● Destroy up to 2 cards in your Spell & Trap Zone.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let tb_set_from: Vec<DuelZone> = toy_box
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.move_reason == Some(MoveReason::Set))
            .flat_map(|s| s.from_zones.iter().copied())
            .collect();
        for expected in [DuelZone::Hand, DuelZone::Deck, DuelZone::GY] {
            assert!(
                tb_set_from.contains(&expected),
                "Toy Box Set bullet must include {expected:?} in from_zones, got {:?}",
                tb_set_from
            );
        }
        assert!(
            tb_set_from.iter().copied().any(is_field_zone),
            "Toy Box Set bullet must include face-up Monster Zone in from_zones, got {:?}",
            tb_set_from
        );

        // Workstream B.1: Trigger bullets mentioning Summon/Battle emit Draw only, zero Summon move
        let dueltaining = compile_card_text(
            "For each player, the first time they do each of the following per turn, they draw 2 cards.\n● Special Summon 5 monsters with different Levels at the same time.\n● 1 monster they control battles 5 times.\n● Activate a card or effect as Chain Link 5 or higher.\n● Roll 1 six-sided die, or toss a coin, 5 times.\n● Take damage that made their LP 500 or less.",
            Some(CardType::SPELL | CardType::FIELD),
            None,
        );
        assert!(
            !dueltaining
                .all_visual_steps()
                .into_iter()
                .any(|s| s.move_reason == Some(MoveReason::SpecialSummon)),
            "Dueltaining condition bullets must NOT emit a SpecialSummon move step"
        );

        // Workstream B.1: Material-count stat modifier ("used to Synchro Summon") emits zero Summon move
        let giganticastle = compile_card_text(
            "1 Tuner + 1 or more non-Tuner monsters\nThis card gains 200 ATK and DEF for each non-Tuner Synchro Material Monster used to Synchro Summon this card.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO),
            None,
        );
        assert!(
            !giganticastle
                .all_visual_steps()
                .into_iter()
                .any(|s| s.action == ActionKind::Move),
            "Giganticastle stat modifier must NOT emit any Move step"
        );

        // Workstream B.2: Edge-pairing isolation (Vision Fusion, Favorite Contact, Golden Castle of Stromberg)
        let vision_fusion = compile_card_text(
            "Fusion Summon 1 \"HERO\" Fusion Monster from your Extra Deck, using monsters from your hand or field as Fusion Material. You can also use up to 2 monsters in your Spell & Trap Zone that are being treated as Continuous Traps as Fusion Material, by banishing them. You can only activate 1 \"Vision Fusion\" per turn.",
            Some(CardType::SPELL),
            None,
        );
        let vf_steps = vision_fusion.all_visual_steps();
        assert!(
            vf_steps.iter().any(|s| {
                s.move_reason == Some(MoveReason::Banish)
                    && s.to_zone == Some(DuelZone::Banished)
                    && s.from_zones.iter().copied().any(is_field_zone)
            }),
            "Vision Fusion must banish S/T monsters OnField -> Banished"
        );
        assert!(
            !vf_steps.iter().any(|s| {
                s.to_zone == Some(DuelZone::GY) && s.from_zones.contains(&DuelZone::SpellTrapZone)
            }),
            "Vision Fusion must not emit spurious SpellTrapZone -> GY edge"
        );

        let favorite_contact = compile_card_text(
            "Special Summon 1 Fusion Monster from your Extra Deck that mentions a \"HERO\" monster as material, ignoring its Summoning conditions, by placing the Fusion Materials mentioned on it on the bottom of the Deck in any order, from among the monsters in your hand, field, GY, and/or your banished monsters. If you placed \"Elemental HERO Neos\" into the Deck, neither player can return the monster Special Summoned by this effect to the Extra Deck. You can only activate 1 \"Favorite Contact\" per turn.",
            Some(CardType::TRAP),
            None,
        );
        let fc_steps = favorite_contact.all_visual_steps();
        assert!(
            !fc_steps.iter().any(|s| {
                s.to_zone == Some(DuelZone::Deck) && s.from_zones.contains(&DuelZone::ExtraDeck)
            }),
            "Favorite Contact must NOT emit spurious ExtraDeck -> Deck cross-product edge, got {:?}",
            fc_steps
        );

        let stromberg = compile_card_text(
            "Once per turn, during your Standby Phase, you must banish 10 cards from the top of your Deck face-down (this is not optional), or this card is destroyed. During your Main Phase: You can Special Summon 1 monster from your Deck that specifically lists the card \"Golden Castle of Stromberg\" in its text. You cannot Normal Summon/Set the turn you activate this effect (even if this card leaves the field). You can only use this effect of \"Golden Castle of Stromberg\" once per turn. When an opponent's monster declares an attack: Destroy the attacking monster, and if you do, inflict damage to your opponent equal to half the ATK that monster had on the field.",
            Some(CardType::SPELL | CardType::FIELD),
            None,
        );
        assert!(
            !stromberg.all_visual_steps().into_iter().any(|s| {
                s.to_zone == Some(DuelZone::GY) && s.from_zones.contains(&DuelZone::Deck)
            }),
            "Golden Castle of Stromberg must NOT emit spurious Deck -> GY edge"
        );
    }

    #[test]
    fn pass_e5_phase2_seven_critic_defects_invariants() {
        use ygo_psct_core::board_aura::{extract_board_aura_state, visual_step_action_verb};
        use ygo_psct_core::types::{ClausePolarity, TargetController};

        let is_field_zone = |z: DuelZone| {
            matches!(
                z,
                DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
            )
        };

        // Defect 1: `scan_zone_prep_phrase_end` breaks at trailing `"when"` / `"if"` guards
        for desc in [
            "Special Summon 1 monster from your Deck when you have no monsters in your GY.",
            "Special Summon 1 monster from your Deck if you have a monster in your GY.",
        ] {
            let doc = compile_card_text(desc, Some(CardType::SPELL), None);
            let ss = doc
                .all_visual_steps()
                .into_iter()
                .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                .expect("Deck SpecialSummon step");
            assert_eq!(
                ss.from_zones,
                vec![DuelZone::Deck],
                "Trailing condition guard must not leak GY into Deck SpecialSummon: {desc}"
            );
        }
        let celtic = compile_card_text(
            "Cannot attack while you have any cards in your hand. Once per turn: You can Special Summon 1 \"Celtic Guard\" monster from your hand. When this attacking card inflicts battle damage to your opponent: You can draw cards equal to the number of \"Celtic Guard\" monsters you control.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let celtic_aura = extract_board_aura_state(
            Some(&celtic),
            None,
            &[],
            Some(CardType::MONSTER | CardType::EFFECT),
            (0, 0),
        );
        assert!(
            !celtic_aura.aura_scope_zones.contains(&DuelZone::Hand),
            "Celtic Guard of Noble Arms must not leak Hand into aura_scope_zones, got {:?}",
            celtic_aura.aura_scope_zones
        );

        // Defect 2: `with <N> Tribute(s)` emits `MoveReason::Tribute` (never `MoveReason::Send`)
        for (name, desc) in [
            (
                "Evil HERO Malicious Edge",
                "If your opponent controls a monster, you can Tribute Summon this card face-up with 1 Tribute. If this card attacks a Defense Position monster, inflict piercing battle damage.",
            ),
            (
                "Behemoth the King of All Animals",
                "You can Normal Summon/Set this card with 1 Tribute, but its original ATK becomes 2000. When this card is Tribute Summoned: You can target Beast monsters in your GY equal to the number of monsters Tributed; return those targets to the hand.",
            ),
            (
                "Pyrotech Mech - Shiryu",
                "You can Tribute Summon this card with 1 Tribute. If you do, during the End Phase: Take 1000 damage. If this card attacks a Defense Position monster, inflict piercing battle damage.",
            ),
        ] {
            let doc = compile_card_text(desc, Some(CardType::MONSTER | CardType::EFFECT), None);
            let steps = doc.all_visual_steps();
            let trib = steps
                .iter()
                .find(|s| s.move_reason == Some(MoveReason::Tribute))
                .unwrap_or_else(|| panic!("{name} must emit MoveReason::Tribute, got {steps:?}"));
            assert_eq!(visual_step_action_verb(trib), "Tribute");
            assert!(
                steps.iter().all(|s| s.move_reason != Some(MoveReason::Send)),
                "{name} must NOT emit MoveReason::Send for 'with 1 Tribute', got {steps:?}"
            );
        }

        // Defect 3: Generalized continuous equip-subject, MonsterZone negation-protection, and ExtraDeck zone placement rules
        let equip_ct = CardType::SPELL | CardType::EQUIP;
        let instant_neo = compile_card_text(
            "Equip only to a Fusion Monster that lists \"Elemental HERO Neos\" as material. The equipped monster does not have to activate its effect during the End Phase that shuffles it into the Extra Deck.",
            Some(equip_ct),
            None,
        );
        let neo_aura =
            extract_board_aura_state(Some(&instant_neo), None, &[], Some(equip_ct), (0, 0));
        assert!(
            neo_aura.aura_scope_zones.iter().copied().any(is_field_zone),
            "Continuous equip-subject rule must project OnField aura scope, got {:?}",
            neo_aura.aura_scope_zones
        );

        let darkuriboh = compile_card_text(
            "The effects of \"Kuriboh\" monsters you control activated in the Monster Zone cannot be negated.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let dk_aura = extract_board_aura_state(
            Some(&darkuriboh),
            None,
            &[],
            Some(CardType::MONSTER | CardType::EFFECT),
            (0, 0),
        );
        assert!(
            dk_aura.aura_scope_zones.contains(&DuelZone::MonsterZone),
            "MonsterZone negation-protection rule must project MonsterZone aura scope, got {:?}",
            dk_aura.aura_scope_zones
        );

        let steelswarm_origin = compile_card_text(
            "2 \"lswarm\" monsters\nWhile this card is in the Extra Monster Zone, if a monster would be Special Summoned from the Extra Deck to a Main Monster Zone, it must be Summoned in the zone this card points to.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::LINK),
            None,
        );
        let so_aura = extract_board_aura_state(
            Some(&steelswarm_origin),
            None,
            &[],
            Some(CardType::MONSTER | CardType::EFFECT | CardType::LINK),
            (0, 0),
        );
        assert!(
            so_aura.aura_scope_zones.contains(&DuelZone::ExtraDeck),
            "ExtraDeck summon-zone placement restriction must project ExtraDeck aura scope, got {:?}",
            so_aura.aura_scope_zones
        );

        // Defect 4: Structural instrumental-card check preserves `"with \"Fallen of Albaz\" as material"`
        let albaz_mat = compile_card_text(
            "You can Special Summon 1 Fusion Monster from your Extra Deck with \"Fallen of Albaz\" as material.",
            Some(CardType::SPELL),
            None,
        );
        assert!(
            albaz_mat.all_visual_steps().into_iter().any(|s| {
                s.move_reason == Some(MoveReason::SpecialSummon)
                    && s.from_zones.contains(&DuelZone::ExtraDeck)
                    && s.to_zone == Some(DuelZone::MonsterZone)
            }),
            "'with \"Fallen of Albaz\" as material' must emit ExtraDeck -> MonsterZone SpecialSummon"
        );
        let millennium_rev = compile_card_text(
            "You can send this face-up card to the GY; this turn, you can Special Summon \"The Winged Dragon of Ra\" from your GY with \"Monster Reborn\", ignoring its Summoning conditions.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        assert!(
            millennium_rev
                .all_visual_steps()
                .into_iter()
                .all(|s| s.move_reason != Some(MoveReason::SpecialSummon)),
            "Millennium Revelation external-card summon permission must suppress SpecialSummon"
        );

        // Defect 5: `Tyrant's Tantrum` preserves Prohibition + `is_floodgate = true`
        let tyrants_tantrum = compile_card_text(
            "Activate by Tributing 2 monsters. Your opponent cannot activate a Spell Card unless they also send 1 Spell Card from the Deck to the Graveyard.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let tt_prohib = tyrants_tantrum
            .monster_blocks
            .iter()
            .flat_map(|b| b.all_sentences())
            .flat_map(|s| s.resolution.sub_clauses.iter())
            .find(|sub| sub.is_floodgate)
            .expect("Tyrant's Tantrum must keep is_floodgate == true");
        assert_eq!(
            tt_prohib.polarity,
            ClausePolarity::Prohibition,
            "Tyrant's Tantrum opponent activation floodgate must keep ClausePolarity::Prohibition"
        );

        // Defect 7a: Drawn-card type-inspection condition after draw (`if it is a monster, send it to the GY, also destroy that target`)
        let draw_inspect = compile_card_text(
            "Target 1 monster you control; draw 1 card, and if it is a monster, send it to the GY, also destroy that target.",
            Some(CardType::SPELL),
            None,
        );
        let di_steps = draw_inspect.all_visual_steps();
        let di_send = di_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Send))
            .expect("Drawn-card Send step");
        assert_eq!(
            di_send.from_zones,
            vec![DuelZone::Hand],
            "Drawn-card type-inspection Send must source strictly from [Hand], got {:?}",
            di_send.from_zones
        );
        let di_des = di_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Target Destroy step");
        assert!(
            di_des.from_zones.iter().copied().any(is_field_zone)
                && !di_des.from_zones.contains(&DuelZone::Hand),
            "Follow-up 'also destroy that target' must source from Field/MonsterZone, got {:?}",
            di_des.from_zones
        );

        // Defect 7b: Opponent Deck<->GY swap emits `TargetController::OpponentControl`
        let opp_swap = compile_card_text(
            "Your opponent swaps the cards in their GY with the cards in their Deck.",
            Some(CardType::TRAP),
            None,
        );
        let swap_steps: Vec<_> = opp_swap
            .all_visual_steps()
            .into_iter()
            .filter(|s| {
                (s.from_zones.contains(&DuelZone::Deck) && s.to_zone == Some(DuelZone::GY))
                    || (s.from_zones.contains(&DuelZone::GY) && s.to_zone == Some(DuelZone::Deck))
            })
            .collect();
        assert_eq!(
            swap_steps.len(),
            2,
            "Opponent Deck<->GY swap must emit 2 directional moves, got {swap_steps:?}"
        );
        assert!(
            swap_steps
                .iter()
                .all(|s| s.from_controller == TargetController::OpponentControl
                    && s.to_controller == TargetController::OpponentControl),
            "Opponent Deck<->GY swap must assign OpponentControl, got {swap_steps:?}"
        );
    }

    #[test]
    fn pass_e5_phase2_workstream_a_and_b_invariants() {
        use ygo_psct_core::types::TargetController;

        let is_field_zone = |z: DuelZone| {
            matches!(
                z,
                DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
            )
        };

        // Workstream A: Cross-clause antecedent routing (`Chaos Magical Hats`, `Lullaby of Obedience`,
        // `Grapha, Dragon Lord of Dark World`, `Kerzebs`, `Number 100`, `Materiactor Critical`, `Grinning Grave Virus`)
        let chaos_hats = compile_card_text(
            "During the Battle Phase: Choose 2 Spells/Traps from your Deck and 1 monster in your Main Monster Zone. Special Summon the Spells/Traps as Normal Monsters (ATK 0/DEF 0) in face-down Defense Position, Set the chosen monster if it is face-up, and shuffle them on the field.",
            Some(CardType::TRAP),
            None,
        );
        let ch_ss = chaos_hats
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Chaos Magical Hats SpecialSummon step");
        assert_eq!(
            ch_ss.from_zones,
            vec![DuelZone::Deck],
            "Chaos Magical Hats must Special Summon Spells/Traps strictly from [Deck]"
        );

        let lullaby = compile_card_text(
            "Pay 2000 LP and declare 1 Monster Card name; your opponent looks at their Deck, reveals 1 of the declared monsters if there is any, and applies 1 of these effects.\n● The declared monster is added to the hand of the player who activated this card.\n● The player who activated this card Special Summons the declared monster to their field in Attack Position, ignoring its Summoning conditions.",
            Some(CardType::SPELL),
            None,
        );
        let lul_ss = lullaby
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Lullaby of Obedience SpecialSummon step");
        assert_eq!(
            lul_ss.from_zones,
            vec![DuelZone::Deck],
            "Lullaby of Obedience bullet Special Summon must bind to antecedent [Deck]"
        );

        let grapha = compile_card_text(
            "If this card is discarded to the GY by card effect: Target 1 card your opponent controls; destroy that target, then, if this card was discarded from your hand to your GY by an opponent's card effect, look at 1 random card in your opponent's hand, then, if it was a monster, you can Special Summon it to your field.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let grapha_ss = grapha
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Grapha SpecialSummon step");
        assert_eq!(
            grapha_ss.from_zones,
            vec![DuelZone::Hand],
            "Grapha 'look at 1 random card in your opponent's hand ... Special Summon it' must source from [Hand]"
        );

        let kerzebs = compile_card_text(
            "2+ Level 7 monsters\nDuring the End Phase: You can Set 1 Spell Card that is attached to this card. You can only use this effect of \"Kerzebs, the Gaoled Glutton\" once per turn.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::XYZ),
            None,
        );
        let kerzebs_set = kerzebs
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Set))
            .expect("Kerzebs Set step");
        assert_eq!(
            kerzebs_set.from_zones,
            vec![DuelZone::XyzMaterial],
            "Kerzebs 'Set 1 Spell Card that is attached to this card' must source from [XyzMaterial]"
        );

        let numeron_dragon = compile_card_text(
            "2 \"Number\" Xyz Monsters with the same name and Rank\nWhen this card is destroyed by card effect: You can destroy as many monsters on the field as possible (min. 1), then, if any player(s) has a Spell/Trap in their GY, they Set 1 of them to their field.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::XYZ),
            None,
        );
        let nd_set = numeron_dragon
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Set))
            .expect("Number 100: Numeron Dragon Set step");
        assert_eq!(
            nd_set.from_zones,
            vec![DuelZone::GY],
            "Number 100: Numeron Dragon Set must source strictly from [GY]"
        );

        let materiactor = compile_card_text(
            "When a Spell/Trap Card, or monster effect, is activated: Add 1 of your materials from a \"Materiactor\" Xyz Monster you control to your hand, and if you do, negate the activation, then apply the following effect based on the card type added.\n● Trap: You can Set that added card.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let mat_set = materiactor
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Set))
            .expect("Materiactor Critical Set step");
        assert_eq!(
            mat_set.from_zones,
            vec![DuelZone::Hand],
            "Materiactor Critical 'Set that added card' must source strictly from [Hand]"
        );

        let grinning_virus = compile_card_text(
            "Tribute 1 DARK monster with 3000 or less ATK; your opponent destroys 1 card (of their choice) in their hand or Deck for every 500 ATK that monster had on the field. If you Tributed a monster with 2000 or more ATK to activate this card, look at all cards your opponent draws until the end of their 3rd turn after this card's activation, and destroy all monsters among them.",
            Some(CardType::TRAP),
            None,
        );
        assert!(
            grinning_virus
                .all_visual_steps()
                .into_iter()
                .filter(|s| s.timing == StepTiming::Resolution)
                .all(|s| !s.from_zones.iter().copied().any(is_field_zone)),
            "Grinning Grave Virus resolution steps must not leak OnField"
        );

        // Workstream B: Multi-target controllers, Equip/Cost/Target unification
        let underclock = compile_card_text(
            "2 Effect Monsters\nOnce per turn: You can target 1 face-up monster this card points to and 1 face-up monster your opponent controls; that opponent's monster loses ATK equal to the ATK of the targeted monster this card points to, until the end of this turn.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::LINK),
            None,
        );
        let uc_ctrls: Vec<TargetController> = underclock
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .map(|s| s.from_controller)
            .collect();
        assert!(
            uc_ctrls.contains(&TargetController::SelfControl)
                && uc_ctrls.contains(&TargetController::OpponentControl),
            "Underclock Taker must emit distinct SelfControl + OpponentControl targets, got {uc_ctrls:?}"
        );

        let grandpa = compile_card_text(
            "Once per turn: You can detach 1 material from \"Princess Cologne\" you control; Special Summon up to 2 Normal Monsters from your GY as DARK Level 8 monsters in Defense Position.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            grandpa.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Cost && s.from_zones.iter().copied().any(is_field_zone)
            }),
            "Grandpa Demetto quoted non-self Xyz detach must capture OnField host cost zone"
        );

        let heavenly_prison = compile_card_text(
            "During your Main Phase: You can activate this effect; this card in your hand becomes revealed until the end of your opponent's turn. While this card is revealed by this effect, Set cards on the field cannot be destroyed by card effects.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            heavenly_prison.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Cost && s.from_zones.contains(&DuelZone::Hand)
            }),
            "Lord of the Heavenly Prison must capture Hand cost zone for self-reveal"
        );

        let dark_spell_regen = compile_card_text(
            "You can banish this card from your GY and send 1 \"Monster Reborn\" from your hand or Set on your field to the GY; Special Summon 1 \"The Winged Dragon of Ra\" from your GY, ignoring its Summoning conditions.",
            Some(CardType::TRAP),
            None,
        );
        let dsr_cost_zones: Vec<DuelZone> = dark_spell_regen
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Cost)
            .flat_map(|s| s.from_zones.iter().copied())
            .collect();
        assert!(
            dsr_cost_zones.contains(&DuelZone::Hand)
                && dsr_cost_zones.iter().copied().any(is_field_zone),
            "Dark Spell Regeneration must capture both Hand and Set-on-field cost zones, got {dsr_cost_zones:?}"
        );

        let accesscode = compile_card_text(
            "2+ Effect Monsters\nIf this card is Link Summoned: You can target 1 Link Monster that was used as material for its Link Summon; this card gains ATK equal to that monster's Link Rating x 1000.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::LINK),
            None,
        );
        let acc_target = accesscode
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Target)
            .expect("Accesscode Talker Target step");
        assert!(
            acc_target.from_zones.contains(&DuelZone::GY)
                && acc_target.from_zones.contains(&DuelZone::Banished)
                && !acc_target.from_zones.iter().copied().any(is_field_zone),
            "Accesscode Talker Link-material target must source from [GY, Banished] without OnField leak, got {:?}",
            acc_target.from_zones
        );

        let train_conn = compile_card_text(
            "Must be equipped to an EARTH Machine monster, by banishing 2 Level 10 or higher Machine monsters from your GY.",
            Some(CardType::SPELL | CardType::EQUIP),
            None,
        );
        assert!(
            train_conn
                .all_visual_steps()
                .into_iter()
                .any(|s| s.timing == StepTiming::Target
                    && s.from_zones.iter().copied().any(is_field_zone)),
            "Train Connection 'Must be equipped to...' must emit OnField Target step"
        );

        let primite = compile_card_text(
            "Cannot be Normal Summoned, except by Tributing 1 Normal Monster (but can be Normal Set).",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            primite.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Cost
                    && s.move_reason == Some(MoveReason::Tribute)
                    && s.to_zone == Some(DuelZone::GY)
            }),
            "Primite Imperial Dragon 'Cannot be Normal Summoned, except by Tributing' must emit Cost Tribute"
        );

        let rope = compile_card_text(
            "When a monster(s) is destroyed by battle and sent to your GY: Discard your entire hand (min.1), then target 1 of those monsters; Special Summon it, and if you do, it gains 800 ATK.",
            Some(CardType::TRAP),
            None,
        );
        let rope_target = rope
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Target)
            .expect("Rope of Life Target step");
        assert_eq!(
            rope_target.from_controller,
            TargetController::SelfControl,
            "Rope of Life 'sent to your GY ... target 1 of those monsters' must resolve SelfControl"
        );

        let worm_king = compile_card_text(
            "You can Tribute 1 Reptile-Type \"Worm\" monster to select 1 card your opponent controls, and destroy it.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            worm_king.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Target
                    && s.from_controller == TargetController::OpponentControl
            }),
            "Worm King pre-PSCT 'select 1 card your opponent controls' must emit OpponentControl Target step"
        );

        let blast_juggler = compile_card_text(
            "You can only activate this effect during your Standby Phase. Offer this face-up card as a Tribute to select and destroy 2 face-up monsters with an ATK 1000 or less.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let bj_steps = blast_juggler.all_visual_steps();
        assert!(
            bj_steps.iter().any(|s| s.timing == StepTiming::Cost
                && s.move_reason == Some(MoveReason::Tribute)),
            "Blast Juggler 'Offer this face-up card as a Tribute to' must emit Cost Tribute"
        );
        assert!(
            bj_steps
                .iter()
                .any(|s| s.timing == StepTiming::Target
                    && s.from_controller == TargetController::Either),
            "Blast Juggler 'select and destroy 2 face-up monsters' must emit Either Target step"
        );

        let sacred_spirit = compile_card_text(
            "If you control another \"Ice Barrier\" monster, this card's End Phase effect instead becomes \"Target 1 monster your opponent controls; return that target to the hand\".",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::SPIRIT),
            None,
        );
        assert!(
            sacred_spirit.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Target
                    && s.from_controller == TargetController::OpponentControl
            }),
            "Sacred Spirit of the Ice Barrier quoted replacement target must emit OpponentControl Target step"
        );
    }

    #[test]
    fn pass_e5_phase2_critic_seven_defects_regressions() {
        use ygo_psct_core::types::TargetController;

        // Defect 1: Coordinated hypothetical `if ... would ...` protasis (`Dai Dance`,
        // `Revealer of the Ice Barrier`) must not leak protasis verbs as active moves,
        // while legitimate resolution `SpecialSummon` after `When your opponent would Normal Summon:`
        // must be preserved.
        let dai_dance = compile_card_text(
            "Choose 1 opponent's unused Main Monster Zone; if your opponent would Normal Summon/Set, or Special Summon, a monster to a Main Monster Zone, and the chosen zone can be used, they must use that zone.",
            Some(CardType::TRAP),
            None,
        );
        let dai_steps = dai_dance.all_visual_steps();
        assert!(
            !dai_steps
                .iter()
                .any(|s| s.move_reason == Some(MoveReason::SpecialSummon)),
            "Dai Dance must not emit a spurious SpecialSummon move from its hypothetical protasis: {dai_steps:#?}"
        );
        assert!(
            !dai_steps.iter().any(|s| s.action == ActionKind::Move),
            "Dai Dance must not emit any Move steps: {dai_steps:#?}"
        );
        assert!(
            dai_steps.iter().any(|s| {
                s.action == ActionKind::DeclareOrRule
                    && s.from_zones.contains(&DuelZone::MonsterZone)
            }),
            "Dai Dance must still record its MonsterZone placement rule: {dai_steps:#?}"
        );

        let revealer = compile_card_text(
            "If you would discard, or send a card(s) from your hand to the GY, to activate an \"Ice Barrier\" monster's effect, you can banish this card from your GY instead of 1 of those cards.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let rev_steps = revealer.all_visual_steps();
        assert!(
            !rev_steps
                .iter()
                .any(|s| s.move_reason == Some(MoveReason::Send)),
            "Revealer of the Ice Barrier must not emit a spurious Send move from its hypothetical protasis: {rev_steps:#?}"
        );
        assert!(
            rev_steps.iter().any(|s| {
                s.move_reason == Some(MoveReason::Banish)
                    && s.targets_self
                    && s.from_zones.contains(&DuelZone::GY)
            }),
            "Revealer of the Ice Barrier must still emit its GY self-banish replacement step: {rev_steps:#?}"
        );

        let counter_ss = compile_card_text(
            "When your opponent would Normal Summon a monster: Negate the Summon, and if you do, Special Summon 1 monster from your hand.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let counter_steps = counter_ss.all_visual_steps();
        assert!(
            counter_steps.iter().any(|s| s.action == ActionKind::Negate),
            "Counter Trap must keep its Negate step: {counter_steps:#?}"
        );
        assert!(
            counter_steps.iter().any(|s| {
                s.timing == StepTiming::Resolution
                    && s.move_reason == Some(MoveReason::SpecialSummon)
                    && s.from_zones.contains(&DuelZone::Hand)
            }),
            "Counter Trap must preserve its legitimate resolution SpecialSummon from Hand: {counter_steps:#?}"
        );

        // Defect 2: Anaphoric `"second/another such card"` follow-up `AddToHand` inherits strictly
        // from the preceding resolution `AddToHand` step's `from_zones`, never leaking `Hand` or
        // scanning unrelated cost zones (`ExtraDeck`/`GY`/`Banished`).
        let fusion_draft = compile_card_text(
            "Discard 1 card, then reveal 1 Fusion Monster in your Extra Deck; add 1 of the Fusion Materials whose names are mentioned on that revealed monster from your Deck or GY to your hand, except the discarded card, then you can add a second such card to your hand, if the first card added was a Normal Monster.",
            Some(CardType::SPELL),
            None,
        );
        let fd_sents = collect_sentences(&fusion_draft);
        assert_eq!(fd_sents.len(), 1);
        assert!(fd_sents[0].resolution.sub_clauses.len() >= 2);
        let fd_sub1_add = fd_sents[0].resolution.sub_clauses[1]
            .visual_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::AddToHand))
            .expect("Fusion Draft sub[1] AddToHand step");
        assert!(
            fd_sub1_add.from_zones.contains(&DuelZone::Deck)
                && fd_sub1_add.from_zones.contains(&DuelZone::GY)
                && !fd_sub1_add.from_zones.contains(&DuelZone::Hand)
                && !fd_sub1_add.from_zones.contains(&DuelZone::ExtraDeck),
            "Fusion Draft sub[1] must source strictly from [Deck, GY]: {:?}",
            fd_sub1_add.from_zones
        );

        let unseen_second_add = compile_card_text(
            "Banish 1 card from your GY; add 1 monster from your Deck to your hand, then you can add a second such card to your hand.",
            Some(CardType::SPELL),
            None,
        );
        let unseen_sents = collect_sentences(&unseen_second_add);
        assert!(unseen_sents[0].resolution.sub_clauses.len() >= 2);
        let unseen_sub1_add = unseen_sents[0].resolution.sub_clauses[1]
            .visual_steps
            .iter()
            .find(|s| s.move_reason == Some(MoveReason::AddToHand))
            .expect("Unseen second-such-card sub[1] AddToHand step");
        assert_eq!(
            unseen_sub1_add.from_zones,
            vec![DuelZone::Deck],
            "Unseen second-such-card AddToHand must source strictly from [Deck], not GY/Banished/Hand"
        );

        // Defect 3: Semicolon-less infinitive cost promotion must respect PSCT colons and clause/
        // relative-clause boundaries so resolution Discard/Tribute are never misclassified as Cost.
        let ce1 = compile_card_text(
            "During your Main Phase: You can discard 1 monster whose effect can be activated to draw 1 card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            ce1.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Resolution && s.move_reason == Some(MoveReason::Discard)
            }) && !ce1.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Cost && s.move_reason == Some(MoveReason::Discard)
            }),
            "Modern PSCT colon-only Discard with relative-clause 'whose ... to draw' must stay Resolution"
        );

        let ce2 = compile_card_text(
            "If this card is Summoned: You can Tribute 1 monster that allows you to destroy a card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            ce2.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Resolution && s.move_reason == Some(MoveReason::Tribute)
            }) && !ce2.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Cost && s.move_reason == Some(MoveReason::Tribute)
            }),
            "Modern PSCT colon-only Tribute with relative-clause 'that allows you to destroy' must stay Resolution"
        );

        let ce3 = compile_card_text(
            "If your opponent activates a card effect to destroy a monster you control, you can discard 1 card, and if you do, draw 1 card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            ce3.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Resolution && s.move_reason == Some(MoveReason::Discard)
            }) && !ce3.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Cost && s.move_reason == Some(MoveReason::Discard)
            }),
            "Leading-If 'to destroy' preceding 'you can discard' must not promote Discard to Cost"
        );

        // Defect 4: Semicolon-less `select` targeting must not fire on non-card declarations
        // (`Monster Card Type`) or Modern PSCT colon-only sentences without semicolons.
        let select_type = compile_card_text(
            "Select 1 Monster Card Type (Fusion, Synchro, Xyz, or Link). Neither player can Special Summon monsters of that Type.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        assert!(
            !select_type
                .all_visual_steps()
                .into_iter()
                .any(|s| s.timing == StepTiming::Target),
            "'Select 1 Monster Card Type' must emit zero Target steps"
        );

        let colon_select = compile_card_text(
            "If you control a Dragon monster: Select 1 monster your opponent controls and banish it.",
            Some(CardType::TRAP),
            None,
        );
        assert!(
            !colon_select
                .all_visual_steps()
                .into_iter()
                .any(|s| s.timing == StepTiming::Target),
            "Modern PSCT colon-only 'Select 1 monster' without semicolon must emit zero Target steps"
        );

        // Defect 5: Quoted replacement targeting must extract zones and controllers using the
        // compiler's full target parser (supporting GY/Banished/Field and self/opponent possessives).
        let quoted_gy_self = compile_card_text(
            "If you control another \"Ice Barrier\" monster, this card's End Phase effect instead becomes \"Target 1 monster in your GY; Special Summon it\".",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::SPIRIT),
            None,
        );
        let q_gy_target = quoted_gy_self
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Target)
            .expect("Quoted GY replacement Target step");
        assert_eq!(q_gy_target.from_zones, vec![DuelZone::GY]);
        assert_eq!(q_gy_target.from_controller, TargetController::SelfControl);

        let quoted_gy_opp = compile_card_text(
            "If you control another \"Ice Barrier\" monster, this card's End Phase effect instead becomes \"Target 1 monster in your opponent's GY; banish it\".",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::SPIRIT),
            None,
        );
        let q_opp_target = quoted_gy_opp
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Target)
            .expect("Quoted opponent GY replacement Target step");
        assert_eq!(q_opp_target.from_zones, vec![DuelZone::GY]);
        assert_eq!(
            q_opp_target.from_controller,
            TargetController::OpponentControl
        );

        // Defect 6: Non-self quoted Xyz detach host step must inherit controller from the
        // `MoveReason::Detach` cost step instead of hardcoding `SelfControl`.
        let opp_detach = compile_card_text(
            "Once per turn: You can detach 1 material from a \"Number\" Xyz Monster your opponent controls; draw 1 card.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let opp_detach_steps = opp_detach.all_visual_steps();
        let detach_step = opp_detach_steps
            .iter()
            .find(|s| s.timing == StepTiming::Cost && s.move_reason == Some(MoveReason::Detach))
            .expect("Detach cost step");
        let host_step = opp_detach_steps
            .iter()
            .find(|s| s.timing == StepTiming::Cost && s.subject_label == "Host Xyz Monster")
            .expect("Host Xyz Monster step");
        assert_eq!(
            detach_step.from_controller,
            TargetController::OpponentControl
        );
        assert_eq!(host_step.from_controller, TargetController::OpponentControl);

        // Defect 7: Structural replacements for 1-card phrase fingerprints.
        // 7a: On-field flip-down `"Set the chosen monster if it is face-up"` handled structurally
        // in `is_flip_face_up_monsters_down` as `ChangePosition { FlipFaceDown }`.
        let chaos_hats = compile_card_text(
            "Special Summon the Spells/Traps as Normal Monsters (Spellcaster/DARK/Level 8/ATK 0/DEF 0) in face-down Defense Position (their names become \"Chaos Magical Hats\" even while face-down), Set the chosen monster if it is face-up, and shuffle them on the field.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let ch_steps = chaos_hats.all_visual_steps();
        assert!(
            !ch_steps.iter().any(|s| s.move_reason == Some(MoveReason::Set)),
            "Chaos Magical Hats must not emit a zone-moving Set step for flipping a face-up monster: {ch_steps:#?}"
        );
        assert!(
            ch_steps.iter().any(|s| {
                s.action == ActionKind::ChangePosition
                    && s.sub_detail == SubActionDetail::FlipFaceDown
            }),
            "Chaos Magical Hats must emit FlipFaceDown ChangePosition step structurally: {ch_steps:#?}"
        );

        // 7b: Generalized self-in-hand reveal activation cost (both inchoative `"becomes revealed"`
        // and active `"reveal this card in your hand"` with empty `;` cost).
        let lord_prison = compile_card_text(
            "During your Main Phase: You can activate this effect; this card in your hand becomes revealed until the end of your opponent's turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            lord_prison.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Cost
                    && s.action == ActionKind::RevealOrLook
                    && s.targets_self
                    && s.from_zones.contains(&DuelZone::Hand)
            }),
            "Lord of the Heavenly Prison must emit self-in-hand RevealOrLook cost step structurally"
        );
        let unseen_hand_rev = compile_card_text(
            "During your Main Phase: You can activate this effect; reveal this card in your hand until the End Phase.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            unseen_hand_rev.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Cost
                    && s.action == ActionKind::RevealOrLook
                    && s.targets_self
                    && s.from_zones.contains(&DuelZone::Hand)
            }),
            "Generalized empty-cost self-in-hand Reveal resolution must emit Hand reveal cost step"
        );

        // 7c: Anaphoric `"It ..."` subject clause immediately following `"Equip only to ..."` on
        // an Equip Spell (generalizes `Instant Neo Space` to any anaphoric `"It ..."` Equip rule
        // while not firing on non-Equip Spells).
        let instant_neo = compile_card_text(
            "Equip only to a Fusion Monster that lists \"Elemental HERO Neos\" as material. It does not have to activate its effect during the End Phase to shuffle itself into the Extra Deck.",
            Some(CardType::SPELL | CardType::EQUIP),
            None,
        );
        let neo_steps = collect_owned_steps(&instant_neo);
        let neo_aura = ygo_psct_core::board_aura::extract_board_aura_state(
            Some(&instant_neo),
            None,
            &neo_steps,
            Some(CardType::SPELL | CardType::EQUIP),
            (0, neo_steps.len()),
        );
        assert!(
            neo_aura.aura_scope_zones.contains(&DuelZone::MonsterZone),
            "Instant Neo Space anaphoric 'It ...' after 'Equip only to ...' must project MonsterZone aura"
        );

        let unseen_equip_it = compile_card_text(
            "Equip only to a Dragon monster. It can make a second attack during each Battle Phase.",
            Some(CardType::SPELL | CardType::EQUIP),
            None,
        );
        let ueq_steps = collect_owned_steps(&unseen_equip_it);
        let ueq_aura = ygo_psct_core::board_aura::extract_board_aura_state(
            Some(&unseen_equip_it),
            None,
            &ueq_steps,
            Some(CardType::SPELL | CardType::EQUIP),
            (0, ueq_steps.len()),
        );
        assert!(
            ueq_aura.aura_scope_zones.contains(&DuelZone::MonsterZone),
            "Unseen Equip Spell anaphoric 'It ...' after 'Equip only to ...' must project MonsterZone aura"
        );

        let non_equip_it = compile_card_text(
            "It does not have to activate its effect during the End Phase.",
            Some(CardType::SPELL),
            None,
        );
        let ne_steps = collect_owned_steps(&non_equip_it);
        let ne_aura = ygo_psct_core::board_aura::extract_board_aura_state(
            Some(&non_equip_it),
            None,
            &ne_steps,
            Some(CardType::SPELL),
            (0, ne_steps.len()),
        );
        assert!(
            !ne_aura.aura_scope_zones.contains(&DuelZone::MonsterZone),
            "Standalone 'It does not...' on a non-Equip Spell must not project MonsterZone aura"
        );
    }

    #[test]
    fn pass_e5_phase3_four_macro_clusters_invariants() {
        use ygo_psct_core::types::TargetController;
        use ygo_psct_core::visualizer::CountSpec;

        let is_field_zone = |z: DuelZone| {
            matches!(
                z,
                DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
            )
        };

        // ------------------------------------------------------------------
        // Macro-Cluster 1: Resolution Transition Graph
        // ------------------------------------------------------------------
        // 1a. ExtraDeck-origin TemporaryBanishReturn (Banquet of Millions / Alba Los) +
        //     negative control (anaphoric `"from it"` after `"look at your opponent's Extra Deck"`).
        let banquet = compile_card_text(
            "Banish any number of cards from your Extra Deck face-down, and banish the same number of random face-down cards from your opponent's Extra Deck, face-up, until the End Phase.",
            Some(CardType::TRAP),
            None,
        );
        assert!(
            banquet.all_visual_steps().into_iter().any(|s| {
                s.sub_detail == SubActionDetail::TemporaryBanishReturn
                    && s.from_zones.contains(&DuelZone::Banished)
                    && s.to_zone == Some(DuelZone::ExtraDeck)
            }),
            "Explicit ExtraDeck temporary banish must synthesize Banished->ExtraDeck TemporaryBanishReturn"
        );
        let look_banish_it = compile_card_text(
            "If this card is Synchro Summoned: You can look at your opponent's Extra Deck, and if you do, banish (face-up) 1 card from it (until the End Phase).",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::SYNCHRO),
            None,
        );
        assert!(
            !look_banish_it.all_visual_steps().into_iter().any(|s| {
                s.sub_detail == SubActionDetail::TemporaryBanishReturn
                    && s.to_zone == Some(DuelZone::ExtraDeck)
            }),
            "Anaphoric 'from it' after 'look at your opponent's Extra Deck' must not synthesize ExtraDeck TemporaryBanishReturn"
        );

        // 1b. Comma-aware coordinated self+other/target moves (`Background Dragon`,
        //     `Yummyusment☆Mignon` companion non-self step without leaking self Banished range).
        let bg_dragon = compile_card_text(
            "If this card is in the GY and you control no cards: You can Special Summon both this card, and 1 Level 4 or lower Dragon monster from your hand, in Defense Position, but banish this card when it leaves the field.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let bg_ss = bg_dragon
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Background Dragon SpecialSummon step");
        assert!(
            bg_ss.from_zones.contains(&DuelZone::Hand) && bg_ss.from_zones.contains(&DuelZone::GY),
            "Background Dragon 'both this card, and 1 ... from your hand' must include both Hand and GY, got {:?}",
            bg_ss.from_zones
        );

        let yummy_mignon = compile_card_text(
            "If this card is in your GY: You can target 2 \"Yummy\" monsters in your GY and/or banishment; place this card, and them, on the bottom of the Deck in any order.",
            Some(CardType::SPELL | CardType::FIELD),
            None,
        );
        let ym_steps = yummy_mignon.all_visual_steps();
        assert!(
            ym_steps.iter().any(|s| {
                s.sub_detail == SubActionDetail::PlaceOnTopOrBottomOfDeck
                    && !s.targets_self
                    && s.from_zones.contains(&DuelZone::Banished)
                    && s.to_zone == Some(DuelZone::Deck)
            }),
            "Yummyusment☆Mignon must emit companion non-self Banished->Deck step: {ym_steps:#?}"
        );
        assert!(
            !ym_steps
                .iter()
                .any(|s| { s.targets_self && s.from_zones.contains(&DuelZone::Banished) }),
            "Yummyusment☆Mignon must never leak Banished onto the targets_self step: {ym_steps:#?}"
        );

        // 1c. Post-destruction re-Set (`Toadally Awesome`: GY->OnField) vs non-destroyed re-Set
        //     (`Red Reboot`: OnField->OnField), delayed End-Phase post-summon return (`Supay`),
        //     and predicate-scoped `SpecialSummon` (`Rescue Hamster`).
        let toadally = compile_card_text(
            "Once per turn, when your opponent activates a Spell/Trap Card, or monster effect (Quick Effect): You can send 1 Aqua monster from your hand or face-up field to the GY; negate the activation, and if you do, destroy that card, then you can Set it to your field.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::XYZ),
            None,
        );
        let toad_set = toadally
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Set))
            .expect("Toadally Awesome Set step");
        assert_eq!(
            toad_set.from_zones,
            vec![DuelZone::GY],
            "Post-destruction 'destroy that card, then you can Set it' must source from GY"
        );

        let supay = compile_card_text(
            "When this card is sent from the field to the GY by card effect: You can Special Summon 1 \"Oracle of the Sun\" from your Deck, and if you do, double its ATK, also return it to the hand during the End Phase of this turn.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::TUNER),
            None,
        );
        let supay_ret = supay
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Return))
            .expect("Supay Return step");
        assert!(
            supay_ret.from_zones.iter().copied().all(is_field_zone)
                && !supay_ret.from_zones.contains(&DuelZone::GY),
            "Delayed End Phase return of summoned monster must originate on field, not GY: {:?}",
            supay_ret.from_zones
        );

        let rescue_hamster = compile_card_text(
            "If this card was Normal Summoned this turn and you have a face-up Level 5 or lower Pendulum Monster Card in your Extra Deck: You can Tribute this card; choose 1 face-up Level 5 or lower Pendulum Monster Card in your Extra Deck, and Special Summon 2 monsters from your Deck with the same name as that card.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM),
            None,
        );
        let rh_ss = rescue_hamster
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("Rescue Hamster SpecialSummon step");
        assert_eq!(
            rh_ss.from_zones,
            vec![DuelZone::Deck],
            "Predicate-scoped SpecialSummon must not leak ExtraDeck from preceding 'choose 1 ... in your Extra Deck'"
        );

        // ------------------------------------------------------------------
        // Macro-Cluster 2: Continuous vs. Triggered / Self-Only Aura Scope
        // ------------------------------------------------------------------
        // 2a. Synchro non-self Level+Tuner treatment (`Cupsy★Yummy Way`) projects MonsterZone aura,
        //     while Trap-monster bullet self-scaling (`Stronghold the Hidden Fortress`) does not.
        let yummy_synchro = compile_card_text(
            "1 Tuner + 1 non-Tuner monster\nFor this card's Synchro Summon, you can treat 1 Link-1 monster you control as a Level 1 Tuner.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::TUNER | CardType::SYNCHRO),
            None,
        );
        let ys_steps = collect_owned_steps(&yummy_synchro);
        let ys_aura = ygo_psct_core::board_aura::extract_board_aura_state(
            Some(&yummy_synchro),
            None,
            &ys_steps,
            Some(CardType::MONSTER | CardType::EFFECT | CardType::TUNER | CardType::SYNCHRO),
            (0, ys_steps.len()),
        );
        assert!(
            ys_aura.aura_scope_zones.iter().copied().any(is_field_zone),
            "Synchro non-self Level+Tuner treatment must project OnField aura: {:?}",
            ys_aura.aura_scope_zones
        );

        let stronghold = compile_card_text(
            "Special Summon this card as an Effect Monster (Machine/EARTH/Level 4/ATK 0/DEF 2000) with the following effects (this card is also still a Trap).\n● Gains 1000 ATK for each \"Shining Sarcophagus\", and monster that mentions it, that you control.\n● Once per turn, when an opponent's monster declares an attack, while you control \"Shining Sarcophagus\": You can destroy that monster.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let sh_steps = collect_owned_steps(&stronghold);
        let sh_aura = ygo_psct_core::board_aura::extract_board_aura_state(
            Some(&stronghold),
            None,
            &sh_steps,
            Some(CardType::TRAP | CardType::CONTINUOUS),
            (0, sh_steps.len()),
        );
        assert!(
            !sh_aura.aura_scope_zones.iter().copied().any(is_field_zone),
            "Trap-monster elided-subject self-scaling bullet must not leak OnField aura: {:?}",
            sh_aura.aura_scope_zones
        );

        // 2b. Field-group GY-inclusive battle negate (`Dark Ruler Ha Des`) records GY on Negate,
        //     whereas self-only battle negate (`Ancient Gear Beast`) does not.
        let ha_des = compile_card_text(
            "Cannot be Special Summoned from the GY. Negate the effects (including in the GY) of monsters destroyed by battle with Fiend monsters you control.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            ha_des.all_visual_steps().into_iter().any(|s| {
                s.action == ActionKind::Negate && s.from_zones.contains(&DuelZone::GY)
            }),
            "Dark Ruler Ha Des field-group '(including in the GY)' negate must include GY"
        );
        let ag_beast = compile_card_text(
            "Cannot be Special Summoned. Negate the effects of an opponent's monster destroyed by battle with this card (including in the GY).",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            !ag_beast.all_visual_steps().into_iter().any(|s| {
                s.action == ActionKind::Negate && s.from_zones.contains(&DuelZone::GY)
            }),
            "Self-only non-activated battle negate '(including in the GY)' must not project GY aura"
        );

        // ------------------------------------------------------------------
        // Macro-Cluster 3: Non-Move Zone-Presence Emission Pipeline
        // ------------------------------------------------------------------
        // 3a. Bare-plural field-group ChangeStat promoted to CountSpec::All (`Ectoplasmic Fortification`)
        let ecto = compile_card_text(
            "Activate 1 of these effects;\n● Zombie monsters you control gain 400 ATK, then you can draw cards equal to the number of \"Call of the Haunted\" you control.",
            Some(CardType::SPELL),
            None,
        );
        assert!(
            ecto.all_visual_steps().into_iter().any(|s| {
                s.action == ActionKind::ChangeStat
                    && s.count == CountSpec::All
                    && s.from_zones.contains(&DuelZone::MonsterZone)
            }),
            "Bare-plural field-group ChangeStat must promote to CountSpec::All on MonsterZone"
        );

        // 3b. Monster XyzMaterial grant header (`Infinitrack Road Roller`) records XyzMaterial
        //     with conditional gating (`has_when_condition_prefix`) so it never leaks aura::XyzMaterial.
        let road_roller = compile_card_text(
            "An Xyz Monster whose original Type is Machine and has this card as material gains this effect.\n● Face-up monsters your opponent controls are changed to Defense Position, also they lose 1000 DEF.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            road_roller.all_visual_steps().into_iter().any(|s| {
                s.sub_detail == SubActionDetail::MaterialExtension
                    && s.from_zones.contains(&DuelZone::XyzMaterial)
            }),
            "Monster XyzMaterial-grant header must emit MaterialExtension step with XyzMaterial"
        );

        // 3c. Explicit Main Deck reveal (`Nobleman of Crossout`), draw-trigger look (`Draw Discharge`),
        //     and Extra Deck excavate (`Cynet Storm`) must not leak Hand/Deck false positives.
        let nobleman = compile_card_text(
            "Target 1 face-down monster on the field; destroy that target, and if you do, banish it, then, if it was a Flip monster, each player reveals their Main Deck, then banishes all cards from it with that monster's name.",
            Some(CardType::SPELL),
            None,
        );
        let nob_rev = nobleman
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RevealOrLook)
            .expect("Nobleman of Crossout RevealOrLook step");
        assert_eq!(
            nob_rev.from_zones,
            vec![DuelZone::Deck],
            "'each player reveals their Main Deck' must source solely from Deck, not Hand"
        );

        let cynet_storm = compile_card_text(
            "Once per Chain, if you take 2000 or more battle or effect damage: You can shuffle the face-down cards in your Extra Deck, excavate the top card, and if it is a Cyberse Link Monster, Special Summon it.",
            Some(CardType::SPELL | CardType::FIELD),
            None,
        );
        let cs_exc = cynet_storm
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Excavate))
            .expect("Cynet Storm Excavate step");
        assert_eq!(
            cs_exc.from_zones,
            vec![DuelZone::ExtraDeck],
            "Extra Deck excavate must source from ExtraDeck, not Deck"
        );

        // ------------------------------------------------------------------
        // Macro-Cluster 4: Pass-2 Activation-Header Semantics
        // ------------------------------------------------------------------
        // 4a. Symmetric `"in each GY"` targeting (`Rank-Up-Magic Admiration of the Thousands`)
        //     and modal bullet controller refinement (`Spright Double Cross`).
        let rum_admiration = compile_card_text(
            "Target 1 or more Xyz Monsters in each GY, all of the same Rank; Special Summon from your Extra Deck, 1 \"Number C\" or \"CXyz\" monster that is 1 Rank higher than those monsters, and attach those monsters to it as material.",
            Some(CardType::SPELL),
            None,
        );
        let rum_ctrls: Vec<TargetController> = rum_admiration
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .map(|s| s.from_controller)
            .collect();
        assert_eq!(
            rum_ctrls.len(),
            2,
            "Symmetric 'in each GY' targeting must emit exactly 2 side-paired Target steps (no 3rd fabricated Either step): {rum_ctrls:?}"
        );
        assert!(
            rum_ctrls.contains(&TargetController::SelfControl)
                && rum_ctrls.contains(&TargetController::OpponentControl),
            "Symmetric 'in each GY' targeting must emit SelfControl and OpponentControl: {rum_ctrls:?}"
        );

        let spright_dc = compile_card_text(
            "Target 1 monster on the field or in either GY, then activate 1 of these effects;\n● Attach the targeted monster to 1 Rank 2 monster you control as material.\n● Place the targeted monster your opponent controls in your zone a Link-2 monster you control points to, and take control of it.",
            Some(CardType::TRAP),
            None,
        );
        assert!(
            spright_dc.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Target
                    && s.from_controller == TargetController::OpponentControl
            }),
            "Modal bullet restricting 'targeted monster your opponent controls' must synthesize OpponentControl Target step"
        );
    }

    #[test]
    fn pass_e6_adversarial_critic_defect_fixes_and_macro_clusters() {
        use ygo_psct_core::board_aura::extract_board_aura_state;
        use ygo_psct_core::chunker::chunk_sub_clause;
        use ygo_psct_core::lexer::tokenize_psct;
        use ygo_psct_core::types::{duel_zone_mask_bit, Block, CardType, TargetController};
        use ygo_psct_core::visualizer::{
            ActionKind, CountSpec, DuelZone, MoveReason, StepTiming, SubActionDetail,
        };

        // Defect 1: `hypothetical_if_would_zones_mask` must use canonical `duel_zone_mask_bit`.
        let hyp_text = "If a monster would be Special Summoned from your GY, field, or banishment, you can negate the Summon.";
        let hyp_tokens = tokenize_psct(hyp_text);
        let hyp_sem = chunk_sub_clause(&hyp_tokens).resolve_location_semantics(
            &hyp_tokens,
            &hyp_tokens,
            true,
        );
        assert_ne!(
            hyp_sem.hypothetical_if_would_zones_mask & duel_zone_mask_bit(DuelZone::GY),
            0,
            "hypothetical_if_would_zones_mask must encode DuelZone::GY via duel_zone_mask_bit"
        );
        let hyp_field_text =
            "If a card would be sent from your Field Zone to the GY, you can banish it instead.";
        let hyp_field_tokens = tokenize_psct(hyp_field_text);
        let hyp_field_sem = chunk_sub_clause(&hyp_field_tokens).resolve_location_semantics(
            &hyp_field_tokens,
            &hyp_field_tokens,
            true,
        );
        assert_ne!(
            hyp_field_sem.hypothetical_if_would_zones_mask & duel_zone_mask_bit(DuelZone::Field),
            0,
            "hypothetical_if_would_zones_mask must encode DuelZone::Field via duel_zone_mask_bit"
        );
        let hyp_ban_text =
            "If a monster would be Special Summoned from your banishment, you can negate it.";
        let hyp_ban_tokens = tokenize_psct(hyp_ban_text);
        let hyp_ban_sem = chunk_sub_clause(&hyp_ban_tokens).resolve_location_semantics(
            &hyp_ban_tokens,
            &hyp_ban_tokens,
            true,
        );
        assert_ne!(
            hyp_ban_sem.hypothetical_if_would_zones_mask & duel_zone_mask_bit(DuelZone::Banished),
            0,
            "hypothetical_if_would_zones_mask must encode DuelZone::Banished via duel_zone_mask_bit"
        );

        // Defect 2: Inline zone-check `SpecialSummon` must NOT hijack non-anaphoric hand summons.
        for neg_text in [
            "If a Level 8 monster is in the GY, Special Summon 1 Level 4 monster from your hand.",
            "If a monster is in your GY, you can Special Summon 1 monster from your hand.",
        ] {
            let doc = compile_card_text(neg_text, Some(CardType::SPELL), None);
            let ss = doc
                .all_visual_steps()
                .into_iter()
                .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
                .expect("expected SpecialSummon step");
            assert_eq!(
                ss.from_zones,
                vec![DuelZone::Hand],
                "Non-anaphoric hand summon must stay [Hand] despite GY existence condition: {neg_text}"
            );
        }

        // Defect 3: Bare-plural field-group `ChangeStat` must NOT over-promote self/anaphoric/elided subjects.
        for (name, text, ct) in [
            (
                "Brilliant Fusion",
                "When this card is activated: Fusion Summon 1 \"Gem-Knight\" Fusion Monster from your Extra Deck, using monsters from your Deck as Fusion Material, but change its ATK/DEF to 0. If this card leaves the field, destroy that monster. Once per turn: You can discard 1 Spell; the monster Special Summoned by this card's effect gains ATK/DEF equal to its original ATK/DEF, until the end of your opponent's turn.",
                CardType::SPELL | CardType::CONTINUOUS,
            ),
            (
                "Abyss Actor - Curtain Raiser",
                "If you control no monsters: You can Special Summon this card from your Pendulum Zone. You can only use this effect of \"Abyss Actor - Curtain Raiser\" once per Duel. Gains 1100 ATK if you control no other monsters. Once per turn: You can send 1 \"Abyss Script\" Spell from your Deck to the GY; add 1 face-up \"Abyss Actor\" Pendulum Monster from your Extra Deck to your hand.",
                CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM,
            ),
            (
                "Tindangle Acute Cerberus",
                "Gains 3000 ATK if you have 3 or more \"Tindangle\" monsters with different names in your GY, including \"Tindangle Base Gardna\". Gains 500 ATK for each \"Tindangle\" monster it points to.",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
            ),
            (
                "Morphtronic Magnen Bar",
                "● While in Attack Position: If your opponent controls a face-up monster(s) and you control no other monsters, this card gains ATK equal to the combined ATK of up to 2 face-up monsters your opponent controls.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Hunting Horn",
                "Target 1 face-up monster you control; it gains 100 ATK for each monster on the field, until the end of this turn.",
                CardType::SPELL,
            ),
        ] {
            let doc = compile_card_text(text, Some(ct), None);
            assert!(
                !doc.all_visual_steps()
                    .into_iter()
                    .any(|s| s.action == ActionKind::ChangeStat && s.count == CountSpec::All),
                "{name} must NOT promote singular/self/anaphoric ChangeStat to CountSpec::All"
            );
        }
        for (name, text, ct) in [
            (
                "Ectoplasmic Fortification",
                "All Zombie monsters on the field gain 100 ATK for each Zombie monster on the field.",
                CardType::SPELL,
            ),
            (
                "Magical Star Illusion",
                "Monsters you control gain 100 ATK for each Level of monsters your opponent controls.",
                CardType::SPELL,
            ),
            (
                "Dark World Archives",
                "During your Main Phase: You can discard 1 \"Dark World\" monster, and if you do, \"Dark World\" monsters you currently control gain ATK equal to the Level the discarded monster had in the hand x 100, until the end of this turn.",
                CardType::SPELL | CardType::CONTINUOUS,
            ),
            (
                "Destiny HERO - Dangerous",
                "All \"Destiny HERO\" monsters you control gain 200 ATK for each \"Destiny HERO\" monster in your GY.",
                CardType::MONSTER | CardType::EFFECT | CardType::FUSION,
            ),
        ] {
            let doc = compile_card_text(text, Some(ct), None);
            assert!(
                doc.all_visual_steps()
                    .into_iter()
                    .any(|s| s.action == ActionKind::ChangeStat && s.count == CountSpec::All),
                "{name} must still promote field-group ChangeStat to CountSpec::All"
            );
        }

        // Defect 4: `is_flip_face_up_monsters_down` must anchor `face-up` to the direct object of `Set`.
        let set_gy_doc = compile_card_text(
            "Target 1 monster in your GY; Set that monster if you control a face-up monster.",
            Some(CardType::SPELL),
            None,
        );
        let set_gy_step = set_gy_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.timing == StepTiming::Resolution && s.action == ActionKind::Move)
            .expect("expected Move step for Set from GY");
        assert_eq!(set_gy_step.move_reason, Some(MoveReason::Set));
        assert_eq!(set_gy_step.from_zones, vec![DuelZone::GY]);
        assert_ne!(set_gy_step.sub_detail, SubActionDetail::FlipFaceDown);

        let flip_anaphoric_doc = compile_card_text(
            "Choose 1 monster on the field, and Set the chosen monster if it is face-up.",
            Some(CardType::SPELL),
            None,
        );
        assert!(
            flip_anaphoric_doc
                .all_visual_steps()
                .into_iter()
                .any(|s| s.sub_detail == SubActionDetail::FlipFaceDown),
            "Anaphoric 'Set the chosen monster if it is face-up' must emit FlipFaceDown"
        );

        // Defect 5: `grants_xmaterial_effect_bullets` must preserve `sub[0]` battle protection without mutating `has_when_condition_prefix`.
        let xmat_doc = compile_card_text(
            "This card cannot be destroyed by battle, also an Xyz Monster that has this card as material gains this effect.\n● Gains 500 ATK.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let xmat_sent = xmat_doc
            .monster_blocks
            .iter()
            .find_map(|b| match b {
                Block::NumberedEffect { sentences, .. } => sentences.first(),
                _ => None,
            })
            .expect("expected NumberedEffect sentence");
        assert!(
            xmat_sent.resolution.sub_clauses.len() >= 2,
            "expected two sub-clauses"
        );
        assert!(
            !xmat_sent.resolution.sub_clauses[0]
                .location_semantics
                .has_when_condition_prefix,
            "sub[0] battle protection must NOT have has_when_condition_prefix mutated"
        );
        assert!(
            xmat_sent.resolution.sub_clauses[0].is_battle_indestructible,
            "sub[0] must preserve battle-indestructible protection semantics"
        );
        assert!(
            xmat_sent.resolution.sub_clauses[1]
                .visual_steps
                .iter()
                .any(|s| s.sub_detail == SubActionDetail::MaterialExtension),
            "MaterialExtension step must attach to the Xyz-material grant sub-clause (sub[1])"
        );
        let xmat_aura = extract_board_aura_state(
            Some(&xmat_doc),
            None,
            &[],
            Some(CardType::MONSTER | CardType::EFFECT),
            (0, 0),
        );
        assert!(
            !xmat_aura.aura_scope_zones.contains(&DuelZone::XyzMaterial),
            "Xyz-material grant header must not leak XyzMaterial into aura_scope_zones"
        );

        // Defect 6: Modal-bullet target refinement preserves preamble field zones (no MonsterZone fabrication) + symmetric SelfControl.
        let modal_st_doc = compile_card_text(
            "Target 1 Spell/Trap on the field or in either GY, then activate 1 of these effects;\n● Destroy that target.\n● Banish the targeted card your opponent controls.",
            Some(CardType::TRAP),
            None,
        );
        let modal_st_targets: Vec<_> = modal_st_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Target)
            .collect();
        assert!(
            !modal_st_targets
                .iter()
                .any(|s| s.from_zones.contains(&DuelZone::MonsterZone)),
            "Spell/Trap modal-bullet refinement must NEVER fabricate MonsterZone: {modal_st_targets:?}"
        );
        assert!(
            modal_st_targets.iter().any(|s| {
                s.from_controller == TargetController::OpponentControl
                    && s.from_zones.contains(&DuelZone::SpellTrapZone)
            }),
            "Spell/Trap modal-bullet refinement must preserve SpellTrapZone with OpponentControl"
        );
        let modal_self_doc = compile_card_text(
            "Target 1 monster on the field or in either GY, then activate 1 of these effects;\n● Destroy that target.\n● Banish the targeted monster you control.",
            Some(CardType::TRAP),
            None,
        );
        assert!(
            modal_self_doc.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Target && s.from_controller == TargetController::SelfControl
            }),
            "Symmetric 'targeted monster you control' bullet must synthesize SelfControl"
        );

        // Defect 7: Structural `from <NP>` non-self Xyz host scan for non-cost resolution `Detach`.
        for (name, text, ct) in [
            (
                "Space Cyclone",
                "Detach 1 material from a monster on the field.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
            (
                "Battlin' Boxer Shadow",
                "During your Main Phase: You can detach 1 material from a \"Battlin' Boxer\" Xyz Monster you control, and if you do, Special Summon this card from your hand.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Ryzeal Cross",
                "Once per turn, when a monster effect activated by your opponent resolves, you can detach 1 material from a \"Ryzeal\" Xyz Monster you control, and if you do, negate that effect.",
                CardType::SPELL | CardType::FIELD,
            ),
        ] {
            let doc = compile_card_text(text, Some(ct), None);
            assert!(
                doc.all_visual_steps().into_iter().any(|s| {
                    s.timing == StepTiming::Resolution
                        && s.move_reason == Some(MoveReason::Detach)
                        && s.from_zones.contains(&DuelZone::XyzMaterial)
                        && s.to_zone == Some(DuelZone::GY)
                }),
                "{name} must emit resolution DetachMaterial (XyzMaterial -> GY)"
            );
        }

        // Defect 9: Structural opponent-negate isolation (`Fairy Tail - Luna` & `Brute Enforcer`).
        let luna = compile_card_text(
            "Once per turn (Quick Effect): You can target 1 face-up monster your opponent controls; your opponent can send 1 card with that monster's name from their Deck or Extra Deck to the GY to negate this effect, otherwise return both this card and that monster to the hand.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let luna_return = luna
            .all_visual_steps()
            .into_iter()
            .find(|s| {
                s.move_reason == Some(MoveReason::Return) && s.to_zone == Some(DuelZone::Hand)
            })
            .expect("expected Luna Return -> Hand step");
        assert!(
            !luna_return.from_zones.contains(&DuelZone::Deck)
                && !luna_return.from_zones.contains(&DuelZone::ExtraDeck),
            "Opponent negate-option Deck/ExtraDeck must not leak into Luna's otherwise Return -> Hand: {:?}",
            luna_return.from_zones
        );

        // Macro-Cluster 1 & 2 Invariants:
        // 1. Stellarknight Constellar Diamond: split redirect emits GY -> Banished, aura=[Deck, GY] (no Hand/Banished FP).
        let diamond = compile_card_text(
            "3+ Level 5 LIGHT monsters\nWhile this card has material, neither player can send cards from the Deck to the GY, and any card that returns from the GY to the hand is banished instead.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::XYZ),
            None,
        );
        let diamond_aura = extract_board_aura_state(
            Some(&diamond),
            None,
            &[],
            Some(CardType::MONSTER | CardType::EFFECT | CardType::XYZ),
            (0, 0),
        );
        assert!(
            diamond_aura.aura_scope_zones.contains(&DuelZone::Deck)
                && diamond_aura.aura_scope_zones.contains(&DuelZone::GY)
                && !diamond_aura.aura_scope_zones.contains(&DuelZone::Hand)
                && !diamond_aura.aura_scope_zones.contains(&DuelZone::Banished),
            "Stellarknight Constellar Diamond aura_scope_zones must be [Deck, GY] only: {:?}",
            diamond_aura.aura_scope_zones
        );
        assert!(
            diamond.all_visual_steps().into_iter().any(|s| {
                s.move_reason == Some(MoveReason::Banish)
                    && s.from_zones == vec![DuelZone::GY]
                    && s.to_zone == Some(DuelZone::Banished)
            }),
            "Stellarknight Constellar Diamond must emit GY -> Banished redirect step"
        );

        // 2. Deep Sea Prima Donna: explicit `from your Deck` Special Summon must not gain GY from Banished target.
        let prima_donna = compile_card_text(
            "1 Tuner + 1+ non-Tuner monsters\n● You can target 1 of your opponent's banished cards; add to your hand, or Special Summon, 1 Level 4 or lower WATER monster from your Deck, and if you do, add that target to their hand.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::TUNER | CardType::SYNCHRO),
            None,
        );
        let pd_ss = prima_donna
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::SpecialSummon))
            .expect("expected Prima Donna SpecialSummon");
        assert_eq!(
            pd_ss.from_zones,
            vec![DuelZone::Deck],
            "Explicit Deck Special Summon must not leak GY from banished target"
        );

        // 3. Cucumber Horse: `these Special Summoned monsters` resolves to field, not Hand.
        let cucumber = compile_card_text(
            "At the start of the Battle Phase, if this card is in your GY: You can send 1 Plant monster from your hand or face-up field to the GY; Special Summon this card, then you can Special Summon 1 monster from either GY to your field, but send these Special Summoned monsters to the GY at the end of the Battle Phase.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let cucumber_res_hand: Vec<_> = cucumber
            .all_visual_steps()
            .into_iter()
            .filter(|s| {
                s.timing == StepTiming::Resolution && s.from_zones.contains(&DuelZone::Hand)
            })
            .collect();
        assert!(
            cucumber_res_hand.is_empty(),
            "Cucumber Horse resolution must not leak Hand from cost or 'these Special Summoned monsters': {cucumber_res_hand:?}"
        );

        // 4. Leo Wizard the Dark Fiend: floodgate Tribute Summon rule emits Hand aura, NOT active Hand -> OnField move.
        let leo_wizard = compile_card_text(
            "For a player to Normal Summon a monster from their hand with more than 1350 ATK or DEF and an original Level of 4 or lower, they must Tribute Summon it by Tributing 1 monster.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let leo_aura = extract_board_aura_state(
            Some(&leo_wizard),
            None,
            &[],
            Some(CardType::MONSTER | CardType::EFFECT),
            (0, 0),
        );
        assert!(
            leo_aura.aura_scope_zones.contains(&DuelZone::Hand),
            "Leo Wizard must emit Hand floodgate aura"
        );
        assert!(
            !leo_wizard
                .all_visual_steps()
                .into_iter()
                .any(|s| s.move_reason == Some(MoveReason::NormalSummon)),
            "Leo Wizard floodgate rule must not emit active NormalSummon move"
        );

        // 5. Ancient Gear Castle: Tribute Summon self-substitution emits Cost Tribute + NormalSummon (Hand -> OnField).
        let ag_castle = compile_card_text(
            "All \"Ancient Gear\" monsters gain 300 ATK. If you Tribute Summon an \"Ancient Gear\" monster face-up, you can Tribute this card instead, if the number of its counters is equal to or greater than the number of required Tribute(s).",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        assert!(
            ag_castle.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Cost
                    && s.move_reason == Some(MoveReason::Tribute)
                    && s.targets_self
            }),
            "Ancient Gear Castle must emit Cost Tribute for self-substitution"
        );
        assert!(
            ag_castle.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Resolution
                    && s.move_reason == Some(MoveReason::NormalSummon)
                    && s.from_zones == vec![DuelZone::Hand]
            }),
            "Ancient Gear Castle must emit NormalSummon from Hand"
        );

        // 6. Binary Blader: lingering turn-scoped battle-protection emits OnField aura.
        let binary_blader = compile_card_text(
            "2 Normal Monsters\nThis card gains these effects based on the number of monsters co-linked to this card.\n● 1+: When this card declares an attack on an opponent's monster: You can activate this effect; this card can make a second attack during each Battle Phase this turn, also if this card battles an opponent's monster this turn, that monster cannot be destroyed by that battle.",
            Some(CardType::MONSTER | CardType::EFFECT | CardType::LINK),
            None,
        );
        let bb_aura = extract_board_aura_state(
            Some(&binary_blader),
            None,
            &[],
            Some(CardType::MONSTER | CardType::EFFECT | CardType::LINK),
            (0, 0),
        );
        assert!(
            bb_aura
                .aura_scope_zones
                .iter()
                .any(|z| matches!(z, DuelZone::Field | DuelZone::MonsterZone)),
            "Binary Blader lingering turn-scoped battle protection must emit OnField aura: {:?}",
            bb_aura.aura_scope_zones
        );

        // 7. Yakusa, Lord of the Eight Thunders: mixed Main+Extra Deck target shuffle emits ExtraDeck destination.
        let yakusa = compile_card_text(
            "You can target 1 Level/Rank 8 Ritual, Fusion, Synchro, or Xyz Monster in your GY; shuffle it into the Deck, then apply the following effect depending on the returned monster's card type.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            yakusa
                .all_visual_steps()
                .into_iter()
                .any(|s| s.to_zone == Some(DuelZone::ExtraDeck)),
            "Mixed Ritual/Fusion/Synchro/Xyz GY shuffle must emit ExtraDeck destination"
        );

        // 8. Maiden of Blue Tears: side condition `and you control` must not override event-subset target controller.
        let maiden = compile_card_text(
            "If your opponent Special Summons a monster(s) and you control a Link Monster (except during the Damage Step): Target 1 of them; destroy it.",
            Some(CardType::TRAP),
            None,
        );
        assert!(
            maiden.all_visual_steps().into_iter().any(|s| {
                s.timing == StepTiming::Target && s.from_controller == TargetController::Either
            }),
            "Maiden of Blue Tears event-subset target must resolve to Either, not SelfControl"
        );
    }

    #[test]
    fn pass_w1_part1_four_adversarial_critic_defects_invariants() {
        use ygo_psct_core::board_aura::extract_board_aura_state;
        use ygo_psct_core::types::duel_zone_mask_bit;

        let aura_zones = |desc: &str, ct: CardType| -> Vec<DuelZone> {
            let doc = compile_card_text(desc, Some(ct), None);
            let steps: Vec<_> = doc.all_visual_steps().into_iter().cloned().collect();
            extract_board_aura_state(Some(&doc), None, &steps, Some(ct), (0, steps.len()))
                .aura_scope_zones
        };

        // Defect 1: Concrete-source GY redirect bitmask & plural/temporal/any-possessive handling.
        let herald = compile_card_text(
            "1 Tuner + 1+ non-Tuner monsters\nAny monster sent from the hand or Main Deck to the GY is banished instead. When a Spell/Trap Card, or monster effect, is activated (Quick Effect): You can Tribute this card; negate the activation, and if you do, destroy that card.",
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
            None,
        );
        let herald_sub = herald
            .monster_blocks
            .iter()
            .flat_map(|b| b.all_sentences())
            .flat_map(|s| s.resolution.sub_clauses.iter())
            .find(|sc| sc.location_semantics.has_restricted_sent_from_source)
            .expect("Herald of the Arc Light restricted sent-from sub-clause");
        let expected_mask = duel_zone_mask_bit(DuelZone::Hand) | duel_zone_mask_bit(DuelZone::Deck);
        assert_eq!(
            herald_sub.location_semantics.restricted_sent_from_zones_mask, expected_mask,
            "Herald of the Arc Light must capture BOTH Hand and Deck in restricted_sent_from_zones_mask"
        );
        let herald_banish = herald
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Banish))
            .expect("Herald banish redirect step");
        assert!(
            herald_banish.from_zones.contains(&DuelZone::Hand)
                && herald_banish.from_zones.contains(&DuelZone::Deck)
                && herald_banish.to_zone == Some(DuelZone::Banished),
            "Herald of the Arc Light must emit [Hand, Deck] -> Banished, got {:?} -> {:?}",
            herald_banish.from_zones,
            herald_banish.to_zone
        );

        let awakening = compile_card_text(
            "This card gains these effects based on the number of \"Uria, Lord of Searing Flames\", \"Hamon, Lord of Striking Thunder\", and/or \"Raviel, Lord of Phantasms\" with different names you control.\n● 3: Any monsters sent to your opponent's GY are banished instead.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        assert!(
            awakening.all_visual_steps().into_iter().any(|s| {
                s.move_reason == Some(MoveReason::Banish)
                    && s.from_zones == vec![DuelZone::GY]
                    && s.to_zone == Some(DuelZone::Banished)
            }),
            "Awakening of the Sacred Beasts plural 'are banished instead' must emit [GY] -> Banished"
        );

        for (name, desc, ct) in [
            (
                "General Wayne of the Ice Barrier",
                "Spells and Traps sent from the field to your opponent's GY are banished instead.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Queen of the Blazing Domain",
                "If you destroyed 2, this card gains this effect instead.\n● Any monster sent from the field to your opponent's GY is banished instead.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Ryu-Ge Realm - Wyrm Winds",
                "You can only control 1 \"Ryu-Ge Realm - Wyrm Winds\". Any monster sent from the field to the GY during your opponent's turn is banished instead.",
                CardType::SPELL | CardType::CONTINUOUS,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            assert!(
                doc.all_visual_steps().into_iter().any(|s| {
                    s.move_reason == Some(MoveReason::Banish)
                        && s.from_zones.contains(&DuelZone::Field)
                        && s.to_zone == Some(DuelZone::Banished)
                }),
                "{name} concrete-source field redirect must emit [Field] -> Banished, got {:?}",
                doc.all_visual_steps()
            );
            let aura = aura_zones(desc, ct);
            assert!(
                !aura.contains(&DuelZone::MonsterZone),
                "{name} concrete-source redirect must not leak MonsterZone field aura, got {aura:?}"
            );
        }

        // Defect 2: Continuous Xyz-material `ChangeStat` bullets consistently emit `MonsterZone` aura.
        for (name, desc, ct) in [
            (
                "Springans Captain Sargas",
                "An Xyz Monster that has this card as material gains this effect.\n● This card gains 500 ATK.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "QQ Enneagon",
                "A Rank 9 or higher Xyz Monster that has this card as material gains this effect.\n● This card gains 900 ATK.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Great Mammoth of the Netherworld",
                "A Zombie Xyz Monster that has this card as material gains this effect.\n● Gains 1000 ATK.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Purrely Delicious Memory",
                "A \"Purrely\" Xyz Monster that has this card as material gains the following effect.\n● Gains 300 ATK/DEF for each material attached to it.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
        ] {
            let zones = aura_zones(desc, ct);
            assert!(
                zones.contains(&DuelZone::MonsterZone),
                "{name} continuous Xyz-material ChangeStat grant must emit MonsterZone aura, got {zones:?}"
            );
        }

        // Defect 3: Structural `is_material_granted_effect` (no false positives on Token/trigger cards,
        // full coverage of subject/object/conditional affirmative material grants).
        for (name, desc, ct) in [
            (
                "Scapegoat",
                "Special Summon 4 \"Sheep Tokens\" (Beast/EARTH/Level 1/ATK 0/DEF 0) in Defense Position. They cannot be Tributed for a Tribute Summon. You cannot Summon other monsters the turn you activate this card (but you can Normal Set).",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
            (
                "Ojama Trio",
                "Special Summon 3 \"Ojama Tokens\" (Beast/LIGHT/Level 2/ATK 0/DEF 1000) to your opponent's field in Defense Position. They cannot be Tributed for a Tribute Summon, and each time 1 is destroyed, its controller takes 300 damage.",
                CardType::TRAP,
            ),
            (
                "Fires of Doomsday",
                "Special Summon 2 \"Doomsday Tokens\" (Fiend/DARK/Level 1/ATK 0/DEF 0) in Defense Position. They cannot be Tributed for a Tribute Summon, unless it is for a DARK monster.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
            (
                "Spool Code",
                "When an opponent's monster declares a direct attack, while you have 3 or more Cyberse monsters in your GY: Negate the attack, then, you can Special Summon up to 3 \"Spool Tokens\" (Cyberse/LIGHT/Level 1/ATK 0/DEF 0) in Defense Position. These Tokens cannot be Tributed for a Tribute Summon.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
            (
                "Fox Fire",
                "Once per turn, during the End Phase, if this card is in the GY because it was destroyed by battle and sent there this turn: Special Summon this card. This face-up card cannot be Tributed for a Tribute Summon.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Metabo Globster",
                "When you Tribute this card for the Tribute Summon of a DARK monster, Special Summon 3 \"Metabo Tokens\" (Fiend/DARK/Level 1/ATK 0/DEF 0) in Defense Position. These Tokens cannot be Tributed for a Tribute Summon.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let any_mat_grant = doc
                .all_blocks()
                .flat_map(|b| b.all_sentences())
                .flat_map(|s| s.resolution.sub_clauses.iter())
                .any(|sc| sc.is_material_granted_effect);
            assert!(
                !any_mat_grant,
                "{name} must NEVER be marked is_material_granted_effect = true"
            );
        }

        for (name, desc, ct) in [
            (
                "Psychic Tracker",
                "A Synchro Monster that used this card as material gains 600 ATK.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Djinn Disserere of Rituals",
                "The monster Ritual Summoned using this card is unaffected by Trap effects.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Deep Sea Prima Donna",
                "1 Tuner + 1+ non-Tuner monsters\nYour opponent cannot target a Synchro Monster that used this card as material with monster effects.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::TUNER | CardType::EFFECT,
            ),
            (
                "Hardened Armed Dragon",
                "If you Tribute this card for the Tribute Summon of a Level 7 or higher monster, that monster cannot be destroyed by card effects.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Star Seraph Scepter",
                "An Xyz Monster that was Summoned using 3 or more monsters, including this card on the field, as materials gains this effect.\n● When it is Xyz Summoned: You can draw 1 card.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(desc, Some(ct), None);
            let any_mat_grant = doc
                .all_blocks()
                .flat_map(|b| b.all_sentences())
                .flat_map(|s| s.resolution.sub_clauses.iter())
                .any(|sc| sc.is_material_granted_effect);
            assert!(
                any_mat_grant,
                "{name} affirmative material/tribute-grant clause must set is_material_granted_effect = true"
            );
        }

        // Defect 4: Structural replacements for Winged Kuriboh LV9 & Yakusa fingerprints.
        for (name, desc) in [
            (
                "Winged Kuriboh LV9",
                "Spell Cards that have been activated are banished instead of being sent to the GY.",
            ),
            (
                "Generalized activated Trap redirect",
                "Trap Cards that have been activated are banished instead of being sent to the GY.",
            ),
        ] {
            let doc = compile_card_text(desc, Some(CardType::MONSTER | CardType::EFFECT), None);
            assert!(
                doc.all_visual_steps().into_iter().any(|s| {
                    s.move_reason == Some(MoveReason::Banish)
                        && s.from_zones == vec![DuelZone::SpellTrapZone]
                        && s.to_zone == Some(DuelZone::Banished)
                }),
                "{name} must emit [SpellTrapZone] -> Banished structurally, got {:?}",
                doc.all_visual_steps()
            );
        }

        // Generalized parenthetical Extra Deck target shuffle emits ExtraDeck, while non-target
        // shuffles (`Lacrima the Crimson Tears`, `Cosmic Flare`) do NOT emit false ExtraDeck.
        let paren_ed_shuffle = compile_card_text(
            "Target 1 monster (Fusion, Synchro, Xyz, or Link) in your GY; shuffle it into the Deck.",
            Some(CardType::SPELL),
            None,
        );
        assert!(
            paren_ed_shuffle
                .all_visual_steps()
                .into_iter()
                .any(|s| s.to_zone == Some(DuelZone::ExtraDeck)),
            "Parenthetical Extra Deck target shuffle must emit ExtraDeck destination"
        );

        let lacrima = compile_card_text(
            "During your opponent's turn, if this card is in your GY (Quick Effect): You can target 1 \"Fiendsmith\" Link Monster in your GY; shuffle this card into the Deck, and if you do, Special Summon that target.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert!(
            !lacrima
                .all_visual_steps()
                .into_iter()
                .any(|s| s.to_zone == Some(DuelZone::ExtraDeck)),
            "Lacrima shuffling 'this card' (not the targeted Link Monster) must NOT emit ExtraDeck"
        );

        let cosmic_flare = compile_card_text(
            "Target 1 \"Stardust\" Synchro Monster you control; this turn, if that Synchro Monster you control battles an opponent's monster, shuffle that opponent's monster into the Deck at the start of the Damage Step.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        assert!(
            !cosmic_flare
                .all_visual_steps()
                .into_iter()
                .any(|s| s.to_zone == Some(DuelZone::ExtraDeck)),
            "Cosmic Flare shuffling 'that opponent's monster' must NOT emit ExtraDeck"
        );
    }

    #[test]
    fn pass_w1_part2_core_requirements_and_entity_query_invariants() {
        use ygo_psct_core::db::CardIndex;
        use ygo_psct_core::entity_query::{
            active_query_for_entity, active_query_for_entity_in_text_with_step_context_and_cost,
            infer_generic_label_suffix_from_query, is_leaf_suppressed_ref,
            select_step_query_for_requirement,
        };
        use ygo_psct_core::query::{CardCategoryFilter, CardQuery, DeckZoneScope};
        use ygo_psct_core::requirements::{
            build_resolved_archetype_groups, build_resolved_requirements,
            expand_requirements_for_drawer, format_friendly_group_title, friendly_ruling_tip,
            ActiveRequirementQuery,
        };
        use ygo_psct_core::types::{AnnotatedSpan, EntitySpan, Span};

        let index = CardIndex::cached_corpus_index();

        // 1. `build_resolved_requirements` grouping & friendly heading/ruling-tip formatting
        let soul_servant = index.get_card(23020408).expect("Soul Servant");
        let soul_doc = ygo_psct_core::compile_card(soul_servant, Some(index));
        let soul_reqs = build_resolved_requirements(soul_servant, &soul_doc, index);
        assert!(
            !soul_reqs.is_empty(),
            "Soul Servant must resolve requirement groups in ygo_psct_core::requirements"
        );
        assert!(
            soul_reqs
                .iter()
                .any(|r| r.label == "Specifically Named Cards" && !r.cards.is_empty()),
            "Soul Servant must include Specifically Named Cards group"
        );
        assert_eq!(
            format_friendly_group_title(
                "Resolution Filter: \"Dark Magician\" Spell/Trap (Main Deck)"
            ),
            "\"Dark Magician\" Spells/Traps (Main Deck)"
        );
        assert!(
            friendly_ruling_tip(&CardQuery::MentionsCard(46986414), "").is_some(),
            "MentionsCard query must produce a ruling tip"
        );

        // 2. `expand_requirements_for_drawer` promotes active query to index 0 and deduplicates
        let dm_active = ActiveRequirementQuery {
            label: "Cards that mention \"Dark Magician\"".to_string(),
            rule_note: String::new(),
            query: CardQuery::MentionsCard(46986414),
        };
        let expanded =
            expand_requirements_for_drawer(soul_servant.id, &soul_reqs, Some(&dm_active), index);
        assert!(
            !expanded.is_empty() && !expanded[0].cards.is_empty(),
            "Active MentionsCard query must resolve and appear first in drawer expansion"
        );
        let first_friendly = format_friendly_group_title(&expanded[0].label);
        assert!(
            expanded[1..]
                .iter()
                .all(|g| format_friendly_group_title(&g.label) != first_friendly),
            "Drawer expansion must deduplicate the promoted group against remaining groups"
        );

        // 3. `build_resolved_archetype_groups` resolves direct archetype membership & sorted pools
        let dm = index.get_card(46986414).expect("Dark Magician");
        let arch_groups = build_resolved_archetype_groups(dm, index);
        assert!(
            arch_groups
                .iter()
                .any(|g| g.name.eq_ignore_ascii_case("Dark Magician")
                    && g.is_direct_member
                    && !g.cards.is_empty()),
            "Dark Magician must resolve its direct archetype group with member cards"
        );

        // 4. `entity_query`: active query resolution, step-query selection, label suffix inference,
        //    and self-restriction leaf suppression.
        let card_entity = EntitySpan::Card {
            id: 46986414,
            name: "Dark Magician".to_string(),
        };
        let active_card = active_query_for_entity(&card_entity).expect("Card entity active query");
        assert_eq!(active_card.query, CardQuery::NamedCard(46986414));

        assert_eq!(
            infer_generic_label_suffix_from_query(&CardQuery::Category(
                CardCategoryFilter::SpellOrTrap
            )),
            Some("Spell/Trap")
        );
        assert_eq!(
            infer_generic_label_suffix_from_query(&CardQuery::Category(
                CardCategoryFilter::MainDeckMonster
            )),
            Some("monster")
        );

        let arch_entity = EntitySpan::Archetype {
            name: "Dark Magician".to_string(),
            setcode: Some(0x10a2),
            category_suffix: "card".to_string(),
        };
        let step_q = CardQuery::And(vec![
            CardQuery::Archetype {
                name: "Dark Magician".to_string(),
                setcode: Some(0x10a2),
            },
            CardQuery::Category(CardCategoryFilter::SpellOrTrap),
        ]);
        let step_bound = active_query_for_entity_in_text_with_step_context_and_cost(
            &arch_entity,
            "Add 1 \"Dark Magician\" card from your Deck to your hand.",
            Span::new(6, 26),
            DeckZoneScope::MainDeckOnly,
            false,
            Some(&step_q),
            Some(index),
        )
        .expect("Step-bound archetype active query");
        assert!(
            step_bound.label.contains("Spell/Trap"),
            "Generic 'card' suffix must upgrade to 'Spell/Trap' from step_query, got {}",
            step_bound.label
        );

        let leaf_req = CardQuery::Category(CardCategoryFilter::Spell);
        let branch_or = CardQuery::Or(vec![
            CardQuery::Category(CardCategoryFilter::Spell),
            CardQuery::Category(CardCategoryFilter::Trap),
        ]);
        assert_eq!(
            select_step_query_for_requirement(
                &branch_or,
                &leaf_req,
                DeckZoneScope::Any,
                false,
                Some(index),
            ),
            Some(CardQuery::Category(CardCategoryFilter::Spell))
        );

        let opt_text = "You can only use this effect of \"Soul Servant\" once per turn.";
        let name_start = opt_text.find("\"Soul Servant\"").unwrap();
        let self_leaf = AnnotatedSpan {
            span: Span::new(name_start, name_start + "\"Soul Servant\"".len()),
            entity: EntitySpan::Card {
                id: 23020408,
                name: "Soul Servant".to_string(),
            },
        };
        assert!(
            is_leaf_suppressed_ref(opt_text, &self_leaf, 23020408, "Soul Servant"),
            "HOPT self-reference must be suppressed as plain text"
        );
        let non_self_text = "Special Summon 1 \"Dark Magician\" from your GY.";
        let dm_start = non_self_text.find("\"Dark Magician\"").unwrap();
        let non_self_leaf = AnnotatedSpan {
            span: Span::new(dm_start, dm_start + "\"Dark Magician\"".len()),
            entity: card_entity,
        };
        assert!(
            !is_leaf_suppressed_ref(non_self_text, &non_self_leaf, 23020408, "Soul Servant"),
            "Active non-self card reference must remain interactive"
        );
    }

    #[test]
    fn pass_w2_core_pool_filter_invariants() {
        use ygo_psct_core::archetype::ArchetypeEntry;
        use ygo_psct_core::db::{CardIndex, CardSummary};
        use ygo_psct_core::pool_filter::{
            filter_similar_cards, filter_similar_cards_refs, filter_similar_cards_with_facets,
            match_archetype_options_in_context, PoolCapabilities,
        };
        use ygo_psct_core::query::{CardCategoryFilter, CardSearchFilter, CorpusCategoryFilter};
        use ygo_psct_core::types::{Attribute, CardData, CardType, Race};

        let make_card = |id: u32,
                         name: &str,
                         card_type: CardType,
                         attribute: Attribute,
                         race: Race,
                         level: u32,
                         atk: i32,
                         def: i32,
                         setcode: u64| CardData {
            id,
            alias: 0,
            conditional_alias: None,
            name: name.to_string(),
            card_type,
            atk,
            def,
            level,
            race,
            attribute,
            setcode,
            desc: String::new(),
            art: None,
            release_date: 5000,
        };

        let cards = vec![
            make_card(
                1001,
                "Arcane Apprentice",
                CardType::MONSTER | CardType::NORMAL,
                Attribute::DARK,
                Race::SPELLCASTER,
                4,
                1600,
                1200,
                0x1111,
            ),
            make_card(
                1002,
                "Arcane Pendulum Sage",
                CardType::MONSTER | CardType::EFFECT | CardType::PENDULUM | CardType::TUNER,
                Attribute::LIGHT,
                Race::SPELLCASTER,
                7 | (8 << 24) | (8 << 16),
                2500,
                2100,
                0x1111,
            ),
            make_card(
                1003,
                "Arcane Link Warden",
                CardType::MONSTER | CardType::EFFECT | CardType::LINK,
                Attribute::DARK,
                Race::CYBERSE,
                2,
                1800,
                5,
                0x1111,
            ),
            make_card(
                1004,
                "Chrono Xyz Sovereign",
                CardType::MONSTER | CardType::EFFECT | CardType::XYZ,
                Attribute::WATER,
                Race::MACHINE,
                4,
                2200,
                1800,
                0x2222,
            ),
            make_card(
                1005,
                "Arcane Tome",
                CardType::SPELL,
                Attribute::empty(),
                Race::empty(),
                0,
                0,
                0,
                0x1111,
            ),
            make_card(
                1006,
                "Arcane Ritual Rite",
                CardType::SPELL | CardType::RITUAL,
                Attribute::empty(),
                Race::empty(),
                0,
                0,
                0,
                0x1111,
            ),
            make_card(
                1007,
                "Chrono Quick Surge",
                CardType::SPELL | CardType::QUICKPLAY,
                Attribute::empty(),
                Race::empty(),
                0,
                0,
                0,
                0x2222,
            ),
            make_card(
                1008,
                "Chrono Ambush",
                CardType::TRAP,
                Attribute::empty(),
                Race::empty(),
                0,
                0,
                0,
                0x2222,
            ),
            make_card(
                1009,
                "Chrono Counter Barrier",
                CardType::TRAP | CardType::COUNTER,
                Attribute::empty(),
                Race::empty(),
                0,
                0,
                0,
                0x2222,
            ),
            // Token must be excluded from corpus capabilities
            make_card(
                1010,
                "Arcane Token",
                CardType::MONSTER | CardType::TOKEN,
                Attribute::FIRE,
                Race::PYRO,
                1,
                0,
                0,
                0,
            ),
        ];

        let archetypes = vec![
            ArchetypeEntry {
                setcode: 0x1111,
                name: "Arcane".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x2222,
                name: "Chrono".to_string(),
            },
            ArchetypeEntry {
                setcode: 0x3333,
                name: "Sub-Arcane Guard".to_string(),
            },
        ];
        let index = CardIndex::from_cards_and_archetypes(cards, archetypes);
        let all_summaries: Vec<CardSummary> = index
            .cards()
            .iter()
            .filter(|c| !c.card_type.contains(CardType::TOKEN))
            .map(CardSummary::from)
            .collect();

        // 1. `PoolCapabilities::corpus_capabilities_for_category`
        let all_caps =
            PoolCapabilities::corpus_capabilities_for_category(&index, CorpusCategoryFilter::All);
        assert!(all_caps.has_monsters && all_caps.has_spells && all_caps.has_traps);
        assert!(all_caps.has_main_deck_monsters && all_caps.has_extra_deck);
        assert!(all_caps.has_pendulum && all_caps.has_link_monster && all_caps.has_xyz_monster);
        assert!(
            !all_caps.attribute_mask.contains(Attribute::FIRE)
                && !all_caps.race_mask.contains(Race::PYRO),
            "Tokens must be excluded from corpus capabilities"
        );
        assert!(all_caps.supports_spell_subtype(CardCategoryFilter::NormalSpell));
        assert!(all_caps.supports_spell_subtype(CardCategoryFilter::RitualSpell));
        assert!(all_caps.supports_spell_subtype(CardCategoryFilter::QuickPlaySpell));
        assert!(!all_caps.supports_spell_subtype(CardCategoryFilter::FieldSpell));
        assert!(all_caps.supports_trap_subtype(CardCategoryFilter::NormalTrap));
        assert!(all_caps.supports_trap_subtype(CardCategoryFilter::CounterTrap));
        assert!(!all_caps.supports_trap_subtype(CardCategoryFilter::ContinuousTrap));

        let md_caps = PoolCapabilities::corpus_capabilities_for_category(
            &index,
            CorpusCategoryFilter::MainDeckMonster,
        );
        assert!(
            !md_caps
                .frame_mask
                .intersects(CardType::LINK | CardType::XYZ),
            "MainDeckMonster capabilities must exclude Extra Deck frames"
        );
        assert!(md_caps.has_level_monster && !md_caps.has_xyz_monster && !md_caps.has_link_monster);
        let md_filter = CardSearchFilter {
            category: CorpusCategoryFilter::MainDeckMonster,
            ..Default::default()
        };
        assert_eq!(
            md_caps.effective_level_rank_link_bounds(&md_filter),
            (1, 12)
        );
        assert_eq!(
            md_caps.effective_level_rank_link_label(&md_filter),
            "Level:"
        );

        let ed_caps = PoolCapabilities::corpus_capabilities_for_category(
            &index,
            CorpusCategoryFilter::ExtraDeck,
        );
        assert!(
            ed_caps.frame_mask.contains(CardType::LINK)
                && ed_caps.frame_mask.contains(CardType::XYZ)
                && !ed_caps.frame_mask.contains(CardType::NORMAL)
        );

        // 2. `PoolCapabilities::for_filter_context`
        // Link-only pool: hides DEF, scopes bounds to (1, 6), marks tautological LINK/EFFECT frames
        let link_only_pool: Vec<CardSummary> = all_summaries
            .iter()
            .filter(|c| c.id == 1003)
            .cloned()
            .collect();
        let link_caps = PoolCapabilities::for_filter_context(
            Some(&index),
            Some(&link_only_pool),
            &CardSearchFilter::default(),
            PoolCapabilities::all(),
        );
        assert!(link_caps.is_monster_only_pool());
        assert!(!link_caps.has_non_link_monster);
        assert!(link_caps.has_link_monster && !link_caps.has_level_monster);
        assert_eq!(
            link_caps.effective_level_rank_link_bounds(&CardSearchFilter::default()),
            (1, 6)
        );
        assert_eq!(
            link_caps.effective_level_rank_link_label(&CardSearchFilter::default()),
            "Link:"
        );
        assert!(
            link_caps.visible_frame_mask().is_empty(),
            "Universal LINK/EFFECT frames in a single-Link pool must be tautological"
        );

        // Archetype-scoped context: "Arcane" has Monsters + Spells, zero Traps
        let mut arcane_filter = CardSearchFilter::default();
        arcane_filter.add_archetype("Arcane");
        arcane_filter.category = CorpusCategoryFilter::Trap;
        let arcane_caps = PoolCapabilities::for_filter_context(
            Some(&index),
            None,
            &arcane_filter,
            PoolCapabilities::all(),
        );
        assert!(arcane_caps.has_monsters && arcane_caps.has_spells && !arcane_caps.has_traps);
        assert!(
            !arcane_caps.attribute_mask.contains(Attribute::WATER),
            "Arcane archetype context must not include Chrono-only WATER attribute"
        );

        // 3. `PoolCapabilities::sanitize_filter`
        // Incompatible category, out-of-range Link rating, DEF, Scale, and Trap subtype are stripped cleanly
        let mut dirty_link_filter = CardSearchFilter {
            category: CorpusCategoryFilter::Trap,
            card_type_mask: CardType::XYZ | CardType::TUNER,
            attribute_mask: Attribute::WATER | Attribute::DARK,
            scale: Some(4),
            min_def: Some(1000),
            level_rank_link: Some(8),
            sub_categories: vec![CardCategoryFilter::CounterTrap],
            ..Default::default()
        };
        link_caps.sanitize_filter(&mut dirty_link_filter, Some(&index), Some(&link_only_pool));
        assert_eq!(dirty_link_filter.category, CorpusCategoryFilter::All);
        assert!(dirty_link_filter.sub_categories.is_empty());
        assert_eq!(dirty_link_filter.attribute_mask, Attribute::DARK);
        assert!(dirty_link_filter.card_type_mask.is_empty());
        assert_eq!(dirty_link_filter.scale, None);
        assert_eq!(dirty_link_filter.min_def, None);
        assert_eq!(dirty_link_filter.level_rank_link, None);

        // Dead combination on Arcane (DARK + Level 7 has 0 Arcane cards since Apprentice is DARK Lv4 and Sage is LIGHT Lv7)
        let mut dead_arcane = CardSearchFilter {
            attribute_mask: Attribute::DARK,
            level_rank_link: Some(7),
            ..Default::default()
        };
        dead_arcane.add_archetype("Arcane");
        arcane_caps.sanitize_filter(&mut dead_arcane, Some(&index), None);
        assert!(
            !dead_arcane.has_monster_facets(),
            "Dead monster facet combination yielding 0 cards must be reset by sanitize_filter"
        );
        let (post_sanitize_cnt, _) = index.filter_cards("", &dead_arcane, 10);
        assert!(
            post_sanitize_cnt > 0,
            "Sanitized filter must never leave the user stranded on 0 cards"
        );

        // 4. `match_archetype_options_in_context`
        // Trap-scoped corpus query excludes "Arcane" (0 Traps) and keeps "Chrono" (2 Traps)
        let mut trap_only_filter = CardSearchFilter::default();
        trap_only_filter.sanitize_for_category(CorpusCategoryFilter::Trap);
        let (trap_arch_total, trap_arch_opts) =
            match_archetype_options_in_context(&index, None, "", &trap_only_filter, 10);
        assert_eq!(trap_arch_total, 1);
        assert_eq!(trap_arch_opts, vec![("Chrono", 2)]);

        // Pool-scoped context with Spell/Trap pool counts only Arcane Spells (2) and Chrono Spells/Traps (3)
        let st_pool: Vec<CardSummary> = all_summaries
            .iter()
            .filter(|c| !CardType::from_bits_truncate(c.card_type_bits).is_monster())
            .cloned()
            .collect();
        let (st_arch_total, st_arch_opts) = match_archetype_options_in_context(
            &index,
            Some(&st_pool),
            "arc",
            &CardSearchFilter::default(),
            10,
        );
        assert_eq!(st_arch_total, 1);
        assert_eq!(st_arch_opts, vec![("Arcane", 2)]);

        // Already-selected archetype is excluded from candidate list
        let (excl_total, excl_opts) =
            match_archetype_options_in_context(&index, Some(&st_pool), "arc", &arcane_filter, 10);
        assert_eq!(excl_total, 0);
        assert!(excl_opts.is_empty());

        // Custom unindexed card (`id == 0`) uses raw name/setcode fallback path
        let custom_pool = vec![CardSummary {
            id: 0,
            name: "Custom Arcane Bolt".to_string(),
            card_type_bits: CardType::SPELL.bits(),
            attribute_bits: 0,
            race_bits: 0,
            level: 0,
            scale: None,
            atk: 0,
            def: 0,
            setcode: 0x1111,
            art: None,
            release_date: 0,
        }];
        let (custom_total, custom_opts) = match_archetype_options_in_context(
            &index,
            Some(&custom_pool),
            "arcane",
            &CardSearchFilter::default(),
            10,
        );
        assert_eq!(custom_total, 1);
        assert_eq!(custom_opts, vec![("Arcane", 1)]);

        // 5. `filter_similar_cards`, `filter_similar_cards_refs`, and `filter_similar_cards_with_facets`
        // 5a. Fuzzy matching & ranking
        let fuzzy_hits = filter_similar_cards(&all_summaries, "arcane tome");
        assert!(!fuzzy_hits.is_empty());
        assert_eq!(fuzzy_hits[0].id, 1005);

        // 5b. Spell/Trap-only pool translates CardType::NORMAL -> [NormalSpell, NormalTrap]
        let normal_bit_filter = CardSearchFilter {
            card_type_mask: CardType::NORMAL,
            ..Default::default()
        };
        let st_normal =
            filter_similar_cards_with_facets(&st_pool, "", &normal_bit_filter, Some(&index));
        let st_normal_ids: Vec<u32> = st_normal.iter().map(|c| c.id).collect();
        assert_eq!(st_normal_ids.len(), 2);
        assert!(
            st_normal_ids.contains(&1005) && st_normal_ids.contains(&1008),
            "Spell/Trap-only pool must translate CardType::NORMAL to NormalSpell & NormalTrap, got {st_normal_ids:?}"
        );

        // 5c. Spell/Trap-only pool translates CardType::RITUAL -> [RitualSpell]
        let ritual_bit_filter = CardSearchFilter {
            card_type_mask: CardType::RITUAL,
            ..Default::default()
        };
        let st_ritual = filter_similar_cards_refs(&st_pool, "", &ritual_bit_filter, Some(&index));
        assert_eq!(
            st_ritual.iter().map(|c| c.id).collect::<Vec<_>>(),
            vec![1006],
            "Spell/Trap-only pool must translate CardType::RITUAL to RitualSpell"
        );

        // 5d. Strict monster-only stat blocks Spell/Trap bitflag translation
        let normal_with_atk = CardSearchFilter {
            card_type_mask: CardType::NORMAL,
            min_atk: Some(1000),
            ..Default::default()
        };
        assert!(
            filter_similar_cards_with_facets(&st_pool, "", &normal_with_atk, Some(&index))
                .is_empty(),
            "Strict monster-only stat must prevent Spell/Trap bitflag translation"
        );

        // 5e. Mixed pool keeps CardType::NORMAL strictly on Normal Monsters
        let mixed_normal =
            filter_similar_cards_with_facets(&all_summaries, "", &normal_bit_filter, Some(&index));
        assert_eq!(
            mixed_normal.iter().map(|c| c.id).collect::<Vec<_>>(),
            vec![1001],
            "Mixed monster + Spell/Trap pool must match only Normal Monsters for CardType::NORMAL"
        );
    }
}
