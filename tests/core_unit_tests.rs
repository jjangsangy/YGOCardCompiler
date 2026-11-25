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

    #[test]
    fn snapshot_version_is_consistent_across_rust_ts_binary_and_build_artifacts() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");

        // 1. TypeScript `EXPECTED_INDEX_SNAPSHOT_VERSION` and `INDEX_CACHE_KEY` must match Rust's
        //    `CARD_INDEX_SNAPSHOT_VERSION`.
        let idb_ts_path = root.join("web/src/index-idb-cache.ts");
        let idb_ts =
            std::fs::read_to_string(&idb_ts_path).expect("read web/src/index-idb-cache.ts");
        let ts_version: u32 = idb_ts
            .lines()
            .find_map(|line| {
                let trimmed = line.trim();
                let rhs = trimmed.strip_prefix("export const EXPECTED_INDEX_SNAPSHOT_VERSION =")?;
                rhs.trim().trim_end_matches(';').parse::<u32>().ok()
            })
            .expect("parse EXPECTED_INDEX_SNAPSHOT_VERSION from web/src/index-idb-cache.ts");
        assert_eq!(
            ts_version, CARD_INDEX_SNAPSHOT_VERSION,
            "web/src/index-idb-cache.ts EXPECTED_INDEX_SNAPSHOT_VERSION ({ts_version}) must match Rust CARD_INDEX_SNAPSHOT_VERSION ({CARD_INDEX_SNAPSHOT_VERSION})"
        );

        let cache_key_version: u32 = idb_ts
            .lines()
            .find_map(|line| {
                let trimmed = line.trim();
                let rhs = trimmed.strip_prefix("const INDEX_CACHE_KEY =")?;
                let quoted = rhs.trim().trim_end_matches(';').trim_matches('"');
                let (_, suffix) = quoted.rsplit_once("-v")?;
                suffix.parse::<u32>().ok()
            })
            .expect(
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

        // 5. If `web/dist/assets/*.wasm` exists, verify it returns `CARD_INDEX_SNAPSHOT_VERSION`
        //    and stays byte-identical to `web/src/pkg/ygo_psct_wasm_bg.wasm`.
        let dist_assets_dir = root.join("web/dist/assets");
        if dist_assets_dir.is_dir() {
            let mut dist_wasm_paths: Vec<std::path::PathBuf> = std::fs::read_dir(&dist_assets_dir)
                .expect("read web/dist/assets")
                .filter_map(|entry| {
                    let path = entry.ok()?.path();
                    (path.extension().and_then(|e| e.to_str()) == Some("wasm")).then_some(path)
                })
                .collect();
            dist_wasm_paths.sort();
            if dist_bin_path.exists() {
                assert!(
                    !dist_wasm_paths.is_empty(),
                    "web/dist/data/cards-index.bin exists but web/dist/assets contains no .wasm binary — run `cd web && bun run build`"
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
                    assert_eq!(
                        dist_wasm_bytes, *pkg_bytes,
                        "Stale {} differs from web/src/pkg/ygo_psct_wasm_bg.wasm — run `cd web && bun run build`",
                        dist_wasm_path.display()
                    );
                }
            }
        }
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
        use ygo_psct_core::fuzzy::PreparedQuery;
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

        // Key live-corpus top-1 expectations under default Popularity Desc
        let expected_top1 = [
            ("Rainbow", "Rainbow Bridge Bifrost"),
            ("Ash", "Ash Blossom & Joyous Spring"),
            ("Pot", "Pot of Prosperity"),
            ("Mulcharmy", "Mulcharmy Fuwalos"),
            ("Dominus", "Dominus Impulse"),
            ("Dark Magician", "Dark Magician"),
            ("sp", "S:P Little Knight"),
            ("dmg", "Dark Magician Girl"),
            ("barone de fluer", "Baronne de Fleur"),
        ];
        for &(query, expected_name) in &expected_top1 {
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

        // "Rainbow Bridge" -> #1 Rainbow Bridge (ExactName), #2 Rainbow Bridge Bifrost (ExactTokens)
        let (_, rb) = idx.filter_cards("Rainbow Bridge", &default_filter, 5);
        assert_eq!(rb[0].name, "Rainbow Bridge");
        assert_eq!(rb[1].name, "Rainbow Bridge Bifrost");

        // Spell-scoped "Rainbow" also ranks Rainbow Bridge Bifrost #1
        let spell_filter = CardSearchFilter {
            category: CorpusCategoryFilter::Spell,
            ..Default::default()
        };
        let (_, rb_spell) = idx.filter_cards("Rainbow", &spell_filter, 5);
        assert_eq!(rb_spell[0].name, "Rainbow Bridge Bifrost");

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
