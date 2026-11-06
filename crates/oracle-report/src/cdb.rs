#[cfg(not(target_arch = "wasm32"))]
use rusqlite::{Connection, OpenFlags};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use ygo_psct_core::types::{CardType, EngineCategory};

/// Metadata extracted from `data/cards.cdb` (`datas` joined with `texts`) for a single non-Token card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CdbOracleEntry {
    pub id: u32,
    pub alias: u32,
    pub card_type: CardType,
    pub category: EngineCategory,
    pub prompt_count: u8,
    pub has_str1: bool,
}

/// Resolves the workspace root directory via `ygo_psct_core::db::workspace_root`.
pub fn repo_root() -> PathBuf {
    ygo_psct_core::db::workspace_root()
}

/// Loads and caches the full `data/cards.cdb` oracle table via `OnceLock`.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_cached_cdb_oracle() -> &'static HashMap<u32, CdbOracleEntry> {
    static CDB_ORACLE: OnceLock<HashMap<u32, CdbOracleEntry>> = OnceLock::new();
    CDB_ORACLE.get_or_init(|| {
        let cdb_path = repo_root().join("data/cards.cdb");
        let conn = Connection::open_with_flags(
            &cdb_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .expect("open data/cards.cdb");
        let sql = "SELECT d.id, d.alias, d.type, d.category, \
                   COALESCE(t.str1, ''), COALESCE(t.str2, ''), COALESCE(t.str3, ''), COALESCE(t.str4, ''), \
                   COALESCE(t.str5, ''), COALESCE(t.str6, ''), COALESCE(t.str7, ''), COALESCE(t.str8, ''), \
                   COALESCE(t.str9, ''), COALESCE(t.str10, ''), COALESCE(t.str11, ''), COALESCE(t.str12, ''), \
                   COALESCE(t.str13, ''), COALESCE(t.str14, ''), COALESCE(t.str15, ''), COALESCE(t.str16, '') \
                   FROM datas d JOIN texts t ON d.id = t.id WHERE (d.type & 16384) = 0;";
        let mut stmt = conn.prepare(sql).expect("prepare cdb oracle query");
        let rows = stmt
            .query_map([], |row| {
                let id: i64 = row.get(0)?;
                let alias: i64 = row.get(1)?;
                let ctype: i64 = row.get(2)?;
                let cat: i64 = row.get(3)?;
                let mut prompt_count = 0u8;
                let mut has_str1 = false;
                for col in 0..16usize {
                    let s: String = row.get(4 + col)?;
                    if !s.trim().is_empty() {
                        prompt_count += 1;
                        if col == 0 {
                            has_str1 = true;
                        }
                    }
                }
                Ok(CdbOracleEntry {
                    id: id as u32,
                    alias: alias as u32,
                    card_type: CardType::from_bits_truncate(ctype as u32),
                    category: EngineCategory::from_bits_retain(cat as u32),
                    prompt_count,
                    has_str1,
                })
            })
            .expect("query cdb oracle rows");
        let mut map = HashMap::with_capacity(14_500);
        for row in rows {
            let entry = row.expect("cdb row");
            map.insert(entry.id, entry);
        }
        map
    })
}

#[cfg(target_arch = "wasm32")]
pub fn load_cached_cdb_oracle() -> &'static HashMap<u32, CdbOracleEntry> {
    static CDB_ORACLE: OnceLock<HashMap<u32, CdbOracleEntry>> = OnceLock::new();
    CDB_ORACLE.get_or_init(HashMap::new)
}
