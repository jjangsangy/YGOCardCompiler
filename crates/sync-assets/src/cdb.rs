use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;
use ygo_psct_core::types::{Attribute, CardData, CardType, Race};

#[derive(Deserialize)]
struct CdbCardRow {
    id: u32,
    alias: u32,
    setcode: i64,
    card_type_bits: u32,
    atk: i32,
    def: i32,
    level: u32,
    race_bits: i64,
    attribute_bits: u32,
    name: String,
    desc: String,
}

/// Featured showcase card IDs placed at the top of the corpus so the initial browse view
/// immediately presents iconic Yu-Gi-Oh! cards across all frames and mechanics.
pub const FEATURED_SHOWCASE_ORDER: &[u32] = &[
    92714517, // Big Welcome Labrynth (Normal Trap)
    41420027, // Solemn Judgment (Counter Trap)
    24224830, // Called by the Grave (Quick-Play Spell)
    47355498, // Necrovalley (Field Spell)
    82732705, // Skill Drain (Continuous Trap)
    32909498, // Kashtira Fenrir (EARTH Effect Monster)
    14558127, // Ash Blossom & Joyous Spring (FIRE Tuner Monster)
    92731385, // Tearlaments Kitkallos (DARK Fusion Monster)
    84815190, // Baronne de Fleur (WIND Synchro Monster)
    90448279, // Divine Arsenal AA-ZEUS - Sky Thunder (LIGHT Xyz Monster)
    29301450, // S:P Little Knight (DARK Link Monster)
    84211599, // Pot of Prosperity (Normal Spell)
    76794549, // Astrograph Sorcerer (Pendulum Effect Monster)
    55410871, // Blue-Eyes Chaos MAX Dragon (Ritual Effect Monster)
    89631139, // Blue-Eyes White Dragon (Normal Monster)
    23020408, // Soul Servant
    46986414, // Dark Magician
    1784686,  // The Eye of Timaeus
    47222536, // Dark Magical Circle
    7084129,  // Magician's Rod
    97631303, // Magicians' Souls
    48680970, // Eternal Soul
    38033121, // Dark Magician Girl
    90960358, // Toon Dark Magician Girl
    37818794, // Red-Eyes Dark Dragoon
    35191415, // Palladium Oracle Mahad
    71703785, // Palladium Oracle Mana
    43898403, // Twin Twisters
    74117290, // Dark World Dealings
    70095154, // Cyber Dragon
    23893227, // Cyber Dragon Core
    56364287, // Cyber Emergency
    84025439, // Cyberload Fusion
    97997309, // D.D. Crow
    84013237, // Number 39: Utopia
    44508094, // Stardust Dragon
    86066372, // Accesscode Talker
    74677422, // Red-Eyes Black Dragon
    10045474, // Infinite Impermanence
    27204311, // Nibiru, the Primal Being
    72270339, // Diabellstar the Black Witch
    44362883, // Branded Fusion
    68468459, // Fallen of Albaz
    44146295, // Mirrorjade the Iceblade Dragon
    48626373, // Kashtira Arise-Heart
    84330567, // Tearlaments Rulkallos
];

pub fn load_cards_from_cdb(cdb_path: &Path) -> Result<Vec<CardData>, Box<dyn std::error::Error>> {
    let sql = "SELECT d.id, d.alias, d.setcode, d.type AS card_type_bits, d.atk, d.def, d.level, d.race AS race_bits, d.attribute AS attribute_bits, t.name, t.desc FROM datas d JOIN texts t ON d.id = t.id WHERE (d.type & 16384) = 0 AND t.name NOT LIKE 'TBR - %' AND (d.alias = 0 OR t.name != COALESCE((SELECT t2.name FROM texts t2 WHERE t2.id = d.alias), '')) ORDER BY t.name ASC, d.id ASC;";
    let output = Command::new("sqlite3")
        .arg("-json")
        .arg(cdb_path)
        .arg(sql)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "sqlite3 failed on {}: {}",
            cdb_path.display(),
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let rows: Vec<CdbCardRow> = serde_json::from_slice(&output.stdout)?;
    let mut by_id: HashMap<u32, CardData> = HashMap::with_capacity(rows.len());
    let mut dedicated_art_cards: Vec<CardData> = Vec::with_capacity(1024);
    let mut rest_cards: Vec<CardData> = Vec::with_capacity(rows.len());
    let featured_set: HashSet<u32> = FEATURED_SHOWCASE_ORDER.iter().copied().collect();
    let art_dir = Path::new("data/art");

    for r in rows {
        let mut clean_desc = r.desc.replace("\r\n", "\n");
        if let Some(idx) = clean_desc.find("\n\n* The above text is unofficial") {
            clean_desc.truncate(idx);
        }
        let card = CardData {
            id: r.id,
            alias: r.alias,
            conditional_alias: None,
            name: r.name,
            card_type: CardType::from_bits_truncate(r.card_type_bits),
            atk: r.atk,
            def: r.def,
            level: r.level,
            race: Race::from_bits_truncate(r.race_bits as u64),
            attribute: Attribute::from_bits_truncate(r.attribute_bits),
            setcode: r.setcode as u64,
            desc: clean_desc.trim_end().to_string(),
            art: None,
        };
        if featured_set.contains(&card.id) {
            by_id.insert(card.id, card);
        } else if art_dir.join(format!("{}.webp", card.id)).exists() {
            dedicated_art_cards.push(card);
        } else {
            rest_cards.push(card);
        }
    }

    let mut ordered =
        Vec::with_capacity(by_id.len() + dedicated_art_cards.len() + rest_cards.len());
    for &fid in FEATURED_SHOWCASE_ORDER {
        if let Some(c) = by_id.remove(&fid) {
            ordered.push(c);
        }
    }
    ordered.extend(dedicated_art_cards);
    ordered.extend(rest_cards);
    Ok(ordered)
}
