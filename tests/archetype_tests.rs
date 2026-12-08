use std::collections::HashSet;
use ygo_psct_core::archetype::*;
use ygo_psct_core::db::CardIndex;
use ygo_psct_core::types::{Attribute, CardData, CardType, Race};

#[test]
fn unpacks_64_bit_setcode_and_matches_base_and_sub_archetypes() {
    // Number C39: Utopia Ray (`0xcf107f5048`):
    // Slot 0: `0x5048` (Number C39 -> base `0x048` Number, sub `0x5000` = `0x1000` Number C | `0x4000`)
    // Slot 1: `0x107f` (Utopia -> base `0x07f` Utopic, sub `0x1000`)
    // Slot 2: `0x00cf` (Chaos -> base `0x0cf`, sub `0x0000`)
    let raw = 0x0000_00cf_107f_5048u64;
    let (slots, len) = unpack_setcodes(raw);
    assert_eq!(len, 3);
    assert_eq!(&slots[..len], &[0x5048, 0x107f, 0x00cf]);

    // Base archetype matches sub-archetype (`0x0048` Number matches `0x5048`, `0x007f` Utopic matches `0x107f`)
    assert!(packed_setcode_matches(raw, 0x0048));
    assert!(packed_setcode_matches(raw, 0x1048));
    assert!(packed_setcode_matches(raw, 0x5048));
    assert!(packed_setcode_matches(raw, 0x007f));
    assert!(packed_setcode_matches(raw, 0x107f));
    assert!(packed_setcode_matches(raw, 0x00cf));

    // Sibling sub-archetypes (`0x207f` Utopic Future, `0x2048` Number S) must NOT match
    assert!(!packed_setcode_matches(raw, 0x207f));
    assert!(!packed_setcode_matches(raw, 0x2048));
    assert!(has_conflicting_sibling_subcode(raw, 0x207f));
    assert!(!has_conflicting_sibling_subcode(raw, 0x107f));
    assert!(!has_conflicting_sibling_subcode(raw, 0x007f));

    // Dark Magician Girl (`0x30a2` = `0x10a2` Dark Magician | `0x20a2` Magician Girl)
    let dmg_sc = 0x30a2u64;
    assert!(packed_setcode_matches(dmg_sc, 0x00a2));
    assert!(packed_setcode_matches(dmg_sc, 0x10a2));
    assert!(packed_setcode_matches(dmg_sc, 0x20a2));
    assert!(packed_setcode_matches(dmg_sc, 0x30a2));
    // Dark Magician (`0x10a2`) matches `0x10a2`, but has conflicting subcode for `0x20a2` / `0x30a2`
    assert!(packed_setcode_matches(0x10a2, 0x10a2));
    assert!(!packed_setcode_matches(0x10a2, 0x20a2));
    assert!(!packed_setcode_matches(0x10a2, 0x30a2));
    assert!(has_conflicting_sibling_subcode(0x10a2, 0x30a2));
}

#[test]
fn word_bounded_matching_prevents_embedded_word_false_positives() {
    assert!(contains_word_bounded_ignore_ascii_case(
        "Dark Magician of Chaos",
        "Dark Magician"
    ));
    assert!(contains_word_bounded_ignore_ascii_case(
        "Skilled Dark Magician",
        "Dark Magician"
    ));
    assert!(!contains_word_bounded_ignore_ascii_case(
        "Aqua Chorus",
        "Horus"
    ));
    assert!(!contains_word_bounded_ignore_ascii_case(
        "Skyscraper",
        "Scrap"
    ));
    assert!(contains_word_bounded_ignore_ascii_case(
        "Scrap Dragon",
        "Scrap"
    ));
}

#[test]
fn layered_strings_conf_overrides_and_splits_pipe_aliases() {
    let base = "!setname 0x46 Polymerization|Fusion\n!setname 0x1066 Symphonic Warrior\n";
    let delta = "!setname 0x1066 Magnet\n!setname 0x6066 Symphonic Warrior\n";
    let entries = parse_strings_conf_layered(base, Some(delta));
    assert!(entries.contains(&ArchetypeEntry {
        setcode: 0x0046,
        name: "Polymerization".to_string()
    }));
    assert!(entries.contains(&ArchetypeEntry {
        setcode: 0x0046,
        name: "Fusion".to_string()
    }));
    assert!(entries.contains(&ArchetypeEntry {
        setcode: 0x1066,
        name: "Magnet".to_string()
    }));
    assert!(entries.contains(&ArchetypeEntry {
        setcode: 0x6066,
        name: "Symphonic Warrior".to_string()
    }));
    assert!(!entries
        .iter()
        .any(|e| e.setcode == 0x1066 && e.name == "Symphonic Warrior"));
}

#[test]
fn discovers_shining_sarcophagus_and_dark_magician_support_membership() {
    let cards = vec![
            CardData {
                id: 46986414,
                alias: 0,
                conditional_alias: None,
                name: "Dark Magician".to_string(),
                card_type: CardType::MONSTER | CardType::NORMAL,
                atk: 2500,
                def: 2100,
                level: 7,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0x10a2,
                desc: "The ultimate wizard in terms of attack and defense.".to_string(),
                art: None,
                release_date: 0,
            },
            CardData {
                id: 7084129,
                alias: 0,
                conditional_alias: None,
                name: "Magician's Rod".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 1600,
                def: 100,
                level: 3,
                race: Race::SPELLCASTER,
                attribute: Attribute::DARK,
                setcode: 0,
                desc: "When this card is Normal Summoned: You can add 1 Spell/Trap from your Deck to your hand, that mentions \"Dark Magician\".".to_string(),
                art: None,
                release_date: 0,
            },
            CardData {
                id: 1784686,
                alias: 0,
                conditional_alias: None,
                name: "The Eye of Timaeus".to_string(),
                card_type: CardType::SPELL,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0xa1,
                desc: "Target 1 \"Dark Magician\" monster you control; Fusion Summon 1 Fusion Monster from your Extra Deck that lists that monster on the field as Fusion Material.".to_string(),
                art: None,
                release_date: 0,
            },
            CardData {
                id: 79791878,
                alias: 0,
                conditional_alias: None,
                name: "Shining Sarcophagus".to_string(),
                card_type: CardType::SPELL | CardType::CONTINUOUS,
                atk: 0,
                def: 0,
                level: 0,
                race: Race::empty(),
                attribute: Attribute::empty(),
                setcode: 0,
                desc: "During your Main Phase: You can add 1 card that mentions \"Shining Sarcophagus\" from your Deck to your hand, except \"Shining Sarcophagus\".".to_string(),
                art: None,
                release_date: 0,
            },
            CardData {
                id: 92110878,
                alias: 0,
                conditional_alias: None,
                name: "Gadget Trio".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 1300,
                def: 1100,
                level: 4,
                race: Race::MACHINE,
                attribute: Attribute::EARTH,
                setcode: 0x51,
                desc: "If this card is Normal or Special Summoned: You can add 1 \"Shining Sarcophagus\" or 1 Spell/Trap that mentions it from your Deck to your hand.".to_string(),
                art: None,
                release_date: 0,
            },
            CardData {
                id: 2333466,
                alias: 0,
                conditional_alias: None,
                name: "Gandora-G the Dragon of Destruction".to_string(),
                card_type: CardType::MONSTER | CardType::EFFECT,
                atk: 0,
                def: 0,
                level: 8,
                race: Race::DRAGON,
                attribute: Attribute::DARK,
                setcode: 0xf5,
                desc: "If you control \"Shining Sarcophagus\": You can Special Summon this card from your hand. You can pay half your LP; Special Summon 1 Level 7 or lower monster that mentions \"Shining Sarcophagus\" from your Deck.".to_string(),
                art: None,
                release_date: 0,
            },
        ];
    let archetypes = vec![ArchetypeEntry {
        setcode: 0x10a2,
        name: "Dark Magician".to_string(),
    }];

    let index = CardIndex::from_cards_and_archetypes(cards, archetypes);

    // 1. "Dark Magician" filter includes Dark Magician (0x10a2), Magician's Rod (mentions DM), and The Eye of Timaeus (quotes "Dark Magician" monster)
    let (dm_cnt, dm_cards) = index.search_cards_by_name("", Some("Dark Magician"), 50);
    assert_eq!(dm_cnt, 3);
    let dm_ids: Vec<u32> = dm_cards.iter().map(|c| c.id).collect();
    assert!(dm_ids.contains(&46986414));
    assert!(dm_ids.contains(&7084129));
    assert!(dm_ids.contains(&1784686));

    // 2. "Shining Sarcophagus" is automatically discovered from PSCT and matches all 3 Shining Sarcophagus cards, even via prefix "shining sarc"
    assert!(index
        .archetype_registry()
        .get_by_name("Shining Sarcophagus")
        .is_some());
    let (ss_cnt, ss_cards) = index.search_cards_by_name("", Some("shining sarc"), 50);
    assert_eq!(ss_cnt, 3);
    let ss_ids: Vec<u32> = ss_cards.iter().map(|c| c.id).collect();
    assert!(ss_ids.contains(&79791878));
    assert!(ss_ids.contains(&92110878));
    assert!(ss_ids.contains(&2333466));
}

#[test]
fn full_corpus_ground_truth_archetype_discovery_and_membership() {
    let index = CardIndex::try_cached_full_corpus_index()
        .expect("web/public/data/cards-index.bin must exist");

    std::thread::scope(|s| {
        s.spawn(|| verify_full_corpus_ground_truth_archetype_discovery(index));
        s.spawn(|| verify_full_corpus_archetypes_for_card_hierarchy(index));
        s.spawn(|| super::verify_compositional_and_disjunctive_query_invariants(index));
        s.spawn(|| {
            super::core_unit_tests::fuzzy_tests::verify_torture_queries_against_full_14k_corpus(
                index,
            )
        });
        s.spawn(|| {
            super::visual_similarity::verify_stratified_random_sample_across_14000_card_corpus(
                index,
            )
        });
        s.spawn(|| {
            super::core_unit_tests::verify_representative_deck_zone_and_non_archetype_cards(index)
        });
    });
}

fn verify_full_corpus_ground_truth_archetype_discovery(index: &CardIndex) {
    use ygo_psct_core::query::{CardQuery, CardSearchFilter};

    // 1. Dark Magician (`0x10a2` + English name members + PSCT support mentioning Dark Magician / Dark Magician Girl)
    let dm_cards = index.cards_in_archetype("Dark Magician");
    assert!(
        dm_cards.len() >= 65,
        "Expected >= 65 Dark Magician cards (12 setcode + name + PSCT support), got {}",
        dm_cards.len()
    );
    let dm_names: HashSet<&str> = dm_cards.iter().map(|c| c.name.as_str()).collect();
    for expected in [
        "Dark Magician",
        "Dark Magician Girl",
        "Dark Magician the Magician of Black Magic",
        "Dark Magician of Chaos",
        "Skilled Dark Magician",
        "Toon Dark Magician",
        "The Eye of Timaeus",
        "Soul Servant",
        "Magicians' Souls",
        "Magician's Rod",
        "Eternal Soul",
        "Dark Magical Circle",
        "Illusion of Chaos",
        "Timaeus the United Dragon",
        "Secrets of Dark Magic",
        "Dark Magic Attack",
        "Thousand Knives",
        "Red-Eyes Dark Dragoon",
        "Master of Chaos",
        "Palladium Oracle Mahad",
        "Dark Magician the Dragon Knight",
        "Dark Magician the Knight of Dragon Magic",
    ] {
        assert!(
            dm_names.contains(expected),
            "Dark Magician archetype filter missing ground-truth card '{expected}'"
        );
    }
    let (dm_filter_cnt, _) = index.filter_cards(
        "",
        &CardSearchFilter {
            archetype: Some("Dark Magician".to_string()),
            ..Default::default()
        },
        200,
    );
    assert_eq!(dm_filter_cnt, dm_cards.len());

    // Mechanical `CardQuery::Archetype` for `0x10a2` strictly returns OCG `0x10a2` cards (subset of full support discovery)
    let mech_dm = index.evaluate_query(&CardQuery::Archetype {
        name: "Dark Magician".to_string(),
        setcode: Some(0x10a2),
    });
    assert!(
        mech_dm.len() >= 12 && mech_dm.len() < dm_cards.len(),
        "Expected >= 12 mechanical 0x10a2 Dark Magician cards (and strictly fewer than full {} discovery cards), got {}",
        dm_cards.len(),
        mech_dm.len()
    );
    assert!(
        mech_dm.iter().any(|c| c.name == "Dark Magician"),
        "Mechanical 0x10a2 query must include Dark Magician"
    );

    // 2. Shining Sarcophagus (`79791878`) — PSCT central-card series discovery + prefix ("shining sarc") & substring ("sarcophagus") matching
    let ss_exact = index.cards_in_archetype("Shining Sarcophagus");
    let ss_prefix = index.cards_in_archetype("shining sarc");
    let kings_sarc = index.cards_in_archetype("King's Sarcophagus");
    let both_sarc = index.cards_in_archetype("sarcophagus");
    assert!(
        ss_exact.len() >= 14,
        "Expected >= 14 Shining Sarcophagus cards, got {}",
        ss_exact.len()
    );
    assert_eq!(
        ss_prefix.len(),
        ss_exact.len(),
        "Prefix 'shining sarc' must match exact 'Shining Sarcophagus' count"
    );
    assert!(
        kings_sarc.len() >= 7,
        "Expected >= 7 King's Sarcophagus cards, got {}",
        kings_sarc.len()
    );
    let sarc_union_ids: HashSet<u32> = ss_exact
        .iter()
        .chain(kings_sarc.iter())
        .map(|c| c.id)
        .collect();
    let both_sarc_ids: HashSet<u32> = both_sarc.iter().map(|c| c.id).collect();
    assert!(
        both_sarc.len() >= sarc_union_ids.len() && sarc_union_ids.is_subset(&both_sarc_ids),
        "Substring 'sarcophagus' ({}) must include all {} unique Shining + King's Sarcophagus cards",
        both_sarc.len(),
        sarc_union_ids.len()
    );
    let ss_names: HashSet<&str> = ss_exact.iter().map(|c| c.name.as_str()).collect();
    for expected in [
        "Shining Sarcophagus",
        "Gandora-G the Dragon of Destruction",
        "Silent Magician Zero",
        "Silent Swordsman Zero",
        "Gadget Trio",
        "Dark Magician Girl the Magician's Apprentice",
        "Dark Magician the Magician of Black Magic",
        "Moremarshmallon",
        "Archfiend's Advent",
        "Turn Silence",
        "Ties That Bind",
        "Future Silence",
        "Dark Magic Mirror Force",
        "Stronghold the Hidden Fortress",
    ] {
        assert!(
            ss_names.contains(expected),
            "Shining Sarcophagus archetype missing ground-truth card '{expected}'"
        );
    }

    // 3. Key Meta & Classic Archetypes and Central-Card Series Ground-Truth Counts
    for (arch_query, min_expected, required_cards) in [
        (
            "Blue-Eyes",
            55usize,
            &[
                "Blue-Eyes White Dragon",
                "Blue-Eyes Alternative White Dragon",
                "Blue-Eyes Jet Dragon",
                "Blue-Eyes Chaos MAX Dragon",
                "Bingo Machine, Go!!!",
                "Sage with Eyes of Blue",
                "True Light",
                "The White Stone of Ancients",
                "Ultimate Fusion",
                "Wishes for Eyes of Blue",
                "Maiden of White",
            ][..],
        ),
        (
            "HERO",
            250,
            &[
                "Elemental HERO Neos",
                "Elemental HERO Stratos",
                "Destiny HERO - Plasma",
                "Evil HERO Malicious Bane",
                "Vision HERO Faris",
                "Masked HERO Dark Law",
                "Xtra HERO Cross Crusader",
                "A Hero Lives",
            ][..],
        ),
        (
            "Elemental HERO",
            115,
            &[
                "Elemental HERO Neos",
                "Elemental HERO Stratos",
                "Elemental HERO Shadow Mist",
                "Elemental HERO Flame Wingman",
            ][..],
        ),
        (
            "Branded",
            45,
            &[
                "Branded Fusion",
                "Branded Opening",
                "Branded in Red",
                "Mirrorjade the Iceblade Dragon",
                "Lubellion the Searing Dragon",
                "Albion the Branded Dragon",
                "Fallen of Albaz",
            ][..],
        ),
        (
            "Fallen of Albaz",
            45,
            &[
                "Fallen of Albaz",
                "Albion the Shrouded Dragon",
                "Guiding Quem, the Virtuous",
                "Incredible Ecclesia, the Virtuous",
                "Blazing Cartesia, the Virtuous",
                "Branded Fusion",
                "Mirrorjade the Iceblade Dragon",
            ][..],
        ),
        (
            "Snake-Eye",
            13,
            &[
                "Snake-Eye Ash",
                "Snake-Eye Oak",
                "Snake-Eyes Poplar",
                "Snake-Eyes Flamberge Dragon",
                "Original Sinful Spoils - Snake-Eye",
            ][..],
        ),
        (
            "Kashtira",
            15,
            &[
                "Kashtira Fenrir",
                "Kashtira Unicorn",
                "Kashtira Arise-Heart",
                "Pressured Planet Wraitsoth",
                "Kashtiratheosis",
            ][..],
        ),
        (
            "Tearlaments",
            16,
            &[
                "Tearlaments Kitkallos",
                "Tearlaments Reinoheart",
                "Tearlaments Kaleido-Heart",
                "Primeval Planet Perlereino",
            ][..],
        ),
        (
            "Labrynth",
            15,
            &[
                "Lady Labrynth of the Silver Castle",
                "Lovely Labrynth of the Silver Castle",
                "Big Welcome Labrynth",
                "Welcome Labrynth",
                "Arias the Labrynth Butler",
            ][..],
        ),
        (
            "Sky Striker",
            22,
            &[
                "Sky Striker Ace - Raye",
                "Sky Striker Ace - Roze",
                "Sky Striker Ace - Kagari",
                "Sky Striker Mobilize - Engage!",
                "Sky Striker Mecha - Widow Anchor",
            ][..],
        ),
        (
            "Adventurer",
            15,
            &[
                "Rite of Aramesir",
                "Water Enchantress of the Temple",
                "Wandering Gryphon Rider",
                "Fateful Adventure",
                "Dracoback, the Rideable Dragon",
            ][..],
        ),
        (
            "Visas Starfrost",
            25,
            &[
                "Visas Starfrost",
                "Visas Samsara",
                "Peaceful Planet Calarium",
                "Vicious Astraloud",
                "Visas Amritara",
                "Primitive Planet Reichphobia",
            ][..],
        ),
        (
            "Flame Swordsman",
            12,
            &[
                "Flame Swordsman",
                "Ultimate Flame Swordsman",
                "Fighting Flame Swordsman",
                "Fighting Flame Sword",
                "Flame Swordsrealm",
            ][..],
        ),
        (
            "Skull Servant",
            13,
            &[
                "Skull Servant",
                "King of the Skull Servants",
                "Wightbaking",
                "Wightprince",
                "Wightlord",
                "Tri-Wight",
            ][..],
        ),
        (
            "Wight",
            13,
            &[
                "Skull Servant",
                "King of the Skull Servants",
                "Wightbaking",
                "Wightprince",
                "Wightlord",
                "Tri-Wight",
            ][..],
        ),
        (
            "Sacred Beast",
            26,
            &[
                "Uria, Lord of Searing Flames",
                "Hamon, Lord of Striking Thunder",
                "Raviel, Lord of Phantasms",
                "Armityle the Chaos Phantasm",
                "Dark Beckoning Beast",
                "Chaos Summoning Beast",
                "Opening of the Spirit Gates",
                "Fallen Paradise",
                "Awakening of the Sacred Beasts",
            ][..],
        ),
        (
            "Gate Guardian",
            15,
            &[
                "Gate Guardian",
                "Gate Guardians Combined",
                "Sanga of the Thunder",
                "Kazejin",
                "Suijin",
                "Labyrinth Heavy Tank",
                "Shadow Ghoul of the Labyrinth",
            ][..],
        ),
        (
            "Chimera",
            12,
            &[
                "Chimera the Flying Mythical Beast",
                "Chimera Fusion",
                "Gazelle the King of Mythical Beasts",
                "Berfomet",
                "Phantom Beast Rock-Lizard",
                "Chimera the King of Phantom Beasts",
                "Cornfield Coatl",
                "Mirror Swordknight",
            ][..],
        ),
        (
            "Umi",
            24,
            &[
                "Umi",
                "A Legendary Ocean",
                "Ocean Dragon Lord - Kairyu-Shin",
                "Electric Jellyfish",
                "Sea Stealth Attack",
            ][..],
        ),
        (
            "Monarch",
            38,
            &[
                "Caius the Shadow Monarch",
                "Erebus the Underworld Monarch",
                "Ehther the Heavenly Monarch",
                "Pantheism of the Monarchs",
                "Domain of the True Monarchs",
                "The Monarchs Stormforth",
            ][..],
        ),
    ] {
        let matched = index.cards_in_archetype(arch_query);
        assert!(
            matched.len() >= min_expected,
            "Archetype '{arch_query}' expected >= {min_expected} cards, got {}",
            matched.len()
        );
        let names: HashSet<&str> = matched.iter().map(|c| c.name.as_str()).collect();
        for &req in required_cards {
            assert!(
                names.contains(req),
                "Archetype '{arch_query}' missing required card '{req}'"
            );
        }
    }

    // 4. Sub-archetype sibling isolation: Elemental HERO (`0x3008`) must not include Evil HERO (`0x6008`) or Destiny HERO (`0xc008`)
    let ehero_names: HashSet<&str> = index
        .cards_in_archetype("Elemental HERO")
        .into_iter()
        .map(|c| c.name.as_str())
        .collect();
    assert!(!ehero_names.contains("Destiny HERO - Plasma"));
    assert!(!ehero_names.contains("Evil HERO Malicious Bane"));

    // 5. 4-slot 64-bit `setcode` overflow recovery (`Utopic Onomatopoeia` & `Onomatokage`)
    for arch_name in ["Zubaba", "Gagaga", "Gogogo", "Dododo", "Utopic"] {
        let names: HashSet<&str> = index
            .cards_in_archetype(arch_name)
            .into_iter()
            .map(|c| c.name.as_str())
            .collect();
        assert!(
            names.contains("Utopic Onomatopoeia"),
            "Utopic Onomatopoeia must match '{arch_name}' despite 4-slot 64-bit setcode overflow"
        );
        if arch_name != "Utopic" {
            assert!(
                names.contains("Onomatokage"),
                "Onomatokage must match '{arch_name}' despite 4-slot 64-bit setcode overflow"
            );
        }
    }

    // 6. Unpopulated sub-setcodes in `strings.conf` (`Earthbound Servant`, `Armor Ninja`, `Blackwing Tamer`, `Melodious Songstress`, `Cubic Seed`)
    assert!(index.cards_in_archetype("Earthbound Servant").len() >= 5);
    assert!(index.cards_in_archetype("Armor Ninja").len() >= 5);
    assert!(!index.cards_in_archetype("Blackwing Tamer").is_empty());
    assert!(index.cards_in_archetype("Melodious Songstress").len() >= 3);
    assert!(index
        .cards_in_archetype("Cubic Seed")
        .iter()
        .any(|c| c.name == "Vijam the Cubic Seed"));

    // 7. Cross-archetype lore & alias isolation invariants
    for (arch_name, forbidden_cards) in [
        (
            "Bystial",
            &[
                "Gung-Ho! Springans!",
                "Springans Blast!",
                "Dogmatika Encounter",
                "Tri-Brigade Mercourier",
                "Nadir Servant",
                "Branded Fusion",
                "Branded Expulsion",
            ][..],
        ),
        (
            "Springans",
            &[
                "The Bystial Lubellion",
                "Dogmatika Encounter",
                "Tri-Brigade Mercourier",
            ][..],
        ),
        (
            "Mannadium",
            &[
                "Tearlaments Cryme",
                "Tearlaments Scream",
                "Scareclaw Defanging",
                "Scareclaw Decline",
            ][..],
        ),
        (
            "Scareclaw",
            &[
                "Tearlaments Cryme",
                "Tearlaments Scream",
                "Mannadium Breakheart",
            ][..],
        ),
        (
            "Magician",
            &[
                "Magician's Rod",
                "Dark Magic Attack",
                "Thousand Knives",
                "The Eye of Timaeus",
                "Eternal Soul",
            ][..],
        ),
        (
            "Chaos",
            &[
                "Magician's Rod",
                "Dark Magic Attack",
                "Thousand Knives",
                "The Eye of Timaeus",
                "Eternal Soul",
            ][..],
        ),
        (
            "Kairyu-Shin",
            &["The Legendary Fisherman", "Maiden of the Aqua"][..],
        ),
        (
            "Phantasm Spiral",
            &["The Legendary Fisherman", "Maiden of the Aqua"][..],
        ),
        (
            "Sea Stealth",
            &["The Legendary Fisherman", "Maiden of the Aqua"][..],
        ),
        ("Hyperion", &["Airknight Parshath"][..]),
        ("Parshath", &["Master Hyperion"][..]),
        (
            "Cyberdark",
            &[
                "Cyber End Dragon",
                "Cyber Network",
                "Cybernetic Revolution",
                "Evolution Burst",
                "Photon Generator Unit",
            ][..],
        ),
        (
            "Cyber",
            &[
                "Harpie Lady",
                "Harpie Lady 1",
                "Birdface",
                "Harpie Perfumer",
                "Harpie's Feather Rest",
                "Harpie's Pet Dragon",
                "Triangle Ecstasy Spark",
            ][..],
        ),
        ("Mythical Beast", &["Chimera the Flying Mythical Beast"][..]),
        (
            "White Knight",
            &[
                "White Knight of Dogmatika",
                "Morpheus, the Dream Mirror White Knight",
            ][..],
        ),
        ("Trap Hole", &["Chaos Trap Hole"][..]),
        (
            "Dark Lucius",
            &[
                "Assault Mode Activate",
                "Assault Beast",
                "Arcanite Magician/Assault Mode",
            ][..],
        ),
        (
            "Barian",
            &[
                "Battleguard King",
                "Battleguard Cadet",
                "Feast of the Wild LV5",
            ][..],
        ),
        (
            "Majestic",
            &[
                "Avendread Savior",
                "Revendread Slayer",
                "Vendread Scavenger",
            ][..],
        ),
        (
            "Chimera",
            &[
                "Ancient Gear Gadjiltron Chimera",
                "Cyberdark Chimera",
                "DZW - Chimera Clad",
                "Dinowrestler Chimera T Wrextle",
                "Frightfur Chimera",
                "Gimmick Puppet Chimera Doll",
                "Number 5: Doom Chimera Dragon",
                "Number C5: Chaos Chimera Dragon",
                "Salamangreat Violet Chimera",
                "Scrap Chimera",
                "Vendread Chimera",
                "Guardian Chimera",
                "Dark Chimera",
                "Little Chimera",
                "Duelittle Chimera",
                "Diplexer Chimera",
            ][..],
        ),
        ("Invocation", &["Magistus Invocation"][..]),
    ] {
        let names: HashSet<&str> = index
            .cards_in_archetype(arch_name)
            .into_iter()
            .map(|c| c.name.as_str())
            .collect();
        for &forbidden in forbidden_cards {
            assert!(
                !names.contains(forbidden),
                "Archetype '{arch_name}' must NOT be polluted by unrelated card '{forbidden}'"
            );
        }
    }

    // Exact-name `setcode == 0` collision guards (`Firewall` `94804055`, `Rebellion` `87567063`, `Teleport` `6795211`)
    assert!(!index
        .cards_in_archetype("Firewall")
        .iter()
        .any(|c| c.id == 94804055));
    assert!(!index
        .cards_in_archetype("Rebellion")
        .iter()
        .any(|c| c.id == 87567063));
    assert!(!index
        .cards_in_archetype("Teleport")
        .iter()
        .any(|c| c.id == 6795211));

    // OCG base/sub-setcode collision guards in `CardQuery::Archetype`
    let mech_dark_lucius = index.evaluate_query(&CardQuery::Archetype {
        name: "Dark Lucius".to_string(),
        setcode: Some(0x004f),
    });
    assert!(
        mech_dark_lucius.len() >= 3,
        "Expected >= 3 Dark Lucius cards, got {}",
        mech_dark_lucius.len()
    );
    assert!(
        mech_dark_lucius.iter().any(|c| c.name == "Dark Lucius LV4")
            && !mech_dark_lucius
                .iter()
                .any(|c| c.name.contains("/Assault Mode")),
        "Dark Lucius (0x004f) must include Dark Lucius cards without colliding with /Assault Mode"
    );
    let mech_barian = index.evaluate_query(&CardQuery::Archetype {
        name: "Barian".to_string(),
        setcode: Some(0x0178),
    });
    assert!(!mech_barian.iter().any(|c| c.name.contains("Battleguard")));
    let mech_majestic = index.evaluate_query(&CardQuery::Archetype {
        name: "Majestic".to_string(),
        setcode: Some(0x003f),
    });
    assert!(!mech_majestic.iter().any(|c| c.id == 91420202));

    // 7. Multi-archetype OR union filtering (`Dark Magician` OR `Shining Sarcophagus` with overlapping cards)
    let mut multi_dm_sarc = CardSearchFilter::default();
    assert!(!multi_dm_sarc.has_archetypes());
    assert_eq!(multi_dm_sarc.active_archetype_count(), 0);
    assert!(multi_dm_sarc.add_archetype("Dark Magician"));
    assert!(!multi_dm_sarc.add_archetype("dark magician")); // case-insensitive deduplication
    assert_eq!(multi_dm_sarc.active_archetype_count(), 1);
    let (dm_only_cnt, dm_only_cards) = index.filter_cards("", &multi_dm_sarc, usize::MAX);
    assert!(
        dm_only_cnt >= 67 && dm_only_cnt == dm_cards.len(),
        "Expected >= 67 Dark Magician filter cards matching cards_in_archetype ({}), got {}",
        dm_cards.len(),
        dm_only_cnt
    );

    assert!(multi_dm_sarc.add_archetype("Shining Sarcophagus"));
    assert_eq!(multi_dm_sarc.active_archetype_count(), 2);
    assert_eq!(multi_dm_sarc.active_facet_count(), 2);
    let (union_cnt, union_cards) = index.filter_cards("", &multi_dm_sarc, usize::MAX);
    let dm_id_set: HashSet<u32> = dm_only_cards.iter().map(|c| c.id).collect();
    let overlap_cnt = ss_exact
        .iter()
        .filter(|c| dm_id_set.contains(&c.id))
        .count();
    assert!(
        overlap_cnt >= 3,
        "Expected >= 3 overlapping Dark Magician / Shining Sarcophagus cards, got {overlap_cnt}"
    );
    assert_eq!(
        union_cnt,
        dm_only_cnt + ss_exact.len() - overlap_cnt,
        "Dark Magician ({dm_only_cnt}) OR Shining Sarcophagus ({}) with {overlap_cnt} overlapping cards must satisfy inclusion-exclusion",
        ss_exact.len()
    );
    assert!(
        union_cnt >= 78,
        "Expected >= 78 unique union cards, got {union_cnt}"
    );
    assert!(union_cards.iter().any(|c| c.name == "Dark Magician"));
    assert!(union_cards.iter().any(|c| c.name == "Shining Sarcophagus"));
    assert!(union_cards
        .iter()
        .any(|c| c.name == "Dark Magician the Magician of Black Magic"));

    // Removing `Dark Magician` leaves only `Shining Sarcophagus`
    assert!(multi_dm_sarc.remove_archetype("Dark Magician"));
    assert_eq!(multi_dm_sarc.active_archetype_count(), 1);
    let (sarc_only_cnt, _) = index.filter_cards("", &multi_dm_sarc, usize::MAX);
    assert_eq!(sarc_only_cnt, ss_exact.len());

    // Disjoint multi-archetype OR union (`Labrynth` + `Branded`)
    let (lab_cnt, _) = index.filter_cards(
        "",
        &CardSearchFilter {
            archetypes: vec!["Labrynth".to_string()],
            ..Default::default()
        },
        200,
    );
    let (branded_cnt, _) = index.filter_cards(
        "",
        &CardSearchFilter {
            archetypes: vec!["Branded".to_string()],
            ..Default::default()
        },
        200,
    );
    let (lab_branded_cnt, _) = index.filter_cards(
        "",
        &CardSearchFilter {
            archetypes: vec!["Labrynth".to_string(), "Branded".to_string()],
            ..Default::default()
        },
        400,
    );
    assert!(lab_cnt >= 14 && branded_cnt >= 45);
    assert_eq!(lab_branded_cnt, lab_cnt + branded_cnt);
}

#[test]
fn archetypes_for_card_resolves_single_multi_hierarchy_overflow_support_and_aliases() {
    let index = CardIndex::cached_corpus_index();
    let dm = index.get_card(46986414).expect("Dark Magician");
    let dm_archs: Vec<&str> = index
        .archetypes_for_card(dm)
        .into_iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(dm_archs, vec!["Dark Magician"]);

    let tdmg = index.get_card(90960358).expect("Toon Dark Magician Girl");
    let tdmg_archs: Vec<&str> = index
        .archetypes_for_card(tdmg)
        .into_iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(tdmg_archs[0], "Dark Magician Girl");
    assert!(tdmg_archs.contains(&"Dark Magician"));
    assert!(tdmg_archs.contains(&"Magician Girl"));
    assert!(tdmg_archs.contains(&"Toon"));

    let soul_servant = index.get_card(23020408).expect("Soul Servant");
    let ss_archs: Vec<&str> = index
        .archetypes_for_card(soul_servant)
        .into_iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(
        ss_archs,
        vec!["Dark Magician", "Dark Magician Girl", "Palladium"]
    );

    let twin_twisters = index.get_card(43898403).expect("Twin Twisters");
    assert!(index.archetypes_for_card(twin_twisters).is_empty());

    // Custom studio card (`id == 99999999`)
    let custom_cydra = CardData {
            id: 99999999,
            alias: 0,
            conditional_alias: None,
            name: "Cyber Dragon Sandbox".to_string(),
            card_type: CardType::MONSTER | CardType::EFFECT,
            atk: 2100,
            def: 1600,
            level: 5,
            race: Race::MACHINE,
            attribute: Attribute::LIGHT,
            setcode: 0,
            desc: "If only your opponent controls a monster, you can Special Summon this card (from your hand).".to_string(),
            art: None,
            release_date: 0,
        };
    let custom_archs: Vec<&str> = index
        .archetypes_for_card(&custom_cydra)
        .into_iter()
        .map(|a| a.name.as_str())
        .collect();
    assert_eq!(custom_archs, vec!["Cyber Dragon", "Cyber"]);
}

fn verify_full_corpus_archetypes_for_card_hierarchy(index: &CardIndex) {
    let arch_names = |card_name: &str| -> Vec<String> {
        let cid = index
            .lookup_card_id_by_name(card_name)
            .unwrap_or_else(|| panic!("missing card '{card_name}'"));
        let card = index.get_card(cid).expect("card by id");
        index
            .archetypes_for_card(card)
            .into_iter()
            .map(|a| a.name.clone())
            .collect()
    };

    // Single-archetype cards
    assert_eq!(arch_names("Dark Magician"), vec!["Dark Magician"]);
    assert_eq!(
        arch_names("Shining Sarcophagus"),
        vec!["Shining Sarcophagus"]
    );

    // Multi-slot 64-bit setcode cards
    let kt_archs = arch_names("Tearlaments Kashtira");
    assert!(kt_archs.contains(&"Kashtira".to_string()));
    assert!(kt_archs.contains(&"Tearlaments".to_string()));

    let tdmg_full = arch_names("Toon Dark Magician Girl");
    assert_eq!(
        tdmg_full,
        vec![
            "Dark Magician Girl",
            "Dark Magician",
            "Magician Girl",
            "Toon"
        ]
    );

    let poes = arch_names("Performapal Odd-Eyes Synchron");
    assert!(poes.contains(&"Performapal".to_string()));
    assert!(poes.contains(&"Odd-Eyes".to_string()));
    assert!(poes.contains(&"Synchron".to_string()));

    // Base + sub-archetype bitmask hierarchy (specific sub-archetype precedes parent base archetype)
    let stratos = arch_names("Elemental HERO Stratos");
    let ehero_pos = stratos
        .iter()
        .position(|n| n == "Elemental HERO")
        .expect("Elemental HERO present");
    let hero_pos = stratos
        .iter()
        .position(|n| n == "HERO")
        .expect("HERO present");
    assert!(
        ehero_pos < hero_pos,
        "Elemental HERO must precede HERO for Stratos, got {stratos:?}"
    );

    let cydra = arch_names("Cyber Dragon");
    let cydra_pos = cydra
        .iter()
        .position(|n| n == "Cyber Dragon")
        .expect("Cyber Dragon present");
    let cyber_pos = cydra
        .iter()
        .position(|n| n == "Cyber")
        .expect("Cyber present");
    assert!(
        cydra_pos < cyber_pos,
        "Cyber Dragon must precede Cyber, got {cydra:?}"
    );

    // 4-slot setcode overflow (`extra_mechanical_ids`)
    let onomat = arch_names("Utopic Onomatopoeia");
    for expected in ["Utopic", "Zubaba", "Gagaga", "Gogogo", "Dododo"] {
        assert!(
            onomat.iter().any(|n| n == expected),
            "Utopic Onomatopoeia missing '{expected}', got {onomat:?}"
        );
    }

    // PSCT central-card series & direct support
    let soul_serv_full = arch_names("Soul Servant");
    assert_eq!(
        soul_serv_full,
        vec!["Dark Magician", "Dark Magician Girl", "Palladium"]
    );

    let albaz = arch_names("Fallen of Albaz");
    assert_eq!(albaz[0], "Fallen of Albaz");
    assert!(albaz.contains(&"Branded".to_string()));

    // Pipe-separated alias deduplication (`0x0046` Polymerization|Fusion, `0x00f9` True Draco|True King)
    let poly = arch_names("Polymerization");
    assert!(poly.contains(&"Polymerization".to_string()));
    assert!(
        !poly.contains(&"Fusion".to_string()),
        "Pipe alias 'Fusion' must be deduplicated for Polymerization: {poly:?}"
    );

    let branded_fusion = arch_names("Branded Fusion");
    assert!(branded_fusion.contains(&"Branded".to_string()));
    assert!(branded_fusion.contains(&"Fusion".to_string()));
    assert!(
            !branded_fusion.contains(&"Polymerization".to_string()),
            "Pipe alias 'Polymerization' must be deduplicated when 'Fusion' matches Branded Fusion: {branded_fusion:?}"
        );

    let master_peace = arch_names("Master Peace, the True Dracoslaying King");
    let td_count = master_peace
        .iter()
        .filter(|n| *n == "True Draco" || *n == "True King")
        .count();
    assert_eq!(
        td_count, 1,
        "0x00f9 True Draco|True King must be deduplicated to a single section: {master_peace:?}"
    );
    assert!(master_peace.contains(&"True Draco".to_string()));

    let lithosagym = arch_names("True King Lithosagym, the Disaster");
    let tk_count = lithosagym
        .iter()
        .filter(|n| *n == "True Draco" || *n == "True King")
        .count();
    assert_eq!(
        tk_count, 1,
        "0x00f9 True Draco|True King must be deduplicated to a single section: {lithosagym:?}"
    );
    assert!(lithosagym.contains(&"True King".to_string()));

    // Generic non-archetype card
    assert!(arch_names("Twin Twisters").is_empty());

    // 3. Regression coverage for central-card subset subsumption, superstring shadowing,
    //    pipe-alias ordering, Step 5g base-setcode inheritance, and clean display aliases:
    assert_eq!(arch_names("Blue-Eyes White Dragon"), vec!["Blue-Eyes"]);
    assert_eq!(arch_names("Red-Eyes Black Dragon"), vec!["Red-Eyes"]);
    assert_eq!(arch_names("Stardust Dragon"), vec!["Stardust"]);
    assert_eq!(
        arch_names("Elemental HERO Neos"),
        vec!["Elemental HERO", "Neos", "HERO"]
    );
    assert_eq!(
        arch_names("Gate Guardian"),
        vec!["Gate Guardian", "Guardian"]
    );
    assert_eq!(
        arch_names("Opening of the Spirit Gates"),
        vec!["Sacred Beast"]
    );
    assert_eq!(
        arch_names("Astrograph Sorcerer"),
        vec![
            "Fusion Dragon",
            "Pendulum Dragon",
            "Supreme King Z-ARC",
            "Synchro Dragon",
            "Xyz Dragon"
        ]
    );
    assert_eq!(
        arch_names("Wings of Light"),
        vec![
            "Supreme King Dragon",
            "Supreme King Gate",
            "Supreme King Z-ARC"
        ]
    );
    let ladr = arch_names("Light and Darkness Ritual");
    assert_eq!(ladr[0], "Light and Darkness Ritual");
    assert!(
        !ladr.contains(&"Light and Darkness Dragon".to_string()),
        "Light and Darkness Ritual must not leak Light and Darkness Dragon: {ladr:?}"
    );
    for support_card in [
        "Magician of Dark Chaos - Black Chaos",
        "Black Luster Soldier - Soldier of Light and Darkness",
        "Celtic Mystic",
        "Chaos Magical Hats",
        "Chaos Mystic Box",
        "Griffoh",
        "Mind Shuffle",
        "Black Chaos",
        "Skull Archfiend of Chaos",
    ] {
        let support_archs = arch_names(support_card);
        assert!(
            support_archs.contains(&"Light and Darkness Ritual".to_string()),
            "{support_card} must include 'Light and Darkness Ritual': {support_archs:?}"
        );
        assert!(
            !support_archs.contains(&"Light and Darkness Dragon".to_string()),
            "{support_card} must not leak 'Light and Darkness Dragon': {support_archs:?}"
        );
    }
    assert_eq!(arch_names("True Light"), vec!["Blue-Eyes"]);
    assert_eq!(
        arch_names("Miracle Contact"),
        vec!["Elemental HERO", "Neos"]
    );
    let coatl = arch_names("Cornfield Coatl");
    assert!(
        coatl.contains(&"Chimera".to_string()),
        "Cornfield Coatl must include 'Chimera', got {coatl:?}"
    );
    assert_eq!(arch_names("Rite of Aramesir"), vec!["Adventurer"]);
    assert_eq!(
        arch_names("Stardust Dragon/Assault Mode"),
        vec!["Assault Mode", "Stardust"]
    );
    assert_eq!(arch_names("A Hero Lives"), vec!["Elemental HERO"]);
    assert_eq!(
        arch_names("Clear Wing Fast Dragon"),
        vec!["Clear Wing", "Speedroid"]
    );
    assert_eq!(arch_names("Beginning Knight"), vec!["Black Luster Soldier"]);
    assert_eq!(arch_names("Clock Tower Prison"), vec!["Destiny HERO"]);
    assert_eq!(
        arch_names("Noble Knights of the Round Table"),
        vec!["Noble Knight", "Noble", "Noble Arms"]
    );
    assert_eq!(
        arch_names("Superheavy Samurai Soulbreaker Armor"),
        vec!["Superheavy Samurai Soul", "Superheavy Samurai"]
    );
    let dmod = arch_names("Dark Magician of Destruction");
    assert_eq!(dmod[0], "Dark Magician");
    assert!(
        dmod.iter().position(|n| n == "Dark Magician") < dmod.iter().position(|n| n == "Magician"),
        "Dark Magician must precede Magician on Dark Magician of Destruction: {dmod:?}"
    );
    let ucm = arch_names("Ultimate Crystal Magic");
    assert_eq!(ucm[0], "Ultimate Crystal");
    assert!(
        ucm.iter().position(|n| n == "Ultimate Crystal") < ucm.iter().position(|n| n == "Crystal"),
        "Ultimate Crystal must precede Crystal on Ultimate Crystal Magic: {ucm:?}"
    );

    // Corpus-wide invariant: across a stratified sample of the 14,139-card corpus, a pure parent base-setcode
    // umbrella (`(base_sc & 0xF000) == 0`) must never precede its direct child sub-archetype (`(sub_sc & 0xF000) != 0`).
    for card in index.cards().iter().step_by(20) {
        let resolved = index.archetypes_for_card(card);
        if resolved.len() <= 1 {
            continue;
        }
        let (slots, slot_len) = unpack_setcodes(card.setcode);
        let active_slots = &slots[..slot_len];
        for (i, arch_i) in resolved.iter().enumerate() {
            let i_has_sub = arch_i.setcodes.iter().any(|&sc| {
                sc != 0 && (sc & SETCODE_SUB_MASK) != 0 && packed_setcode_matches(card.setcode, sc)
            });
            let i_has_exact = arch_i
                .setcodes
                .iter()
                .any(|&sc| sc != 0 && active_slots.contains(&sc));
            for arch_j in &resolved[i + 1..] {
                if !i_has_sub && !i_has_exact {
                    let j_is_child_sub = arch_j.setcodes.iter().any(|&sub_sc| {
                        sub_sc != 0
                            && (sub_sc & SETCODE_SUB_MASK) != 0
                            && packed_setcode_matches(card.setcode, sub_sc)
                            && arch_i.setcodes.iter().any(|&base_sc| {
                                base_sc != 0
                                    && (base_sc & SETCODE_SUB_MASK) == 0
                                    && (sub_sc & SETCODE_BASE_MASK) == (base_sc & SETCODE_BASE_MASK)
                            })
                    });
                    assert!(
                            !j_is_child_sub,
                            "Card '{}' ({}) ranked parent base archetype '{}' ahead of child sub-archetype '{}': {:?}",
                            card.name,
                            card.id,
                            arch_i.name,
                            arch_j.name,
                            resolved.iter().map(|a| &a.name).collect::<Vec<_>>()
                        );
                }
                let i_in_card_name = arch_i.name.len() >= 2
                    && contains_word_bounded_ignore_ascii_case(&card.name, &arch_i.name);
                let j_in_card_name = arch_j.name.len() >= 2
                    && contains_word_bounded_ignore_ascii_case(&card.name, &arch_j.name);
                if i_in_card_name
                    && j_in_card_name
                    && arch_j.name.trim_start_matches('/').len()
                        > arch_i.name.trim_start_matches('/').len()
                    && contains_word_bounded_ignore_ascii_case(&arch_j.name, &arch_i.name)
                {
                    panic!(
                            "Card '{}' ({}) ranked shorter card-name match '{}' ahead of longer card-name match '{}': {:?}",
                            card.name,
                            card.id,
                            arch_i.name,
                            arch_j.name,
                            resolved.iter().map(|a| &a.name).collect::<Vec<_>>()
                        );
                }
            }
        }
    }
}
