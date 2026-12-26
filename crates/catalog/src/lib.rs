//! Local, non-destructive asset catalog shared by the desktop, LAN and Agent clients.
mod library_format;
mod import;
mod query;

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::Duration,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Library {
    pub id: i64,
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Asset {
    pub id: i64,
    pub library_id: i64,
    pub name: String,
    pub path: PathBuf,
    pub kind: String,
    pub ext: String,
    pub size: u64,
    pub modified: i64,
    pub added: i64,
    pub width: u32,
    pub height: u32,
    pub duration: f64,
    pub color: String,
    pub tags: Vec<String>,
    pub rating: u8,
    pub note: String,
    pub favorite: bool,
    pub trashed: bool,
    pub folder: String,
    pub url: String,
    pub hash: String,
    pub revision: i64,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Patch {
    pub name: Option<String>,
    pub tags: Option<Vec<String>>,
    pub add_tags: Vec<String>,
    pub remove_tags: Vec<String>,
    pub rating: Option<u8>,
    pub note: Option<String>,
    pub favorite: Option<bool>,
    pub trashed: Option<bool>,
    pub folder: Option<String>,
    pub url: Option<String>,
    pub expected_revision: Option<i64>,
    /// Per-item snapshot for local batch confirmation and undo.
    #[serde(skip)]
    pub expected_revisions: std::collections::HashMap<i64, i64>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Query {
    pub libraries: Vec<i64>,
    pub text: String,
    pub kind: String,
    pub tag: String,
    pub folder: String,
    pub ext: String,
    pub min_rating: u8,
    pub favorites: bool,
    pub trashed: bool,
    pub untagged: bool,
    pub duplicates: bool,
    pub color: String,
    pub sort: String,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Page {
    pub items: Vec<Asset>,
    pub total: usize,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Facets {
    pub tags: Vec<(String, usize)>,
    pub folders: Vec<(String, usize)>,
    pub kinds: Vec<(String, usize)>,
    pub all: usize,
    pub favorites: usize,
    pub trashed: usize,
    pub untagged: usize,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Progress {
    pub done: usize,
    pub skipped: usize,
    pub failed: usize,
    pub current: String,
}

#[derive(Clone)]
pub struct Catalog(Arc<Inner>);

struct Inner {
    dir: PathBuf,
    writer: Mutex<Connection>,
    readers: Vec<Mutex<Connection>>,
    next_reader: AtomicUsize,
    revision: AtomicU64,
    previews: [Mutex<()>; 32],
}

fn open_connection(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.execute_batch("PRAGMA foreign_keys=ON;")?;
    Ok(conn)
}

fn as_text(path: &Path) -> Result<&str> {
    path.to_str().context("Invalid path encoding")
}

fn library(row: &Row<'_>) -> rusqlite::Result<Library> {
    Ok(Library {
        id: row.get("id")?,
        name: row.get("name")?,
        path: row.get::<_, String>("path")?.into(),
    })
}

impl Asset {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        let raw: String = row.get("tags")?;
        let tags = serde_json::from_str(&raw).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(
                row.as_ref().column_index("tags").unwrap_or(0),
                rusqlite::types::Type::Text,
                Box::new(e),
            )
        })?;
        Ok(Self {
            id: row.get("id")?,
            library_id: row.get("library_id")?,
            name: row.get("name")?,
            path: row.get::<_, String>("path")?.into(),
            ext: row.get("ext")?,
            kind: row.get("kind")?,
            size: row.get("size")?,
            modified: row.get("modified")?,
            added: row.get("added")?,
            width: row.get("width")?,
            height: row.get("height")?,
            duration: row.get("duration")?,
            color: row.get("color")?,
            tags,
            rating: row.get("rating")?,
            note: row.get("note")?,
            favorite: row.get("favorite")?,
            trashed: row.get("trashed")?,
            folder: row.get("folder")?,
            url: row.get("url")?,
            hash: row.get("hash")?,
            revision: row.get("revision")?,
        })
    }

    fn searchable(&self, folders: &[String]) -> String {
        // Intentionally leave local file paths out of the LAN search index.
        [
            self.name.as_str(),
            &self.ext,
            &self.note,
            &self.url,
            &self.tags.join("\n"),
            &folders.join("\n"),
        ]
        .join("\n")
        .to_lowercase()
    }
}

fn normalize_tags(tags: Vec<String>) -> Result<Vec<String>> {
    let mut seen = HashSet::new();
    let mut normalized = Vec::new();
    for tag in &tags {
        let tag = tag.trim();
        if tag.is_empty() || !seen.insert(tag.to_lowercase()) {
            continue;
        }
        ensure!(
            tag.chars().count() <= 128 && !tag.contains('\0'),
            "Tag too long or invalid"
        );
        normalized.push(tag.to_owned());
    }
    ensure!(normalized.len() <= 256, "Too many tags");
    Ok(normalized)
}

impl Catalog {
    pub fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let dir = dunce::canonicalize(dir)?;
        let path = dir.join("catalog.sqlite3");
        let writer = open_connection(&path)?;
        let version: u32 = writer.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(
            version <= 1,
            "Catalog requires a newer version of XG Asset Manager"
        );
        writer.execute_batch(include_str!("schema.sql"))?;
        let mut readers = Vec::new();
        for _ in 0..3 {
            let reader = open_connection(&path)?;
            query::register(&reader)?;
            reader.execute_batch("PRAGMA query_only=ON;")?;
            readers.push(Mutex::new(reader));
        }
        Ok(Self(Arc::new(Inner {
            dir,
            writer: Mutex::new(writer),
            readers,
            next_reader: AtomicUsize::new(0),
            revision: AtomicU64::new(1),
            previews: std::array::from_fn(|_| Mutex::new(())),
        })))
    }

    fn read(&self) -> Result<MutexGuard<'_, Connection>> {
        let readers = &self.0.readers;
        let i = self.0.next_reader.fetch_add(1, Ordering::Relaxed) % readers.len();
        for offset in 0..readers.len() {
            if let Ok(conn) = readers[(i + offset) % readers.len()].try_lock() {
                return Ok(conn);
            }
        }
        readers[i]
            .lock()
            .map_err(|_| anyhow::anyhow!("Catalog reader stopped"))
    }

    fn write(&self) -> Result<MutexGuard<'_, Connection>> {
        self.0
            .writer
            .lock()
            .map_err(|_| anyhow::anyhow!("Catalog writer stopped"))
    }

    fn changed(&self) {
        self.0.revision.fetch_add(1, Ordering::Release);
    }

    pub fn revision(&self) -> u64 {
        self.0.revision.load(Ordering::Acquire)
    }

    pub fn libraries(&self) -> Result<Vec<Library>> {
        let conn = self.read()?;
        let mut stmt = conn.prepare_cached("SELECT * FROM libraries ORDER BY id")?;
        Ok(stmt
            .query_map([], library)?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_library(&self, name: &str, path: &Path) -> Result<Library> {
        let path = dunce::canonicalize(path)?;
        ensure!(path.is_dir(), "Choose a library directory");
        let name = name.trim();
        ensure!(
            !name.is_empty() && name.chars().count() <= 255,
            "Invalid library name"
        );
        let mut conn = self.write()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let path = as_text(&path)?;
        tx.execute(
            "INSERT INTO libraries(name,path) VALUES (?,?) ON CONFLICT(path) DO NOTHING",
            [name, path],
        )?;
        let lib = tx.query_row("SELECT * FROM libraries WHERE path=?", [path], library)?;
        tx.commit()?;
        self.changed();
        Ok(lib)
    }

    /// Remove indexes only. Referenced and managed files both survive unlinking.
    pub fn remove_library(&self, id: i64) -> Result<()> {
        let rows = self
            .write()?
            .execute("DELETE FROM libraries WHERE id=?", [id])?;
        ensure!(rows == 1, "Library not found");
        self.changed();
        Ok(())
    }

    pub fn get(&self, id: i64) -> Result<Asset> {
        Ok(self
            .read()?
            .prepare_cached("SELECT * FROM assets WHERE id=?")?
            .query_row([id], Asset::read)?)
    }

    /// All requested edits commit together, or none do on missing/stale assets.
    pub fn patch(&self, ids: &[i64], patch: &Patch) -> Result<()> {
        ensure!(!ids.is_empty(), "No assets selected");
        ensure!(patch.rating.unwrap_or(0) <= 5, "Rating must be 0–5");
        for (v, limit) in [
            (&patch.name, 1024),
            (&patch.note, 65536),
            (&patch.folder, 1024),
            (&patch.url, 8192),
        ] {
            if let Some(s) = v {
                ensure!(
                    s.chars().count() <= limit && !s.contains('\0'),
                    "Invalid metadata length or character"
                );
            }
        }
        let remove: HashSet<_> = patch
            .remove_tags
            .iter()
            .map(|s| s.trim().to_lowercase())
            .collect();
        let mut conn = self.write()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut done = HashSet::new();
        for &id in ids {
            if !done.insert(id) {
                continue;
            }
            let (mut a, raw) = tx
                .prepare_cached("SELECT * FROM assets WHERE id=?")?
                .query_row([id], |row| {
                    Ok((Asset::read(row)?, row.get::<_, String>("folders")?))
                })?;
            if let Some(expected) = patch.expected_revision {
                ensure!(
                    a.revision == expected,
                    "Revision conflict: refresh and try again"
                );
            }
            if !patch.expected_revisions.is_empty() {
                ensure!(
                    patch.expected_revisions.get(&id) == Some(&a.revision),
                    "Revision conflict: refresh and try again"
                );
            }
            if let Some(s) = &patch.name {
                a.name = s.trim().to_owned();
                ensure!(!a.name.is_empty(), "Name must not be empty");
            }
            if let Some(tags) = &patch.tags {
                a.tags.clone_from(tags);
            }
            a.tags.extend_from_slice(&patch.add_tags);
            a.tags
                .retain(|s| !remove.contains(&s.trim().to_lowercase()));
            a.tags = normalize_tags(a.tags)?;
            if let Some(s) = &patch.note {
                a.note.clone_from(s);
            }
            if let Some(s) = &patch.url {
                a.url = s.trim().to_owned();
            }
            let mut folders: Vec<String> = serde_json::from_str(&raw)?;
            if let Some(s) = &patch.folder {
                let new = s.trim().trim_matches('/');
                if a.folder != new {
                    a.folder = new.to_owned();
                    folders = (!new.is_empty())
                        .then(|| a.folder.clone())
                        .into_iter()
                        .collect();
                }
            }
            tx.prepare_cached(
                "UPDATE assets SET name=?,tags=?,rating=?,note=?,favorite=?,trashed=?,
                folder=?,folders=?,url=?,search=?,revision=revision+1 WHERE id=?",
            )?
            .execute(params![
                a.name,
                serde_json::to_string(&a.tags)?,
                patch.rating.unwrap_or(a.rating),
                a.note,
                patch.favorite.unwrap_or(a.favorite),
                patch.trashed.unwrap_or(a.trashed),
                a.folder,
                serde_json::to_string(&folders)?,
                a.url,
                a.searchable(&folders),
                id
            ])?;
        }
        tx.commit()?;
        self.changed();
        Ok(())
    }
}
