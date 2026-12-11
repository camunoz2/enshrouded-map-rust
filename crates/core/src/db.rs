use std::collections::HashMap;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::error::{Error, Result};
use crate::models::*;
use crate::seed::Seed;

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ','now')";

/// Each entry upgrades the schema by one version (`PRAGMA user_version`).
const MIGRATIONS: &[&str] = &[
    // 1: categories + pins
    "CREATE TABLE categories (
        id              INTEGER PRIMARY KEY,
        key             TEXT NOT NULL UNIQUE,
        name            TEXT NOT NULL,
        kind            TEXT NOT NULL,
        color           TEXT NOT NULL,
        icon            TEXT,
        collectible     INTEGER NOT NULL DEFAULT 1,
        default_visible INTEGER NOT NULL DEFAULT 1,
        source          TEXT NOT NULL DEFAULT 'user'
    );
    CREATE TABLE pins (
        id          INTEGER PRIMARY KEY,
        x           REAL NOT NULL,
        y           REAL NOT NULL,
        category_id INTEGER REFERENCES categories(id) ON DELETE SET NULL,
        title       TEXT NOT NULL,
        body        TEXT NOT NULL DEFAULT '',
        wiki_id     TEXT UNIQUE,
        wiki_url    TEXT,
        image_url   TEXT,
        found       INTEGER NOT NULL DEFAULT 0,
        user_note   TEXT NOT NULL DEFAULT '',
        created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now')),
        updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ','now'))
    );
    CREATE INDEX pins_category ON pins(category_id);
    INSERT INTO categories (key, name, kind, color, collectible, default_visible, source)
    VALUES ('user', 'My pins', 'user', '#7ee081', 0, 1, 'user');",
    // 2: small key/value store (seed hash, window geometry)
    "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
];

const SEED_HASH_KEY: &str = "seed_hash";

const PIN_COLUMNS: &str = "id, x, y, category_id, title, body, wiki_id, wiki_url, image_url, \
                           found, user_note, created_at, updated_at";

fn pin_from_row(r: &Row) -> rusqlite::Result<Pin> {
    Ok(Pin {
        id: r.get(0)?,
        x: r.get(1)?,
        y: r.get(2)?,
        category_id: r.get(3)?,
        title: r.get(4)?,
        body: r.get(5)?,
        wiki_id: r.get(6)?,
        wiki_url: r.get(7)?,
        image_url: r.get(8)?,
        found: r.get(9)?,
        user_note: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
    })
}

pub struct Db {
    conn: Connection,
}

impl Db {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let mut db = Db { conn };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&mut self) -> Result<()> {
        let version: usize =
            self.conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? as usize;
        if version > MIGRATIONS.len() {
            return Err(Error::Invalid(format!(
                "database schema v{version} is newer than this app (v{})",
                MIGRATIONS.len()
            )));
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<i64> {
        Ok(self.conn.pragma_query_value(None, "user_version", |r| r.get(0))?)
    }

    // ---- reads ------------------------------------------------------------

    pub fn list_categories(&self) -> Result<Vec<Category>> {
        let mut st = self.conn.prepare(
            "SELECT id, key, name, kind, color, icon, collectible, default_visible, source
             FROM categories ORDER BY kind = 'user' DESC, kind, name",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Category {
                id: r.get(0)?,
                key: r.get(1)?,
                name: r.get(2)?,
                kind: r.get(3)?,
                color: r.get(4)?,
                icon: r.get(5)?,
                collectible: r.get(6)?,
                default_visible: r.get(7)?,
                source: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn list_pins(&self) -> Result<Vec<Pin>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {PIN_COLUMNS} FROM pins ORDER BY id"))?;
        let rows = st.query_map([], pin_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get_pin(&self, id: i64) -> Result<Pin> {
        self.conn
            .query_row(
                &format!("SELECT {PIN_COLUMNS} FROM pins WHERE id = ?1"),
                [id],
                pin_from_row,
            )
            .optional()?
            .ok_or(Error::PinNotFound(id))
    }

    pub fn progress(&self) -> Result<Vec<Progress>> {
        let mut st = self.conn.prepare(
            "SELECT category_id, COUNT(*), COALESCE(SUM(found), 0) FROM pins
             WHERE category_id IS NOT NULL GROUP BY category_id ORDER BY category_id",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Progress { category_id: r.get(0)?, total: r.get(1)?, found: r.get(2)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ---- user pins --------------------------------------------------------

    pub fn create_pin(&self, p: &NewPin) -> Result<Pin> {
        validate_title(&p.title)?;
        validate_coords(p.x, p.y)?;
        self.conn.execute(
            "INSERT INTO pins (x, y, category_id, title, body) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![p.x, p.y, p.category_id, p.title.trim(), p.body],
        )?;
        self.get_pin(self.conn.last_insert_rowid())
    }

    pub fn update_pin(&self, id: i64, patch: &PinPatch) -> Result<Pin> {
        self.require_user_pin(id)?;
        if let Some(t) = &patch.title {
            validate_title(t)?;
        }
        if patch.x.is_some() || patch.y.is_some() {
            let cur = self.get_pin(id)?;
            validate_coords(patch.x.unwrap_or(cur.x), patch.y.unwrap_or(cur.y))?;
        }
        self.conn.execute(
            &format!(
                "UPDATE pins SET
                    x = COALESCE(?2, x), y = COALESCE(?3, y),
                    category_id = COALESCE(?4, category_id),
                    title = COALESCE(?5, title), body = COALESCE(?6, body),
                    updated_at = {NOW}
                 WHERE id = ?1"
            ),
            params![
                id,
                patch.x,
                patch.y,
                patch.category_id,
                patch.title.as_deref().map(str::trim),
                patch.body
            ],
        )?;
        self.get_pin(id)
    }

    pub fn delete_pin(&self, id: i64) -> Result<()> {
        self.require_user_pin(id)?;
        self.conn.execute("DELETE FROM pins WHERE id = ?1", [id])?;
        Ok(())
    }

    fn require_user_pin(&self, id: i64) -> Result<()> {
        if self.get_pin(id)?.wiki_id.is_some() {
            return Err(Error::WikiPinReadOnly(id));
        }
        Ok(())
    }

    // ---- progress on any pin ---------------------------------------------

    pub fn set_found(&self, id: i64, found: bool) -> Result<Pin> {
        let n = self.conn.execute(
            &format!("UPDATE pins SET found = ?2, updated_at = {NOW} WHERE id = ?1"),
            params![id, found],
        )?;
        if n == 0 {
            return Err(Error::PinNotFound(id));
        }
        self.get_pin(id)
    }

    pub fn set_user_note(&self, id: i64, note: &str) -> Result<Pin> {
        let n = self.conn.execute(
            &format!("UPDATE pins SET user_note = ?2, updated_at = {NOW} WHERE id = ?1"),
            params![id, note],
        )?;
        if n == 0 {
            return Err(Error::PinNotFound(id));
        }
        self.get_pin(id)
    }

    // ---- wiki seed --------------------------------------------------------

    /// Loads wiki categories and markers. Re-running it updates positions and
    /// text but keeps `found` and `user_note`. Wiki pins that left the seed are
    /// removed unless the user marked them or wrote a note on them.
    pub fn apply_seed(&mut self, seed: &Seed) -> Result<ImportReport> {
        let tx = self.conn.transaction()?;
        let mut report = ImportReport::default();
        let mut cat_ids: HashMap<&str, i64> = HashMap::new();

        for c in &seed.categories {
            let id: i64 = tx.query_row(
                "INSERT INTO categories (key, name, kind, color, icon, collectible, default_visible, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'wiki')
                 ON CONFLICT(key) DO UPDATE SET
                    name = excluded.name, kind = excluded.kind, color = excluded.color,
                    icon = excluded.icon, collectible = excluded.collectible,
                    default_visible = excluded.default_visible
                 RETURNING id",
                params![c.key, c.name, c.kind, c.color, c.icon, c.collectible, c.default_visible],
                |r| r.get(0),
            )?;
            cat_ids.insert(&c.key, id);
            report.categories += 1;
        }

        tx.execute_batch(
            "CREATE TEMP TABLE IF NOT EXISTS seed_ids (wiki_id TEXT PRIMARY KEY);
             DELETE FROM seed_ids;",
        )?;
        {
            let mut upsert = tx.prepare(&format!(
                "INSERT INTO pins (x, y, category_id, title, body, wiki_id, wiki_url, image_url)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(wiki_id) DO UPDATE SET
                    x = excluded.x, y = excluded.y, category_id = excluded.category_id,
                    title = excluded.title, body = excluded.body,
                    wiki_url = excluded.wiki_url, image_url = excluded.image_url,
                    updated_at = {NOW}"
            ))?;
            let mut remember = tx.prepare("INSERT OR IGNORE INTO seed_ids (wiki_id) VALUES (?1)")?;
            for m in &seed.markers {
                let cat = *cat_ids.get(m.category.as_str()).ok_or_else(|| {
                    Error::Invalid(format!("marker {} has unknown category {}", m.wiki_id, m.category))
                })?;
                upsert.execute(params![
                    m.x, m.y, cat, m.title, m.description, m.wiki_id, m.wiki_url, m.image_url
                ])?;
                remember.execute([&m.wiki_id])?;
                report.upserted += 1;
            }
        }
        report.removed = tx.execute(
            "DELETE FROM pins WHERE wiki_id IS NOT NULL
               AND wiki_id NOT IN (SELECT wiki_id FROM seed_ids)
               AND found = 0 AND user_note = ''",
            [],
        )?;
        tx.execute_batch("DELETE FROM seed_ids;")?;
        tx.commit()?;
        Ok(report)
    }

    /// Applies seed JSON unless this exact file was applied before. Returns
    /// `None` when nothing changed.
    pub fn apply_seed_json_if_changed(&mut self, json: &str) -> Result<Option<ImportReport>> {
        let hash = format!("{:016x}", fnv1a64(json.as_bytes()));
        if self.get_setting(SEED_HASH_KEY)?.as_deref() == Some(hash.as_str()) {
            return Ok(None);
        }
        let seed: Seed = serde_json::from_str(json)?;
        let report = self.apply_seed(&seed)?;
        self.set_setting(SEED_HASH_KEY, &hash)?;
        Ok(Some(report))
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn wiki_pin_count(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM pins WHERE wiki_id IS NOT NULL", [], |r| r.get(0))?)
    }

    // ---- backup -----------------------------------------------------------

    pub fn export_progress(&self) -> Result<ProgressExport> {
        let found = self
            .conn
            .prepare("SELECT wiki_id FROM pins WHERE wiki_id IS NOT NULL AND found = 1 ORDER BY wiki_id")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let notes = self
            .conn
            .prepare(
                "SELECT wiki_id, user_note FROM pins
                 WHERE wiki_id IS NOT NULL AND user_note <> '' ORDER BY wiki_id",
            )?
            .query_map([], |r| Ok(WikiNote { wiki_id: r.get(0)?, note: r.get(1)? }))?
            .collect::<rusqlite::Result<_>>()?;
        let user_pins = self
            .conn
            .prepare(
                "SELECT p.x, p.y, c.key, p.title, p.body, p.found, p.user_note
                 FROM pins p LEFT JOIN categories c ON c.id = p.category_id
                 WHERE p.wiki_id IS NULL ORDER BY p.id",
            )?
            .query_map([], |r| {
                Ok(ExportedUserPin {
                    x: r.get(0)?,
                    y: r.get(1)?,
                    category: r.get(2)?,
                    title: r.get(3)?,
                    body: r.get(4)?,
                    found: r.get(5)?,
                    user_note: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ProgressExport { version: 1, found, notes, user_pins })
    }

    /// Merges a backup into this database. It only adds: found flags are set,
    /// never cleared, and a user pin that already exists (same title and spot)
    /// is not added twice.
    pub fn import_progress(&mut self, data: &ProgressExport) -> Result<ProgressImportReport> {
        if data.version != 1 {
            return Err(Error::Invalid(format!("unsupported backup version {}", data.version)));
        }
        let tx = self.conn.transaction()?;
        let mut report = ProgressImportReport::default();
        let unknown = |id: &str, report: &mut ProgressImportReport| {
            if !report.unknown_wiki_ids.iter().any(|u| u == id) {
                report.unknown_wiki_ids.push(id.to_string());
            }
        };
        for id in &data.found {
            let n = tx.execute(
                &format!("UPDATE pins SET found = 1, updated_at = {NOW} WHERE wiki_id = ?1 AND found = 0"),
                [id],
            )?;
            report.found_marked += n;
            if n == 0 && !wiki_id_exists(&tx, id)? {
                unknown(id, &mut report);
            }
        }
        for n in &data.notes {
            let changed = tx.execute(
                &format!("UPDATE pins SET user_note = ?2, updated_at = {NOW} WHERE wiki_id = ?1"),
                params![n.wiki_id, n.note],
            )?;
            if changed == 0 {
                unknown(&n.wiki_id, &mut report);
            } else {
                report.notes_set += 1;
            }
        }
        for p in &data.user_pins {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM pins WHERE wiki_id IS NULL
                   AND title = ?1 AND abs(x - ?2) < 0.01 AND abs(y - ?3) < 0.01)",
                params![p.title, p.x, p.y],
                |r| r.get(0),
            )?;
            if exists {
                continue;
            }
            let cat: Option<i64> = match &p.category {
                Some(key) => tx
                    .query_row("SELECT id FROM categories WHERE key = ?1", [key], |r| r.get(0))
                    .optional()?,
                None => None,
            };
            tx.execute(
                "INSERT INTO pins (x, y, category_id, title, body, found, user_note)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![p.x, p.y, cat, p.title, p.body, p.found, p.user_note],
            )?;
            report.user_pins_added += 1;
        }
        tx.commit()?;
        Ok(report)
    }
}

/// Stable across Rust versions, unlike `DefaultHasher`.
fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

fn wiki_id_exists(conn: &Connection, id: &str) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM pins WHERE wiki_id = ?1)", [id], |r| r.get(0))?)
}

fn validate_title(t: &str) -> Result<()> {
    if t.trim().is_empty() {
        return Err(Error::Invalid("title must not be empty".into()));
    }
    Ok(())
}

fn validate_coords(x: f64, y: f64) -> Result<()> {
    let ok = |v: f64| v.is_finite() && (0.0..=crate::WORLD_SIZE).contains(&v);
    if !ok(x) || !ok(y) {
        return Err(Error::Invalid(format!("position ({x}, {y}) is outside the map")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::{SeedCategory, SeedMarker};

    fn seed(markers: &[(&str, f64, &str)]) -> Seed {
        Seed {
            source: "test".into(),
            license: "test".into(),
            categories: vec![SeedCategory {
                key: "LoreGeneral".into(),
                name: "Lore: General".into(),
                kind: "lore".into(),
                color: "#e0b04a".into(),
                icon: None,
                collectible: true,
                default_visible: true,
            }],
            markers: markers
                .iter()
                .map(|(id, x, title)| SeedMarker {
                    wiki_id: (*id).into(),
                    category: "LoreGeneral".into(),
                    x: *x,
                    y: 100.0,
                    title: (*title).into(),
                    description: String::new(),
                    wiki_url: None,
                    image_url: None,
                })
                .collect(),
        }
    }

    fn pin_by_wiki_id(db: &Db, id: &str) -> Option<Pin> {
        db.list_pins().unwrap().into_iter().find(|p| p.wiki_id.as_deref() == Some(id))
    }

    #[test]
    fn migrates_fresh_and_reopens() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.schema_version().unwrap(), MIGRATIONS.len() as i64);
        let cats = db.list_categories().unwrap();
        assert_eq!(cats[0].key, "user");
    }

    #[test]
    fn migration_is_idempotent_on_disk() {
        let dir = std::env::temp_dir().join(format!("ens-core-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pins.sqlite");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            db.create_pin(&NewPin { x: 1.0, y: 2.0, category_id: None, title: "a".into(), body: "".into() })
                .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.list_pins().unwrap().len(), 1);
        drop(db);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn user_pin_crud() {
        let db = Db::open_in_memory().unwrap();
        let user_cat = db.list_categories().unwrap()[0].id;
        let p = db
            .create_pin(&NewPin {
                x: 10.0,
                y: 20.0,
                category_id: Some(user_cat),
                title: "  Chest ".into(),
                body: "behind the waterfall".into(),
            })
            .unwrap();
        assert_eq!(p.title, "Chest");
        let p = db
            .update_pin(p.id, &PinPatch { title: Some("Big chest".into()), ..Default::default() })
            .unwrap();
        assert_eq!(p.title, "Big chest");
        assert_eq!(p.body, "behind the waterfall");
        assert_eq!((p.x, p.y), (10.0, 20.0));
        db.delete_pin(p.id).unwrap();
        assert!(matches!(db.get_pin(p.id), Err(Error::PinNotFound(_))));
    }

    #[test]
    fn rejects_bad_input() {
        let db = Db::open_in_memory().unwrap();
        let bad_title = NewPin { x: 1.0, y: 1.0, category_id: None, title: " ".into(), body: "".into() };
        assert!(matches!(db.create_pin(&bad_title), Err(Error::Invalid(_))));
        let off_map = NewPin { x: -5.0, y: 1.0, category_id: None, title: "x".into(), body: "".into() };
        assert!(matches!(db.create_pin(&off_map), Err(Error::Invalid(_))));
    }

    #[test]
    fn wiki_pins_are_read_only_except_progress() {
        let mut db = Db::open_in_memory().unwrap();
        db.apply_seed(&seed(&[("LoreGeneral/A", 5.0, "A")])).unwrap();
        let p = pin_by_wiki_id(&db, "LoreGeneral/A").unwrap();
        assert!(matches!(db.delete_pin(p.id), Err(Error::WikiPinReadOnly(_))));
        assert!(matches!(
            db.update_pin(p.id, &PinPatch { title: Some("x".into()), ..Default::default() }),
            Err(Error::WikiPinReadOnly(_))
        ));
        assert!(db.set_found(p.id, true).unwrap().found);
        assert_eq!(db.set_user_note(p.id, "got it").unwrap().user_note, "got it");
    }

    #[test]
    fn reseed_keeps_progress_and_prunes_untouched() {
        let mut db = Db::open_in_memory().unwrap();
        let r = db
            .apply_seed(&seed(&[("L/A", 5.0, "A"), ("L/B", 6.0, "B"), ("L/C", 7.0, "C"), ("L/D", 8.0, "D")]))
            .unwrap();
        assert_eq!(r, ImportReport { categories: 1, upserted: 4, removed: 0 });
        let a = pin_by_wiki_id(&db, "L/A").unwrap();
        let c = pin_by_wiki_id(&db, "L/C").unwrap();
        db.set_found(a.id, true).unwrap();
        db.set_user_note(c.id, "check later").unwrap();

        // A moves and is renamed; B, C and D disappear from the wiki.
        let r = db.apply_seed(&seed(&[("L/A", 50.0, "A renamed")])).unwrap();
        assert_eq!(r.removed, 2, "B and D had no progress and go away");

        let a2 = pin_by_wiki_id(&db, "L/A").unwrap();
        assert_eq!(a2.id, a.id);
        assert!(a2.found);
        assert_eq!((a2.x, a2.title.as_str()), (50.0, "A renamed"));
        assert!(pin_by_wiki_id(&db, "L/B").is_none());
        assert_eq!(pin_by_wiki_id(&db, "L/C").unwrap().user_note, "check later");
        assert_eq!(db.wiki_pin_count().unwrap(), 2);
    }

    #[test]
    fn progress_counts_per_category() {
        let mut db = Db::open_in_memory().unwrap();
        db.apply_seed(&seed(&[("L/A", 5.0, "A"), ("L/B", 6.0, "B")])).unwrap();
        let a = pin_by_wiki_id(&db, "L/A").unwrap();
        db.set_found(a.id, true).unwrap();
        let prog = db.progress().unwrap();
        assert_eq!(prog, vec![Progress { category_id: a.category_id.unwrap(), total: 2, found: 1 }]);
    }

    #[test]
    fn export_import_round_trip() {
        let markers = [("L/A", 5.0, "A"), ("L/B", 6.0, "B")];
        let mut src = Db::open_in_memory().unwrap();
        src.apply_seed(&seed(&markers)).unwrap();
        let a = pin_by_wiki_id(&src, "L/A").unwrap();
        src.set_found(a.id, true).unwrap();
        src.set_user_note(pin_by_wiki_id(&src, "L/B").unwrap().id, "maybe upstairs").unwrap();
        let user_cat = src.list_categories().unwrap()[0].id;
        src.create_pin(&NewPin { x: 1.0, y: 2.0, category_id: Some(user_cat), title: "Base".into(), body: "home".into() })
            .unwrap();
        let backup = src.export_progress().unwrap();

        // Through JSON, as the app does.
        let backup: ProgressExport = serde_json::from_str(&serde_json::to_string(&backup).unwrap()).unwrap();

        let mut dst = Db::open_in_memory().unwrap();
        dst.apply_seed(&seed(&markers)).unwrap();
        let r = dst.import_progress(&backup).unwrap();
        assert_eq!(r.found_marked, 1);
        assert_eq!(r.notes_set, 1);
        assert_eq!(r.user_pins_added, 1);
        assert!(r.unknown_wiki_ids.is_empty());
        assert_eq!(dst.export_progress().unwrap(), backup);

        // Importing again adds nothing.
        let r = dst.import_progress(&backup).unwrap();
        assert_eq!((r.found_marked, r.user_pins_added), (0, 0));
    }

    #[test]
    fn seed_json_applies_only_when_changed() {
        let mut db = Db::open_in_memory().unwrap();
        let json = serde_json::to_string(&seed(&[("L/A", 5.0, "A")])).unwrap();
        assert_eq!(db.apply_seed_json_if_changed(&json).unwrap().unwrap().upserted, 1);
        assert!(db.apply_seed_json_if_changed(&json).unwrap().is_none());
        let json2 = serde_json::to_string(&seed(&[("L/A", 5.0, "A"), ("L/B", 6.0, "B")])).unwrap();
        assert_eq!(db.apply_seed_json_if_changed(&json2).unwrap().unwrap().upserted, 2);
    }

    #[test]
    fn settings_round_trip() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.get_setting("k").unwrap(), None);
        db.set_setting("k", "1").unwrap();
        db.set_setting("k", "2").unwrap();
        assert_eq!(db.get_setting("k").unwrap().as_deref(), Some("2"));
    }

    #[test]
    fn import_reports_unknown_wiki_ids() {
        let mut db = Db::open_in_memory().unwrap();
        let backup = ProgressExport {
            version: 1,
            found: vec!["L/Gone".into()],
            notes: vec![],
            user_pins: vec![],
        };
        let r = db.import_progress(&backup).unwrap();
        assert_eq!(r.unknown_wiki_ids, vec!["L/Gone".to_string()]);
    }
}
