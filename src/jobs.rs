use crate::*;
use anyhow::Result;
use catalog::{Facets, Page, Progress};
use eframe::egui::{ColorImage, TextureHandle, TextureOptions};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
};

type Key = (i64, u64, bool);
fn cache_key(asset: &Asset, full: bool) -> Key {
    let digest = asset
        .hash
        .get(..16)
        .and_then(|v| u64::from_str_radix(v, 16).ok());
    (asset.id, digest.unwrap_or(asset.modified as u64), full)
}
struct Work(Key, PathBuf);
struct Entry {
    texture: Option<TextureHandle>,
    last: u64,
    bytes: usize,
}
pub struct Cache {
    tx: SyncSender<Work>,
    preview: SyncSender<Work>,
    rx: Receiver<(Key, Option<ColorImage>)>,
    map: HashMap<Key, Entry>,
    pending: HashSet<Key>,
    tick: u64,
    bytes: usize,
}
fn decode(path: &Path, full: bool, limit: u32) -> Result<ColorImage> {
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(400 * 1024 * 1024);
    limits.max_image_width = Some(32768);
    limits.max_image_height = Some(32768);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let orientation = image::ImageDecoder::orientation(&mut decoder)
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    let side = if full { 4096 } else { 480 }.min(limit);
    if img.width().max(img.height()) > side {
        img = img.thumbnail(side, side);
    }
    let rgba = img.into_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as _, rgba.height() as _],
        &rgba,
    ))
}
impl Cache {
    pub fn new(ctx: &Context, cat: &Catalog) -> Self {
        let (tx, incoming) = mpsc::sync_channel::<Work>(32);
        let (done, rx) = mpsc::sync_channel(8);
        // An original must not wait behind a screenful of slow shell thumbnails.
        let (preview, priority) = mpsc::sync_channel::<Work>(2);
        let limit = ctx.input(|i| i.max_texture_side) as u32;
        let priority = Arc::new(Mutex::new(priority));
        let incoming = Arc::new(Mutex::new(incoming));
        for queue in [&incoming, &incoming, &incoming, &priority] {
            let (cat, ctx, incoming, done) =
                (cat.clone(), ctx.clone(), queue.clone(), done.clone());
            std::thread::spawn(move || {
                loop {
                    let work = incoming.lock().unwrap().recv();
                    let Ok(Work(key, path)) = work else { break };
                    let result = if key.2 {
                        decode(&path, true, limit)
                    } else {
                        cat.thumbnail(key.0).and_then(|p| decode(&p, false, limit))
                    };
                    if done.send((key, result.ok())).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self {
            tx,
            preview,
            rx,
            map: HashMap::new(),
            pending: HashSet::new(),
            tick: 0,
            bytes: 0,
        }
    }
    pub fn poll(&mut self, ctx: &Context) {
        while let Ok((k, img)) = self.rx.try_recv() {
            self.pending.remove(&k);
            let bytes = img.as_ref().map_or(0, |i| i.pixels.len() * 4);
            let texture =
                img.map(|i| ctx.load_texture(format!("{k:?}"), i, TextureOptions::LINEAR));
            self.bytes += bytes;
            self.tick += 1;
            self.map.insert(
                k,
                Entry {
                    texture,
                    bytes,
                    last: self.tick,
                },
            );
            while self.map.len() > 640 || self.bytes > 160 * 1024 * 1024 {
                let Some(old) = self.map.iter().min_by_key(|(_, e)| e.last).map(|(k, _)| *k) else {
                    break;
                };
                self.bytes -= self.map.remove(&old).unwrap().bytes;
            }
        }
    }
    pub fn get(&mut self, a: &Asset, full: bool) -> Option<TextureHandle> {
        let key = cache_key(a, full);
        self.tick += 1;
        if let Some(v) = self.map.get_mut(&key) {
            v.last = self.tick;
            return v.texture.clone();
        }
        let tx = if full { &self.preview } else { &self.tx };
        if !self.pending.contains(&key) && tx.try_send(Work(key, a.path.clone())).is_ok() {
            self.pending.insert(key);
        }
        None
    }
    pub fn pending(&self, a: &Asset) -> bool {
        self.pending.contains(&cache_key(a, false)) || self.pending.contains(&cache_key(a, true))
    }
}

#[derive(Default)]
pub struct Results {
    pub page: Page,
    pub facets: Facets,
    pub libs: Vec<Library>,
    pub error: Option<String>,
    pub reset_scroll: bool,
    key: String,
    revision: u64,
    next: Option<Instant>,
    last: Option<Instant>,
    rx: Option<Receiver<Result<Snapshot>>>,
}
struct Snapshot {
    page: Page,
    sidebar: Option<(Vec<Library>, Facets)>,
    key: String,
    revision: u64,
}
impl Results {
    pub fn committed(&mut self) {
        self.rx = None;
        self.next = Some(Instant::now());
        self.error = None;
    }
    pub fn loading(&self) -> bool {
        self.rx.is_some() || self.next.is_some()
    }
    pub fn refresh(&mut self) {
        self.revision = 0;
        self.key.clear();
        self.error = None;
    }
    pub fn poll(&mut self, ctx: &Context, cat: &Catalog, q: &Query) -> bool {
        let key = serde_json::to_string(q).unwrap_or_default();
        let mut updated = false;
        if let Some(rx) = self.rx.as_ref() {
            match rx.try_recv() {
                Ok(Ok(snap)) => {
                    self.rx = None;
                    if snap.key == key {
                        self.reset_scroll |= key != self.key;
                        self.key = snap.key;
                        self.revision = snap.revision;
                        self.page = snap.page;
                        if let Some((libs, facets)) = snap.sidebar {
                            self.libs = libs;
                            self.facets = facets;
                        }
                        self.error = None;
                        updated = true;
                    }
                }
                Ok(Err(e)) => {
                    self.rx = None;
                    self.error = Some(e.to_string());
                    delivery::record_failure(delivery::Area::Catalog);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.rx = None;
                    self.error = Some("Catalog worker interrupted".into());
                }
                _ => {}
            }
        }
        if self.key == key && self.revision == cat.revision() {
            self.next = None;
        }
        let now = Instant::now();
        let rev = cat.revision();
        if self.rx.is_none() && self.error.is_none() && (self.key != key || self.revision != rev) {
            let due = self.next.unwrap_or_else(|| {
                if self.key == key {
                    self.last.unwrap_or(now) + Duration::from_millis(600)
                } else {
                    now
                }
            });
            if now < due {
                ctx.request_repaint_after(due - now);
                return updated;
            }
            self.next = None;
            let (tx, rx) = mpsc::channel();
            self.rx = Some(rx);
            self.last = Some(now);
            let (cat, q, ctx) = (cat.clone(), q.clone(), ctx.clone());
            let sidebar = rev != self.revision
                || self.key.is_empty()
                || serde_json::from_str::<Query>(&self.key)
                    .is_ok_and(|old| old.libraries != q.libraries);
            std::thread::spawn(move || {
                let r = (|| {
                    Ok(Snapshot {
                        page: cat.query(&q)?,
                        sidebar: if sidebar {
                            Some((cat.libraries()?, cat.facets(&q.libraries)?))
                        } else {
                            None
                        },
                        key,
                        revision: rev,
                    })
                })();
                let _ = tx.send(r);
                ctx.request_repaint();
            });
        }
        updated
    }
    pub fn debounce(&mut self) {
        self.next = Some(Instant::now() + Duration::from_millis(220));
    }
}

struct ImportJob {
    id: i64,
    paths: Vec<PathBuf>,
    copy: bool,
}
struct Running {
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Progress>>,
    rx: Receiver<Result<Progress>>,
}
#[derive(Default)]
pub struct Importer {
    jobs: VecDeque<ImportJob>,
    running: Option<Running>,
    pub summary: Option<(String, bool)>,
    pub elapsed: Option<Instant>,
}
impl Importer {
    pub fn busy(&self) -> bool {
        self.running.is_some() || !self.jobs.is_empty()
    }
    pub fn add(&mut self, id: i64, paths: Vec<PathBuf>, copy: bool) {
        self.jobs.push_back(ImportJob { id, paths, copy });
        self.summary = None;
    }
    pub fn cancel(&mut self) {
        self.jobs.clear();
        if let Some(r) = &self.running {
            r.cancel.store(true, Ordering::Release);
        }
    }
    pub fn state(&self) -> Option<Progress> {
        self.running
            .as_ref()
            .map(|r| r.progress.lock().unwrap().clone())
    }
    pub fn poll(&mut self, ctx: &Context, cat: &Catalog, en: bool) {
        if let Some(r) = &self.running {
            let res = match r.rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(120));
                    return;
                }
                Err(_) => Err(anyhow::anyhow!("Import interrupted")),
                Ok(v) => v,
            };
            let stopped = r.cancel.load(Ordering::Acquire);
            let summary = match res {
                Ok(p) => (
                    format!(
                        "{}  {} {}   ·   {} {}   ·   {} {}",
                        if stopped {
                            tr(en, "已取消", "Cancelled")
                        } else {
                            tr(en, "导入完成", "Import complete")
                        },
                        p.done,
                        tr(en, "已处理", "processed"),
                        p.skipped,
                        tr(en, "跳过", "skipped"),
                        p.failed,
                        tr(en, "失败", "failed")
                    ),
                    p.failed > 0,
                ),
                Err(e) => (e.to_string(), true),
            };
            if summary.1 {
                delivery::record_failure(delivery::Area::Import);
            }
            self.summary = Some(summary);
            self.elapsed = Some(Instant::now());
            self.running = None;
        }
        if let Some(j) = self.jobs.pop_front() {
            let (tx, rx) = mpsc::channel();
            let cancel = Arc::new(AtomicBool::new(false));
            let progress = Arc::new(Mutex::new(Progress::default()));
            self.running = Some(Running {
                cancel: cancel.clone(),
                progress: progress.clone(),
                rx,
            });
            let (ctx, cat) = (ctx.clone(), cat.clone());
            std::thread::spawn(move || {
                let r = cat.import(j.id, &j.paths, j.copy, |p| {
                    *progress.lock().unwrap() = p.clone();
                    !cancel.load(Ordering::Acquire)
                });
                let _ = tx.send(r);
                ctx.request_repaint();
            });
        }
    }
}
