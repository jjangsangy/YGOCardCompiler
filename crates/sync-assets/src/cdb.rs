use serde::Deserialize;
use std::path::Path;
use std::process::Command;
use ygo_psct_core::types::{Attribute, CardData, CardType, Race, PRERELEASE_DATE_DAYS};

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
    let mut cards: Vec<CardData> = Vec::with_capacity(rows.len());

    for r in rows {
        let mut clean_desc = r.desc.replace("\r\n", "\n");
        if let Some(idx) = clean_desc.find("\n\n* The above text is unofficial") {
            clean_desc.truncate(idx);
        }
        let release_date = if r.id > 100_000_000 {
            PRERELEASE_DATE_DAYS
        } else {
            0
        };
        cards.push(CardData {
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
            release_date,
        });
    }

    Ok(cards)
}
