#[cfg(not(target_arch = "wasm32"))]
use rusqlite::{Connection, OpenFlags};
use std::collections::HashMap;
use std::path::Path;
use ygo_psct_core::types::CardData;
#[cfg(not(target_arch = "wasm32"))]
use ygo_psct_core::types::{Attribute, CardType, Race, PRERELEASE_DATE_DAYS};

#[cfg(not(target_arch = "wasm32"))]
pub fn load_cdb_aliases(cdb_path: &Path) -> Result<HashMap<u32, u32>, Box<dyn std::error::Error>> {
    let conn = Connection::open_with_flags(
        cdb_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut stmt = conn.prepare("SELECT id, alias FROM datas WHERE alias > 0;")?;
    let rows = stmt.query_map([], |row| {
        let id: i64 = row.get(0)?;
        let alias: i64 = row.get(1)?;
        Ok((id as u32, alias as u32))
    })?;
    let mut map = HashMap::new();
    for row in rows {
        let (id, alias) = row?;
        if id > 0 && alias > 0 && id != alias {
            map.insert(id, alias);
        }
    }
    Ok(map)
}

#[cfg(target_arch = "wasm32")]
pub fn load_cdb_aliases(_cdb_path: &Path) -> Result<HashMap<u32, u32>, Box<dyn std::error::Error>> {
    Ok(HashMap::new())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_cards_from_cdb(cdb_path: &Path) -> Result<Vec<CardData>, Box<dyn std::error::Error>> {
    let conn = Connection::open_with_flags(
        cdb_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let sql = "SELECT d.id, d.alias, d.setcode, d.type AS card_type_bits, d.atk, d.def, d.level, d.race AS race_bits, d.attribute AS attribute_bits, t.name, t.desc FROM datas d JOIN texts t ON d.id = t.id WHERE (d.type & 16384) = 0 AND t.name NOT LIKE 'TBR - %' AND (d.alias = 0 OR t.name != COALESCE((SELECT t2.name FROM texts t2 WHERE t2.id = d.alias), '')) ORDER BY t.name ASC, d.id ASC;";
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |row| {
        let id: i64 = row.get(0)?;
        let alias: i64 = row.get(1)?;
        let setcode: i64 = row.get(2)?;
        let card_type_bits: i64 = row.get(3)?;
        let atk: i32 = row.get(4)?;
        let def: i32 = row.get(5)?;
        let level: i64 = row.get(6)?;
        let race_bits: i64 = row.get(7)?;
        let attribute_bits: i64 = row.get(8)?;
        let name: String = row.get(9)?;
        let desc: String = row.get(10)?;
        Ok((
            id as u32,
            alias as u32,
            setcode as u64,
            card_type_bits as u32,
            atk,
            def,
            level as u32,
            race_bits as u64,
            attribute_bits as u32,
            name,
            desc,
        ))
    })?;

    let mut cards: Vec<CardData> = Vec::with_capacity(14_500);
    for row in rows {
        let (
            id,
            alias,
            setcode,
            card_type_bits,
            atk,
            def,
            level,
            race_bits,
            attribute_bits,
            name,
            desc,
        ) = row?;
        let mut clean_desc = desc.replace("\r\n", "\n");
        if let Some(idx) = clean_desc.find("\n\n* The above text is unofficial") {
            clean_desc.truncate(idx);
        }
        let release_date = if id > 100_000_000 {
            PRERELEASE_DATE_DAYS
        } else {
            0
        };
        cards.push(CardData {
            id,
            alias,
            conditional_alias: None,
            name,
            card_type: CardType::from_bits_truncate(card_type_bits),
            atk,
            def,
            level,
            race: Race::from_bits_truncate(race_bits),
            attribute: Attribute::from_bits_truncate(attribute_bits),
            setcode,
            desc: clean_desc.trim_end().to_string(),
            art: None,
            release_date,
        });
    }

    Ok(cards)
}

#[cfg(target_arch = "wasm32")]
pub fn load_cards_from_cdb(_cdb_path: &Path) -> Result<Vec<CardData>, Box<dyn std::error::Error>> {
    Ok(Vec::new())
}
