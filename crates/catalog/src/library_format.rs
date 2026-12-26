//! Read-only .library metadata adapter. Never build filesystem paths from external JSON.
use super::{Asset, normalize_tags};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

pub(super) fn root(path: &Path) -> Option<&Path> {
    path.ancestors().find(|p| {
        p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("library"))
    })
}

fn read_json(path: &Path, limit: u64) -> Result<Value> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_file() && metadata.len() <= limit,
        "Invalid .library metadata file"
    );
    let data = fs::read(path)?;
    Ok(serde_json::from_slice(
        data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&data),
    )?)
}

fn is_locked(v: &Value) -> bool {
    match &v["password"] {
        Value::Null | Value::Bool(false) => false,
        Value::String(s) if s.is_empty() => false,
        _ => true,
    }
}

type Folders = HashMap<String, String>;

fn index_folders(items: &[Value], prefix: &str, index: &mut Folders) {
    for folder in items {
        if is_locked(folder) || folder["isDeleted"] == true {
            continue;
        }
        let (Some(id), Some(name)) = (folder["id"].as_str(), folder["name"].as_str()) else {
            continue;
        };
        let name = name.replace('/', "／");
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        index.insert(id.to_owned(), path.clone());
        if let Some(children) = folder["children"].as_array() {
            index_folders(children, &path, index);
        }
    }
}

fn palette(meta: &Value) -> Option<String> {
    let values = meta["palettes"][0]["color"].as_array()?;
    let [r, g, b] = values.as_slice() else {
        return None;
    };
    let byte = |v: &Value| u8::try_from(v.as_u64()?).ok();
    Some(format!("#{:02x}{:02x}{:02x}", byte(r)?, byte(g)?, byte(b)?))
}

#[derive(Default)]
pub(super) struct Metadata(HashMap<PathBuf, Folders>);

impl Metadata {
    pub fn load(
        &mut self,
        root: &Path,
        path: &Path,
        asset: &mut Asset,
    ) -> Result<Option<Vec<String>>> {
        let dir = path.parent().context("Missing .library item directory")?;
        if !dir
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("info"))
            || dir.parent() != Some(root.join("images").as_path())
            || path
                .file_name()
                .is_some_and(|s| s.eq_ignore_ascii_case("metadata.json"))
        {
            return Ok(None);
        }
        if !self.0.contains_key(root) {
            let meta = read_json(&root.join("metadata.json"), 64 * 1024 * 1024)?;
            ensure!(!is_locked(&meta), "Protected .library library");
            let mut folders = Folders::new();
            let raw = meta["folders"]
                .as_array()
                .context("Missing .library folders")?;
            index_folders(raw, "", &mut folders);
            self.0.insert(root.to_owned(), folders);
        }
        let meta = read_json(&dir.join("metadata.json"), 4 * 1024 * 1024)?;
        if meta["isDeleted"] == true
            || is_locked(&meta)
            || !meta["ext"]
                .as_str()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(&asset.ext))
        {
            return Ok(None);
        }
        let name = meta["name"]
            .as_str()
            .context("Missing .library asset name")?;
        if !asset.name.eq_ignore_ascii_case(name)
            && (asset.name.ends_with("_thumbnail")
                || asset.name.ends_with("_preview")
                || meta["size"].as_u64() != Some(asset.size))
        {
            return Ok(None);
        }
        let mut folders = Vec::new();
        // Missing memberships can refer to password-protected ancestors. Fail closed.
        for value in meta["folders"]
            .as_array()
            .context("Missing .library folder membership")?
        {
            let Some(folder) = value.as_str().and_then(|id| self.0[root].get(id)) else {
                return Ok(None);
            };
            if !folders.contains(folder) {
                folders.push(folder.clone());
            }
        }
        if !name.trim().is_empty() {
            asset.name = name.to_owned();
        }
        asset.folder = folders.first().cloned().unwrap_or_default();
        if let Some(tags) = meta["tags"].as_array() {
            asset.tags = normalize_tags(
                tags.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
            )?;
        }
        asset.url = meta["url"].as_str().unwrap_or_default().to_owned();
        asset.note = meta["annotation"].as_str().unwrap_or_default().to_owned();
        asset.rating = meta["star"]
            .as_u64()
            .or_else(|| meta["rating"].as_u64())
            .unwrap_or_default()
            .min(5) as u8;
        asset.width = u32::try_from(meta["width"].as_u64().unwrap_or_default())?;
        asset.height = u32::try_from(meta["height"].as_u64().unwrap_or_default())?;
        asset.duration = meta["duration"].as_f64().unwrap_or_default().max(0.0);
        asset.color = palette(&meta).unwrap_or_default();
        if let Some(t) = meta["btime"].as_i64().filter(|t| *t > 0) {
            asset.added = if t > 100_000_000_000 { t / 1000 } else { t };
        }
        Ok(Some(folders))
    }
}
