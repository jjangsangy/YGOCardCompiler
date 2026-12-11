//! Card corpus ingestion from BabelCDB SQLite files.
//!
//! `cards.cdb` and every published `release-<set>.cdb` are unioned into one
//! corpus. Newly released sets are published as separate `release-*.cdb` files
//! and only folded into `cards.cdb` later; ingesting them directly makes those
//! cards visible without waiting for that merge.
//!
//! Pre-release rows are excluded via the `datas.ot` bit documented in the
//! ProjectIgnis/BabelCDB README: released rows carry `ot` values `0/1/2/3`,
//! while pre-release rows set `0x100` (`ot = 256`, `257`, `258`, ...).

use std::collections::HashMap;
use std::path::Path;

use ygo_psct_core::types::CardData;

#[cfg(not(target_arch = "wasm32"))]
use std::collections::{hash_map::Entry, HashSet};
#[cfg(not(target_arch = "wasm32"))]
use std::ffi::OsStr;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

#[cfg(not(target_arch = "wasm32"))]
use rusqlite::{Connection, OpenFlags};

#[cfg(not(target_arch = "wasm32"))]
use ygo_psct_core::types::{classify_psct_cohort, Attribute, CardType, Race, PRERELEASE_DATE_DAYS};

/// `datas.ot` bit `0x100` marks a pre-release row (BabelCDB README).
#[cfg(not(target_arch = "wasm32"))]
const PRE_RELEASE_OT_BIT: i64 = 0x100;
/// `datas.type` bit 14 (`16384`) marks a Token card.
#[cfg(not(target_arch = "wasm32"))]
const TOKEN_TYPE_BIT: u32 = 16384;
/// SQLite's `LIKE 'TBR - %'` placeholder prefix, matched ASCII-case-insensitively.
#[cfg(not(target_arch = "wasm32"))]
const TBR_PLACEHOLDER_PREFIX: &[u8] = b"TBR - ";

/// Loads cards from a single CDB file. Equivalent to [`load_cards_from_cdbs`]
/// with one input.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_cards_from_cdb(cdb_path: &Path) -> Result<Vec<CardData>, Box<dyn std::error::Error>> {
    load_cards_from_cdbs(&[cdb_path])
}

#[cfg(target_arch = "wasm32")]
pub fn load_cards_from_cdb(_cdb_path: &Path) -> Result<Vec<CardData>, Box<dyn std::error::Error>> {
    Ok(Vec::new())
}

/// Loads and unions cards from a set of CDB inputs.
///
/// `cards.cdb` has the highest precedence regardless of its position in
/// `paths`; remaining inputs keep their relative order. Rows are deduplicated by
/// `datas.id` (first/highest-precedence wins), pre-release rows are dropped, and
/// the existing Token / `TBR - ` / alias-duplicate filters are applied to the
/// union. The result is sorted by `(name bytes, id)`.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_cards_from_cdbs<P: AsRef<Path>>(
    paths: &[P],
) -> Result<Vec<CardData>, Box<dyn std::error::Error>> {
    let ordered_paths = ordered_canonical_paths(paths)?;

    // First-wins dedupe by id while preserving input precedence.
    let mut id_to_index: HashMap<u32, usize> = HashMap::new();
    let mut rows: Vec<CdbRow> = Vec::new();
    for path in &ordered_paths {
        let conn = open_read_only(path)?;
        for row in query_raw_rows(&conn, path)? {
            if let Entry::Vacant(slot) = id_to_index.entry(row.id) {
                slot.insert(rows.len());
                rows.push(row);
            }
        }
    }

    // Filters run over the union so cross-file alias duplicates are removed too.
    let mut keep_flags = vec![false; rows.len()];
    for (index, row) in rows.iter().enumerate() {
        if row.ot & PRE_RELEASE_OT_BIT != 0
            || row.card_type_bits & TOKEN_TYPE_BIT != 0
            || has_tbr_placeholder_prefix(&row.name)
        {
            continue;
        }
        if row.alias != 0 {
            if let Some(&target_index) = id_to_index.get(&row.alias) {
                if rows[target_index].name == row.name {
                    continue;
                }
            }
        }
        keep_flags[index] = true;
    }

    let kept = keep_flags.iter().filter(|&&keep| keep).count();
    let mut cards: Vec<CardData> = Vec::with_capacity(kept);
    for (row, keep) in rows.into_iter().zip(keep_flags) {
        if keep {
            cards.push(row.into_card());
        }
    }

    // Byte-wise name order followed by id matches SQLite's BINARY collation.
    cards.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    Ok(cards)
}

#[cfg(target_arch = "wasm32")]
pub fn load_cards_from_cdbs<P: AsRef<Path>>(
    _paths: &[P],
) -> Result<Vec<CardData>, Box<dyn std::error::Error>> {
    Ok(Vec::new())
}

/// Loads the alias map from a single CDB file.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_cdb_aliases(cdb_path: &Path) -> Result<HashMap<u32, u32>, Box<dyn std::error::Error>> {
    load_cdb_aliases_from_cdbs(&[cdb_path])
}

#[cfg(target_arch = "wasm32")]
pub fn load_cdb_aliases(_cdb_path: &Path) -> Result<HashMap<u32, u32>, Box<dyn std::error::Error>> {
    Ok(HashMap::new())
}

/// Unions `datas.alias` mappings from every input. `cards.cdb` wins conflicts;
/// otherwise the first input that defines an id wins.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_cdb_aliases_from_cdbs<P: AsRef<Path>>(
    paths: &[P],
) -> Result<HashMap<u32, u32>, Box<dyn std::error::Error>> {
    let ordered_paths = ordered_canonical_paths(paths)?;
    let mut aliases = HashMap::new();
    for path in &ordered_paths {
        let conn = open_read_only(path)?;
        let mut stmt = conn.prepare("SELECT id, alias FROM datas WHERE alias > 0;")?;
        let rows = stmt.query_map([], |row| {
            let id: i64 = row.get(0)?;
            let alias: i64 = row.get(1)?;
            Ok((id as u32, alias as u32))
        })?;
        for row in rows {
            let (id, alias) = row?;
            if id > 0 && alias > 0 && id != alias {
                aliases.entry(id).or_insert(alias);
            }
        }
    }
    Ok(aliases)
}

#[cfg(target_arch = "wasm32")]
pub fn load_cdb_aliases_from_cdbs<P: AsRef<Path>>(
    _paths: &[P],
) -> Result<HashMap<u32, u32>, Box<dyn std::error::Error>> {
    Ok(HashMap::new())
}

/// Canonicalizes, deduplicates, and precedence-orders inputs (`cards.cdb`
/// first, then the remaining inputs in the order supplied).
#[cfg(not(target_arch = "wasm32"))]
fn ordered_canonical_paths<P: AsRef<Path>>(
    paths: &[P],
) -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
    let mut seen = HashSet::with_capacity(paths.len());
    let mut unique: Vec<PathBuf> = Vec::with_capacity(paths.len());
    for path in paths {
        let path = path.as_ref();
        let canonical = fs::canonicalize(path)
            .map_err(|e| format!("Failed to resolve CDB input {}: {e}", path.display()))?;
        if seen.insert(canonical.clone()) {
            unique.push(canonical);
        }
    }
    // `cards.cdb` always wins; `sort_by_key` is stable so other inputs keep order.
    unique.sort_by_key(|path| u8::from(path.file_name() != Some(OsStr::new("cards.cdb"))));
    Ok(unique)
}

#[cfg(not(target_arch = "wasm32"))]
fn open_read_only(path: &Path) -> Result<Connection, Box<dyn std::error::Error>> {
    Ok(Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?)
}

/// A single `datas JOIN texts` row before union filtering and `CardData` conversion.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
struct CdbRow {
    id: u32,
    alias: u32,
    setcode: u64,
    card_type_bits: u32,
    atk: i32,
    def: i32,
    level: u32,
    race_bits: u64,
    attribute_bits: u32,
    name: String,
    desc: String,
    has_str1: bool,
    ot: i64,
}

#[cfg(not(target_arch = "wasm32"))]
impl CdbRow {
    fn into_card(self) -> CardData {
        let mut clean_desc = self.desc.replace("\r\n", "\n");
        if let Some(index) = clean_desc.find("\n\n* The above text is unofficial") {
            clean_desc.truncate(index);
        }
        let release_date = if self.id > 100_000_000 {
            PRERELEASE_DATE_DAYS
        } else {
            0
        };
        let card_type = CardType::from_bits_truncate(self.card_type_bits);
        let trimmed_desc = clean_desc.trim_end().to_string();
        let initial_cohort =
            classify_psct_cohort(card_type, &trimmed_desc, release_date, 0, self.has_str1);
        let mut card = CardData {
            id: self.id,
            alias: self.alias,
            conditional_alias: None,
            name: self.name,
            card_type,
            atk: self.atk,
            def: self.def,
            level: self.level,
            race: Race::from_bits_truncate(self.race_bits),
            attribute: Attribute::from_bits_truncate(self.attribute_bits),
            setcode: self.setcode,
            desc: trimmed_desc,
            art: None,
            release_date,
        };
        card.set_has_cdb_activated_prompt(self.has_str1);
        card.set_psct_cohort(initial_cohort);
        card
    }
}

#[cfg(not(target_arch = "wasm32"))]
const SELECT_WITH_STR1: &str = "SELECT d.id, d.alias, d.setcode, d.type AS card_type_bits, d.atk, d.def, d.level, d.race AS race_bits, d.attribute AS attribute_bits, t.name, t.desc, COALESCE(t.str1, ''), d.ot FROM datas d JOIN texts t ON d.id = t.id;";

#[cfg(not(target_arch = "wasm32"))]
const SELECT_WITHOUT_STR1: &str = "SELECT d.id, d.alias, d.setcode, d.type AS card_type_bits, d.atk, d.def, d.level, d.race AS race_bits, d.attribute AS attribute_bits, t.name, t.desc, '', d.ot FROM datas d JOIN texts t ON d.id = t.id;";

/// Reads every `datas JOIN texts` row. `datas.ot` is always selected: if the
/// schema lacks it the query fails loudly instead of silently skipping the
/// pre-release filter.
#[cfg(not(target_arch = "wasm32"))]
fn query_raw_rows(
    conn: &Connection,
    path: &Path,
) -> Result<Vec<CdbRow>, Box<dyn std::error::Error>> {
    let mut stmt = match conn.prepare(SELECT_WITH_STR1) {
        Ok(stmt) => stmt,
        Err(_) => conn.prepare(SELECT_WITHOUT_STR1).map_err(|e| {
            format!(
                "Failed to read CDB at {}: {e} (datas.ot is required to filter pre-release rows)",
                path.display()
            )
        })?,
    };
    let rows = stmt.query_map([], |row| {
        Ok(CdbRow {
            id: row.get::<_, i64>(0)? as u32,
            alias: row.get::<_, i64>(1)? as u32,
            setcode: row.get::<_, i64>(2)? as u64,
            card_type_bits: row.get::<_, i64>(3)? as u32,
            atk: row.get(4)?,
            def: row.get(5)?,
            level: row.get::<_, i64>(6)? as u32,
            race_bits: row.get::<_, i64>(7)? as u64,
            attribute_bits: row.get::<_, i64>(8)? as u32,
            name: row.get(9)?,
            desc: row.get(10)?,
            has_str1: !row.get::<_, String>(11)?.trim().is_empty(),
            ot: row.get(12)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Replicates SQLite's ASCII-case-insensitive `name LIKE 'TBR - %'`.
#[cfg(not(target_arch = "wasm32"))]
fn has_tbr_placeholder_prefix(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() >= TBR_PLACEHOLDER_PREFIX.len()
        && bytes[..TBR_PLACEHOLDER_PREFIX.len()].eq_ignore_ascii_case(TBR_PLACEHOLDER_PREFIX)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use rusqlite::{params, Connection};
    use std::path::PathBuf;

    struct TestRow<'a> {
        id: u32,
        ot: i64,
        alias: u32,
        type_bits: u32,
        name: &'a str,
        desc: &'a str,
    }

    fn row<'a>(
        id: u32,
        ot: i64,
        alias: u32,
        type_bits: u32,
        name: &'a str,
        desc: &'a str,
    ) -> TestRow<'a> {
        TestRow {
            id,
            ot,
            alias,
            type_bits,
            name,
            desc,
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("sync_assets_cdb_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn write_cdb(path: &Path, rows: &[TestRow<'_>]) {
        let conn = Connection::open(path).expect("create temp cdb");
        conn.execute_batch(
            "CREATE TABLE datas (id INTEGER PRIMARY KEY, ot INTEGER, alias INTEGER,
                 setcode INTEGER, type INTEGER, atk INTEGER, def INTEGER, level INTEGER,
                 race INTEGER, attribute INTEGER, category INTEGER);
             CREATE TABLE texts (id INTEGER PRIMARY KEY, name TEXT, desc TEXT);",
        )
        .expect("create schema");
        for row in rows {
            conn.execute(
                "INSERT INTO datas (id, ot, alias, setcode, type, atk, def, level, race, attribute, category)
                 VALUES (?1, ?2, ?3, 0, ?4, 0, 0, 4, 0, 0, 0);",
                params![row.id, row.ot, row.alias, row.type_bits],
            )
            .expect("insert datas");
            conn.execute(
                "INSERT INTO texts (id, name, desc) VALUES (?1, ?2, ?3);",
                params![row.id, row.name, row.desc],
            )
            .expect("insert texts");
        }
    }

    fn ids(cards: &[CardData]) -> Vec<u32> {
        cards.iter().map(|card| card.id).collect()
    }

    #[test]
    fn includes_cards_that_only_exist_in_release_inputs() {
        let dir = temp_dir("release_only");
        let cards_path = dir.join("cards.cdb");
        let release_path = dir.join("release-betb.cdb");
        write_cdb(&cards_path, &[row(100, 3, 0, 1, "Base Card", "Base desc")]);
        write_cdb(
            &release_path,
            &[row(
                77456448,
                1,
                0,
                1,
                "Spell Shattering Sword",
                "Release desc",
            )],
        );

        let cards = load_cards_from_cdbs(&[cards_path, release_path]).expect("load union");
        assert_eq!(ids(&cards), vec![100, 77456448]);
    }

    #[test]
    fn drops_pre_release_ot_rows_and_keeps_released_ones() {
        let dir = temp_dir("ot_filter");
        let release_path = dir.join("release-ot.cdb");
        write_cdb(
            &release_path,
            &[
                row(1, 1, 0, 1, "Ot One", "d"),
                row(2, 2, 0, 1, "Ot Two", "d"),
                row(3, 3, 0, 1, "Ot Three", "d"),
                row(256, 256, 0, 1, "Ot 256", "d"),
                row(257, 257, 0, 1, "Ot 257", "d"),
                row(258, 258, 0, 1, "Ot 258", "d"),
            ],
        );

        let cards = load_cards_from_cdbs(&[release_path]).expect("load ot input");
        let mut kept_ids = ids(&cards);
        kept_ids.sort_unstable();
        assert_eq!(kept_ids, vec![1, 2, 3]);
    }

    #[test]
    fn cards_cdb_wins_duplicate_ids_regardless_of_input_order() {
        let dir = temp_dir("precedence");
        let cards_path = dir.join("cards.cdb");
        let release_path = dir.join("release-x.cdb");
        write_cdb(
            &cards_path,
            &[row(500, 3, 0, 1, "Cards Copy", "cards desc")],
        );
        write_cdb(
            &release_path,
            &[row(500, 1, 0, 1, "Release Copy", "release desc")],
        );

        for inputs in [
            [cards_path.clone(), release_path.clone()],
            [release_path, cards_path],
        ] {
            let cards = load_cards_from_cdbs(&inputs).expect("load precedence");
            assert_eq!(cards.len(), 1);
            assert_eq!(cards[0].name, "Cards Copy");
            assert_eq!(cards[0].desc, "cards desc");
        }
    }

    #[test]
    fn drops_token_and_tbr_placeholder_rows_from_every_input() {
        let dir = temp_dir("token_tbr");
        let cards_path = dir.join("cards.cdb");
        let release_path = dir.join("release-y.cdb");
        write_cdb(
            &cards_path,
            &[
                row(10, 3, 0, 16385, "Token Card", "d"),
                row(11, 3, 0, 1, "TBR - Cards Placeholder", "d"),
                row(12, 3, 0, 1, "Keep Cards Card", "d"),
            ],
        );
        write_cdb(
            &release_path,
            &[
                row(20, 1, 0, 16385, "Release Token", "d"),
                row(21, 1, 0, 1, "tbr - release placeholder", "d"),
                row(22, 1, 0, 1, "Keep Release Card", "d"),
            ],
        );

        let cards = load_cards_from_cdbs(&[cards_path, release_path]).expect("load union");
        assert_eq!(ids(&cards), vec![12, 22]);
    }

    #[test]
    fn drops_alias_row_when_its_target_name_lives_in_another_input() {
        let dir = temp_dir("alias_cross_file");
        let cards_path = dir.join("cards.cdb");
        let release_path = dir.join("release-z.cdb");
        write_cdb(
            &cards_path,
            &[row(200, 3, 0, 1, "Alias Target", "target desc")],
        );
        write_cdb(
            &release_path,
            &[
                row(201, 1, 200, 1, "Alias Target", "duplicate display name"),
                row(202, 1, 200, 1, "Different Name", "kept alias"),
            ],
        );

        let cards = load_cards_from_cdbs(&[cards_path, release_path]).expect("load union");
        assert_eq!(ids(&cards), vec![200, 202]);
    }

    #[test]
    fn unions_alias_maps_with_cards_cdb_winning_conflicts() {
        let dir = temp_dir("alias_union");
        let cards_path = dir.join("cards.cdb");
        let release_path = dir.join("release-w.cdb");
        write_cdb(
            &cards_path,
            &[
                row(300, 3, 100, 1, "Cards Alias", "d"),
                row(600, 3, 100, 1, "Conflicting Alias", "d"),
            ],
        );
        write_cdb(
            &release_path,
            &[
                row(400, 1, 500, 1, "Release Alias", "d"),
                row(600, 1, 500, 1, "Conflicting Alias", "d"),
            ],
        );

        for inputs in [
            [cards_path.clone(), release_path.clone()],
            [release_path, cards_path],
        ] {
            let aliases = load_cdb_aliases_from_cdbs(&inputs).expect("load alias map union");
            assert_eq!(aliases.get(&300), Some(&100));
            assert_eq!(aliases.get(&400), Some(&500));
            assert_eq!(aliases.get(&600), Some(&100));
        }
    }

    #[test]
    fn output_has_unique_ids_sorted_by_name_then_id_deterministically() {
        let dir = temp_dir("determinism");
        let cards_path = dir.join("cards.cdb");
        let release_path = dir.join("release-v.cdb");
        write_cdb(
            &cards_path,
            &[
                row(30, 3, 0, 1, "Zeta", "d"),
                row(31, 3, 0, 1, "Alpha", "d"),
                row(32, 3, 0, 1, "Alpha", "d"),
            ],
        );
        write_cdb(
            &release_path,
            &[
                row(33, 1, 0, 1, "Beta", "d"),
                row(31, 1, 0, 1, "Release Alpha", "d"),
            ],
        );

        let first =
            load_cards_from_cdbs(&[cards_path.clone(), release_path.clone()]).expect("first load");
        let second = load_cards_from_cdbs(&[release_path, cards_path]).expect("second load");
        let signature = |cards: &[CardData]| -> Vec<(u32, String)> {
            cards
                .iter()
                .map(|card| (card.id, card.name.clone()))
                .collect()
        };

        assert_eq!(signature(&first), signature(&second));
        assert_eq!(
            first
                .iter()
                .map(|card| (card.name.as_str(), card.id))
                .collect::<Vec<_>>(),
            vec![("Alpha", 31), ("Alpha", 32), ("Beta", 33), ("Zeta", 30)]
        );
        let unique: HashSet<u32> = first.iter().map(|card| card.id).collect();
        assert_eq!(unique.len(), first.len());
    }

    #[test]
    fn single_input_loader_matches_multi_input_loader() {
        let dir = temp_dir("single_equivalence");
        let cards_path = dir.join("cards.cdb");
        write_cdb(
            &cards_path,
            &[
                row(40, 3, 0, 1, "One", "d"),
                row(41, 3, 0, 16385, "Token", "d"),
                row(42, 3, 0, 1, "TBR - Placeholder", "d"),
            ],
        );

        let single = load_cards_from_cdb(&cards_path).expect("single loader");
        let multi = load_cards_from_cdbs(&[cards_path]).expect("multi loader");
        assert_eq!(signature_of(&single), signature_of(&multi));
        assert_eq!(ids(&single), vec![40]);
    }

    fn signature_of(cards: &[CardData]) -> Vec<(u32, String, String)> {
        cards
            .iter()
            .map(|card| (card.id, card.name.clone(), card.desc.clone()))
            .collect()
    }

    #[test]
    fn fails_loudly_when_schema_lacks_ot() {
        let dir = temp_dir("missing_ot");
        let path = dir.join("cards.cdb");
        {
            let conn = Connection::open(&path).expect("create cdb");
            conn.execute_batch(
                "CREATE TABLE datas (id INTEGER PRIMARY KEY, alias INTEGER, setcode INTEGER,
                     type INTEGER, atk INTEGER, def INTEGER, level INTEGER, race INTEGER,
                     attribute INTEGER, category INTEGER);
                 CREATE TABLE texts (id INTEGER PRIMARY KEY, name TEXT, desc TEXT);
                 INSERT INTO datas VALUES (1, 0, 0, 1, 0, 0, 4, 0, 0, 0);
                 INSERT INTO texts VALUES (1, 'No OT Column', 'd');",
            )
            .expect("seed schema without ot");
        }

        let error = load_cards_from_cdbs(&[path]).expect_err("missing ot must error");
        assert!(
            error.to_string().contains("ot"),
            "error must mention the missing ot column, got: {error}"
        );
    }
}
