use super::{Asset, Catalog, Progress, as_text, library_format};
use anyhow::{Context, Result, ensure};
use rusqlite::{OptionalExtension, params};
use std::{
    fs::{self, File, Metadata},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use walkdir::{DirEntry, WalkDir};

fn kind(ext: &str) -> &'static str {
    match ext {
        "jpg" | "jpeg" | "jpe" | "png" | "gif" | "bmp" | "tif" | "tiff" | "webp" | "avif"
        | "heic" | "heif" | "ico" | "svg" | "psd" | "psb" | "ai" | "dng" | "cr2" | "cr3"
        | "nef" | "arw" | "raf" | "orf" | "rw2" | "exr" | "hdr" | "jxl" | "tga" | "qoi" => "image",
        "mp4" | "mkv" | "m4v" | "mov" | "avi" | "wmv" | "flv" | "webm" | "mts" | "m2ts" | "mpg"
        | "mpeg" | "mxf" | "ts" | "3gp" | "ogv" | "vob" | "rmvb" | "r3d" | "braw" => "video",
        "wav" | "mp3" | "flac" | "ogg" | "oga" | "m4a" | "aac" | "wma" | "aif" | "aiff"
        | "opus" | "amr" | "ape" | "ac3" | "mid" | "midi" => "audio",
        "ttf" | "otf" | "ttc" | "woff" | "woff2" => "font",
        "doc" | "docx" | "ppt" | "pptx" | "xls" | "xlsx" | "pdf" | "txt" | "md" | "csv" | "rtf"
        | "pages" | "key" | "numbers" | "epub" | "srt" | "ass" | "vtt" => "document",
        "zip" | "rar" | "7z" | "tar" | "gz" | "xz" | "bz2" => "archive",
        _ => "other",
    }
}

fn reparse(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.is_symlink()
    }
}

fn visible(entry: &DirEntry, data: &Path) -> bool {
    let path = entry.path();
    let name = entry.file_name().to_string_lossy();
    if entry.path_is_symlink() || (entry.depth() > 0 && (name.starts_with('.') || path == data)) {
        return false;
    }
    if entry.file_type().is_dir() {
        if path == data.join("originals")
            || path == data.join("thumbnails")
            || matches!(
                name.as_ref(),
                "node_modules" | "$RECYCLE.BIN" | "System Volume Information"
            )
        {
            return false;
        }
        if let Some(root) = library_format::root(path)
            && path.parent() == Some(root)
            && name != "images"
        {
            return false;
        }
        return fs::symlink_metadata(path).is_ok_and(|m| !reparse(&m));
    }
    if !entry.file_type().is_file()
        || matches!(
            name.to_ascii_lowercase().as_str(),
            "thumbs.db"
                | "desktop.ini"
                | "catalog.sqlite3"
                | "catalog.sqlite3-shm"
                | "catalog.sqlite3-wal"
        )
    {
        return false;
    }
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if matches!(
        ext.as_str(),
        "exe"
            | "dll"
            | "sys"
            | "com"
            | "scr"
            | "msi"
            | "cmd"
            | "bat"
            | "reg"
            | "vbs"
            | "ps1"
            | "js"
            | "jse"
            | "hta"
            | "jar"
            | "wsf"
            | "sh"
            | "lnk"
            | "url"
            | "command"
            | "desktop"
            | "pif"
            | "scf"
            | "appref-ms"
            | "cpl"
            | "chm"
            | "tmp"
            | "part"
            | "crdownload"
            | "pem"
            | "keychain"
            | "pfx"
            | "p12"
    ) {
        return false;
    }
    if let Some(root) = library_format::root(path) {
        return path.parent().and_then(Path::parent) == Some(root.join("images").as_path())
            && !name.eq_ignore_ascii_case("metadata.json");
    }
    true
}

fn stamp(m: &Metadata) -> Result<i64> {
    let t = m.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default();
    Ok(t.as_nanos().try_into()?)
}

/// Hash and optionally copy in one pass. Publish copies only after the entire
/// source was read. A canceled, interrupted or failed write leaves no partial asset.
fn fingerprint(
    source: &Path,
    managed_dir: Option<&Path>,
    buffer: &mut [u8],
    proceed: &mut impl FnMut() -> bool,
) -> Result<Option<(PathBuf, String)>> {
    let mut file = File::open(source)?;
    let before = file.metadata()?;
    let mut temp = if let Some(dir) = managed_dir {
        fs::create_dir_all(dir)?;
        Some(tempfile::NamedTempFile::new_in(dir)?)
    } else {
        None
    };
    let mut hasher = blake3::Hasher::new();
    let mut count = 0u64;
    let mut next_check = 16 * 1024 * 1024;
    loop {
        let read = file.read(buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        if let Some(temp) = &mut temp {
            temp.write_all(&buffer[..read])?;
        }
        count += read as u64;
        if count >= next_check {
            if !proceed() {
                return Ok(None);
            }
            next_check = count + 16 * 1024 * 1024;
        }
    }
    ensure!(
        count == before.len() && stamp(&before)? == stamp(&fs::metadata(source)?)?,
        "File changed during import"
    );
    let hash = hasher.finalize().to_hex().to_string();
    let mut path = source.to_owned();
    if let (Some(mut temp), Some(dir)) = (temp, managed_dir) {
        let dest = dir.join(&hash);
        fs::create_dir_all(&dest)?;
        ensure!(
            dunce::canonicalize(&dest)? == dest,
            "Invalid managed directory"
        );
        path = dest.join(source.file_name().context("Missing source filename")?);
        temp.flush()?;
        if let Err(e) = temp.persist_noclobber(&path) {
            if e.error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(e.error.into());
            }
            let metadata = fs::symlink_metadata(&path)?;
            ensure!(
                metadata.is_file() && !reparse(&metadata) && metadata.len() == count,
                "Managed file changed"
            );
            let mut existing = blake3::Hasher::new();
            std::io::copy(&mut File::open(&path)?, &mut existing)?;
            ensure!(
                existing.finalize() == hasher.finalize(),
                "Managed file changed"
            );
        }
    }
    Ok(Some((path, hash)))
}

struct Scan {
    library_id: i64,
    root: PathBuf,
    copies: Option<PathBuf>,
    library_format: library_format::Metadata,
    buffer: Vec<u8>,
}

impl Catalog {
    pub fn import(
        &self,
        library_id: i64,
        paths: &[PathBuf],
        copy: bool,
        mut callback: impl FnMut(&Progress) -> bool,
    ) -> Result<Progress> {
        let lib = self
            .libraries()?
            .into_iter()
            .find(|lib| lib.id == library_id)
            .context("Library not found")?;
        let mut scan = Scan {
            library_id,
            root: lib.path,
            copies: copy.then(|| self.0.dir.join("originals").join(library_id.to_string())),
            library_format: Default::default(),
            buffer: vec![0; 256 * 1024],
        };
        let mut progress = Progress::default();
        for requested in paths {
            let input = match dunce::canonicalize(requested) {
                Ok(input) if fs::symlink_metadata(requested).is_ok_and(|m| !reparse(&m)) => input,
                _ => {
                    progress.failed += 1;
                    progress.current = requested.display().to_string();
                    if !callback(&progress) {
                        break;
                    }
                    continue;
                }
            };
            let entries = WalkDir::new(&input)
                .follow_root_links(false)
                .follow_links(false)
                .into_iter()
                .filter_entry(|entry| visible(entry, &self.0.dir));
            for entry in entries {
                match entry {
                    Ok(entry) if entry.file_type().is_dir() => continue,
                    Ok(entry) => {
                        progress.current = entry.file_name().to_string_lossy().into_owned();
                        if !callback(&progress) {
                            return Ok(progress);
                        }
                        match self
                            .index_one(&mut scan, &input, entry.path(), &mut || callback(&progress))
                        {
                            Ok(Some(true)) => progress.done += 1,
                            Ok(Some(false)) => progress.skipped += 1,
                            Ok(None) => return Ok(progress),
                            Err(e) => {
                                progress.failed += 1;
                                progress.current = format!("{}: {e:#}", progress.current);
                            }
                        }
                    }
                    Err(e) => {
                        progress.failed += 1;
                        progress.current = e.to_string();
                    }
                }
                if !callback(&progress) {
                    return Ok(progress);
                }
            }
        }
        Ok(progress)
    }

    fn unchanged(&self, library_id: i64, path: &Path, m: &Metadata) -> Result<bool> {
        let found = self
            .read()?
            .prepare_cached(
                "SELECT 1 FROM assets
            WHERE library_id=? AND path=? AND size=? AND mtime_ns=?",
            )?
            .query_row(
                params![library_id, as_text(path)?, m.len(), stamp(m)?],
                |_| Ok(()),
            )
            .optional()?;
        Ok(found.is_some())
    }

    fn index_one(
        &self,
        scan: &mut Scan,
        input: &Path,
        source: &Path,
        proceed: &mut impl FnMut() -> bool,
    ) -> Result<Option<bool>> {
        let m = fs::symlink_metadata(source)?;
        ensure!(m.is_file() && !reparse(&m), "Unsupported file link");
        if scan.copies.is_none() && self.unchanged(scan.library_id, source, &m)? {
            return Ok(Some(false));
        }
        let ext = source
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let mut a = Asset {
            library_id: scan.library_id,
            name: source
                .file_stem()
                .context("Missing name")?
                .to_string_lossy()
                .into_owned(),
            kind: kind(&ext).to_owned(),
            ext,
            size: m.len(),
            added: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64,
            ..Default::default()
        };
        let folders = if let Some(root) = library_format::root(source) {
            let Some(folders) = scan.library_format.load(root, source, &mut a)? else {
                return Ok(Some(false));
            };
            folders
        } else {
            let parent = source.parent().context("Missing parent directory")?;
            let rel = parent
                .strip_prefix(&scan.root)
                .or_else(|_| parent.strip_prefix(input))
                .unwrap_or(Path::new(""));
            a.folder = rel.to_string_lossy().replace('\\', "/");
            (!a.folder.is_empty())
                .then(|| a.folder.clone())
                .into_iter()
                .collect()
        };
        let Some((path, hash)) =
            fingerprint(source, scan.copies.as_deref(), &mut scan.buffer, proceed)?
        else {
            return Ok(None);
        };
        let meta = fs::metadata(&path)?;
        if scan.copies.is_some() && self.unchanged(scan.library_id, &path, &meta)? {
            return Ok(Some(false));
        }
        ensure!(meta.len() == a.size, "File changed during import");
        a.path = path;
        a.hash = hash;
        a.modified = stamp(&meta)? / 1_000_000_000;
        // Keep unfamiliar codecs searchable even if the OS cannot inspect them.
        if ((a.width == 0 && a.kind == "image")
            || (a.duration == 0.0 && matches!(a.kind.as_str(), "audio" | "video")))
            && let Ok(info) = media::info(&a.path)
        {
            a.width = info.width;
            a.height = info.height;
            a.duration = info.duration;
        }
        // No long-lived database lock while reading files or calling decoders.
        // Rescanning refreshes file properties, never the user's annotations.
        let count = self.write()?.prepare_cached(
            "INSERT INTO assets(library_id,path,name,ext,kind,size,modified,mtime_ns,added,hash,
             width,height,duration,color,tags,folders,rating,note,favorite,trashed,folder,url,search)
             VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,0,0,?,?,?)
             ON CONFLICT(library_id,path) DO UPDATE SET size=excluded.size,modified=excluded.modified,
             mtime_ns=excluded.mtime_ns,hash=excluded.hash,width=excluded.width,height=excluded.height,
             duration=excluded.duration,color=CASE WHEN assets.hash=excluded.hash THEN assets.color ELSE excluded.color END,
             revision=assets.revision+1
             WHERE assets.mtime_ns<>excluded.mtime_ns OR assets.hash<>excluded.hash"
        )?.execute(params![a.library_id,as_text(&a.path)?,a.name,a.ext,a.kind,a.size,a.modified,stamp(&meta)?,a.added,a.hash,
                a.width,a.height,a.duration,a.color,serde_json::to_string(&a.tags)?,serde_json::to_string(&folders)?,
                a.rating,a.note,a.folder,a.url,a.searchable(&folders)])?;
        if count > 0 {
            self.changed();
        }
        Ok(Some(count > 0))
    }

    pub fn thumbnail(&self, id: i64) -> Result<PathBuf> {
        let locks: &[Mutex<()>] = &self.0.previews;
        let _guard = locks[id as usize % locks.len()]
            .lock()
            .map_err(|_| anyhow::anyhow!("Thumbnail task stopped"))?;
        let a = self.get(id)?;
        ensure!(
            a.hash.len() == 64 && a.hash.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid media fingerprint"
        );
        let output = self
            .0
            .dir
            .join("thumbnails")
            .join(&a.hash[..2])
            .join(format!("{}-{}.jpg", a.hash, id));
        if output.is_file() && !a.color.is_empty() {
            return Ok(output);
        }
        let current = fs::symlink_metadata(&a.path)?;
        ensure!(
            current.is_file()
                && !reparse(&current)
                && dunce::canonicalize(&a.path)? == a.path
                && self.unchanged(a.library_id, &a.path, &current)?,
            "File changed. Rescan the library."
        );
        let color = media::thumbnail(&a.path, &output, 512)?;
        if a.color.is_empty() && !color.is_empty() {
            let rows = self.write()?.execute(
                "UPDATE assets SET color=? WHERE id=? AND hash=? AND color=''",
                params![color, id, a.hash],
            )?;
            if rows > 0 {
                self.changed();
            }
        }
        Ok(output)
    }
}
