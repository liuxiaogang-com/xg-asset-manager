#![cfg_attr(windows, windows_subsystem = "windows")]

mod animation;
mod arrangement;
mod browser;
#[cfg(feature = "capture")]
mod capture;
mod gallery;
mod inspector;
mod jobs;
mod share;
mod style;

use anyhow::{Context as _, Result};
use arrangement::Arrangement;
use browser::Browser;
use catalog::{Asset, Catalog, Library, Patch, Query};
use eframe::egui::{self, Context, ViewportBuilder, ViewportCommand, ViewportId};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use style::*;

const PRODUCT: &str = "XG素材管理";
const APP_ID: &str = "com.liuxiaogang.xgassets";
const ICON: &[u8] = include_bytes!("../assets/icon.png");

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    en: bool,
    copy: bool,
    saved: Vec<(String, Query)>,
    sharing: server::Config,
    serve: bool,
    thumb: f32,
    // Read the legacy toggle when upgrading 0.1.0 profiles.
    list: bool,
    view: Arrangement,
    hover_off: bool,
    silent_audio: bool,
    video_sound: bool,
    watched: Vec<i64>,
}

struct WatchedFolder {
    lib: Library,
    watch: platform::Watch,
    due: Option<Instant>,
}

struct Shared {
    dir: PathBuf,
    cat: Catalog,
    prefs: Preferences,
    cache: jobs::Cache,
    imports: jobs::Importer,
    service: Option<server::Server>,
    logo: egui::TextureHandle,
    open: Option<Query>,
    open_asset: Option<i64>,
    notice: Option<(String, bool, Instant)>,
    last_drag: Option<Instant>,
    watches: Vec<WatchedFolder>,
    _lock: fs::File,
}
impl Shared {
    fn new(ctx: &Context, dir: PathBuf, lock: fs::File) -> Result<Self> {
        fs::create_dir_all(&dir)?;
        let cat = Catalog::open(&dir)?;
        let path = dir.join("preferences.json");
        let mut prefs: Preferences = if path.exists() {
            serde_json::from_slice(&fs::read(path)?)?
        } else {
            Preferences::default()
        };
        if prefs.thumb < 90. {
            prefs.thumb = 174.;
        }
        let logo =
            eframe::icon_data::from_png_bytes(ICON).map_err(|e| anyhow::anyhow!(e.to_string()))?;
        let logo = ctx.load_texture(
            "logo",
            egui::ColorImage::from_rgba_unmultiplied(
                [logo.width as _, logo.height as _],
                &logo.rgba,
            ),
            egui::TextureOptions::LINEAR,
        );
        let mut shared = Self {
            cache: jobs::Cache::new(ctx, &cat),
            dir,
            cat,
            prefs,
            logo,
            imports: Default::default(),
            service: None,
            open: None,
            open_asset: None,
            notice: None,
            last_drag: None,
            watches: Vec::new(),
            _lock: lock,
        };
        if !shared.prefs.watched.is_empty() {
            for l in shared.cat.libraries()? {
                if shared.prefs.watched.contains(&l.id)
                    && let Err(e) = shared.watch(&l)
                {
                    shared.fail(e);
                }
            }
        }
        if shared.prefs.serve {
            shared.restart();
        }
        Ok(shared)
    }
    fn save(&mut self) {
        let res = (|| -> Result<()> {
            let tmp = self.dir.join("preferences.new");
            fs::write(&tmp, serde_json::to_vec_pretty(&self.prefs)?)?;
            fs::rename(tmp, self.dir.join("preferences.json"))?;
            Ok(())
        })();
        if let Err(e) = res {
            self.fail(e);
        }
    }
    fn watch(&mut self, lib: &Library) -> Result<()> {
        // Watching the folder that holds the index would cause a write/scan loop.
        let dir = self.dir.canonicalize()?;
        let folder = lib.path.canonicalize()?;
        anyhow::ensure!(
            !dir.starts_with(&folder) && !folder.starts_with(&dir),
            "{}",
            tr(
                self.prefs.en,
                "请选择应用数据目录之外的素材库",
                "Choose a library outside the application data folder"
            )
        );
        let watch = platform::Watch::start(&lib.path)?;
        self.watches.push(WatchedFolder {
            lib: lib.clone(),
            watch,
            due: Some(Instant::now()),
        });
        Ok(())
    }
    fn unwatch(&mut self, id: i64) {
        self.watches.retain(|w| w.lib.id != id);
        self.prefs.watched.retain(|&n| n != id);
        self.save();
    }
    fn poll_watches(&mut self) {
        let mut error = None;
        let now = Instant::now();
        self.watches.retain_mut(|w| {
            match w.watch.changed() {
                Ok(true) => w.due = Some(now + Duration::from_secs(2)),
                Ok(false) => {}
                Err(e) => {
                    error = Some(format!("{} · {}", w.lib.name, e));
                    return false;
                }
            }
            if w.due.is_some_and(|time| time <= now) && !self.imports.busy() {
                self.imports.add(w.lib.id, vec![w.lib.path.clone()], false);
                w.due = None;
            }
            true
        });
        if let Some(msg) = error {
            self.fail(msg);
        }
    }
    fn restart(&mut self) {
        self.service.take();
        if self.prefs.serve {
            match server::start(self.cat.clone(), self.prefs.sharing.clone(), &self.dir) {
                Ok(service) => self.service = Some(service),
                Err(e) => {
                    delivery::record_failure(delivery::Area::Sharing);
                    self.fail(e);
                }
            }
        }
    }
    fn say(&mut self, s: impl Into<String>) {
        self.notice = Some((s.into(), false, Instant::now()));
    }
    fn fail(&mut self, s: impl std::fmt::Display) {
        self.notice = Some((s.to_string(), true, Instant::now()));
    }
    fn action(&mut self, res: Result<()>, zh: &str, en: &str) {
        match res {
            Ok(()) => self.say(tr(self.prefs.en, zh, en)),
            Err(e) => self.fail(e),
        }
    }
    fn add_folder(&mut self, path: PathBuf) -> Result<i64> {
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy();
        let lib = self.cat.add_library(&name, &path)?;
        self.imports.add(lib.id, vec![path], false);
        Ok(lib.id)
    }
    fn import(&mut self, paths: Vec<PathBuf>, ids: &[i64]) -> Result<i64> {
        let libs = self.cat.libraries()?;
        let target = if let [id] = ids {
            *id
        } else if libs.len() == 1 {
            libs[0].id
        } else {
            let dir = self.dir.join("Inbox");
            fs::create_dir_all(&dir)?;
            self.cat
                .add_library(tr(self.prefs.en, "收件箱", "Inbox"), &dir)?
                .id
        };
        self.imports.add(target, paths, self.prefs.copy);
        Ok(target)
    }
}
struct Studio {
    shared: Shared,
    primary: Browser,
    others: Vec<(usize, Browser)>,
    seq: usize,
    last_check: Instant,
    quit: bool,
    #[cfg(feature = "capture")]
    capture_at: Instant,
    #[cfg(feature = "capture")]
    audit: capture::Audit,
}

fn viewport() -> ViewportBuilder {
    let size = [1440., 886.];
    #[cfg(feature = "capture")]
    let size = capture::window_size().unwrap_or(size);
    ViewportBuilder::default()
        .with_title(PRODUCT)
        .with_app_id(APP_ID)
        .with_icon(eframe::icon_data::from_png_bytes(ICON).expect("application icon"))
        .with_inner_size(size)
        .with_min_inner_size([840., 540.])
        .with_drag_and_drop(true)
}
impl Studio {
    fn new(ctx: &Context, dir: PathBuf, lock: fs::File) -> Result<Self> {
        setup(ctx);
        let mut shared = Shared::new(ctx, dir, lock)?;
        let mut primary = Browser::new(&shared.prefs, Query::default());
        let paths: Vec<_> = std::env::args_os()
            .skip(1)
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .collect();
        if !paths.is_empty() {
            primary.drop_files(&mut shared, paths);
        }
        Ok(Self {
            shared,
            primary,
            others: Vec::new(),
            seq: 0,
            last_check: Instant::now(),
            quit: false,
            #[cfg(feature = "capture")]
            capture_at: Instant::now() + Duration::from_millis(3650),
            #[cfg(feature = "capture")]
            audit: Default::default(),
        })
    }
}
impl eframe::App for Studio {
    #[cfg(feature = "capture")]
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut egui::RawInput) {
        self.audit.input(ctx, raw, &self.primary);
    }
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let s = &mut self.shared;
        ctx.request_repaint_after(Duration::from_millis(500));
        if self.last_check.elapsed() > Duration::from_millis(450) {
            self.last_check = Instant::now();
            s.poll_watches();
            if fs::remove_file(s.dir.join("new-window")).is_ok() {
                s.open = Some(Query::default());
            }
        }
        s.cache.poll(ctx);
        s.imports.poll(ctx, &s.cat, s.prefs.en);
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing && !self.quit {
            if !self.primary.dirty() && !self.others.is_empty() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.primary = self.others.remove(0).1;
                self.primary.update_window_level(ctx);
            } else if s.imports.busy() || self.primary.dirty() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.primary.confirm_exit = true;
            }
        }
        #[cfg(feature = "capture")]
        self.audit.prepare(ctx, &mut self.primary, s);
        self.primary.show(ctx, s);
        #[cfg(feature = "capture")]
        self.audit.inspect(ctx, &self.primary);
        if self.primary.confirm_exit
            && confirm_close(ctx, &mut self.primary, s.prefs.en, self.others.is_empty())
        {
            if self.others.is_empty() {
                s.imports.cancel();
                self.quit = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else {
                self.primary = self.others.remove(0).1;
                self.primary.update_window_level(ctx);
            }
        }
        self.others.retain_mut(|(id, b)| {
            ctx.show_viewport_immediate(ViewportId::from_hash_of(*id), viewport(), |c, _| {
                if c.input(|i| i.viewport().close_requested()) {
                    if !b.dirty() {
                        return false;
                    }
                    c.send_viewport_cmd(ViewportCommand::CancelClose);
                    b.confirm_exit = true;
                }
                b.show(c, s);
                !(b.confirm_exit && confirm_close(c, b, s.prefs.en, false))
            })
        });
        if let Some(q) = s.open.take() {
            self.seq += 1;
            let mut window = Browser::new(&s.prefs, q);
            window.initial_preview = s.open_asset.take();
            self.others.push((self.seq, window));
            ctx.request_repaint();
        }
        #[cfg(feature = "capture")]
        if let Some(path) = std::env::var_os("XG_ASSETS_CAPTURE") {
            if Instant::now() >= self.capture_at {
                self.capture_at += Duration::from_secs(60);
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            }
            let capture = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = capture {
                self.audit
                    .write(&PathBuf::from(&path).with_extension("json"));
                let pixels: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                image::save_buffer(
                    &path,
                    &pixels,
                    image.width() as _,
                    image.height() as _,
                    image::ColorType::Rgba8,
                )
                .unwrap();
                self.quit = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }
}
fn confirm_close(ctx: &Context, b: &mut Browser, en: bool, last: bool) -> bool {
    let mut close = false;
    let modal = egui::Modal::new(ctx.viewport_id().0.with("exit")).show(ctx, |ui| {
        ui.set_max_width(360.);
        ui.heading(if last {
            tr(en, "退出 XG素材管理？", "Quit XG Asset Manager?")
        } else {
            tr(en, "关闭这个窗口？", "Close this window?")
        });
        ui.label(if last {
            tr(
                en,
                "正在导入的任务会中止，未保存的编辑将丢失。",
                "Pending imports will stop. Unsaved edits will be lost.",
            )
        } else {
            tr(
                en,
                "本窗口未保存的编辑将丢失。",
                "Unsaved edits in this window will be lost.",
            )
        });
        ui.horizontal(|ui| {
            if ui.button(tr(en, "继续工作", "Keep working")).clicked() {
                b.confirm_exit = false;
            }
            if ui
                .button(egui::RichText::new(tr(en, "放弃并关闭", "Discard and close")).color(BAD))
                .clicked()
            {
                close = true;
            }
        });
    });
    if modal.should_close() {
        b.confirm_exit = false;
    }
    close
}
fn data_folder(base: &Path) -> PathBuf {
    let current = base.join(APP_ID);
    // Existing catalogs can contain absolute paths to managed copies. Keep them in place.
    let previous = base.join("com.liuxiaogang.rusteagle");
    if !current.join("catalog.sqlite3").exists() && previous.join("catalog.sqlite3").is_file() {
        previous
    } else {
        current
    }
}

#[test]
fn existing_catalog_stays_in_place_until_a_new_catalog_exists() -> Result<()> {
    let base = std::env::temp_dir().join(format!("xg-profile-{}", std::process::id()));
    fs::create_dir(&base)?;
    let current = base.join(APP_ID);
    let previous = base.join("com.liuxiaogang.rusteagle");
    assert_eq!(data_folder(&base), current);
    fs::create_dir(&previous)?;
    fs::write(previous.join("catalog.sqlite3"), [])?;
    fs::create_dir(&current)?;
    assert_eq!(data_folder(&base), previous);
    fs::write(current.join("catalog.sqlite3"), [])?;
    assert_eq!(data_folder(&base), current);
    for path in [current, previous] {
        fs::remove_file(path.join("catalog.sqlite3"))?;
        fs::remove_dir(path)?;
    }
    fs::remove_dir(base)?;
    Ok(())
}

fn start() -> Result<()> {
    let dir = std::env::var_os("XG_ASSETS_HOME")
        .or_else(|| std::env::var_os("RUST_EAGLE_HOME"))
        .map(PathBuf::from)
        .or_else(|| directories::BaseDirs::new().map(|b| data_folder(b.data_local_dir())))
        .context("User data folder unavailable")?;
    fs::create_dir_all(&dir)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("desktop.lock"))?;
    match lock.try_lock() {
        Ok(()) => {
            let _ = fs::remove_file(dir.join("new-window"));
        }
        Err(std::fs::TryLockError::WouldBlock) => {
            fs::write(dir.join("new-window"), b"open")?;
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    }
    let opts = eframe::NativeOptions {
        viewport: viewport(),
        ..Default::default()
    };
    eframe::run_native(
        PRODUCT,
        opts,
        Box::new(move |cc| Ok(Box::new(Studio::new(&cc.egui_ctx, dir, lock)?))),
    )
    .map_err(|e| anyhow::anyhow!(e.to_string()))
}
fn main() {
    if let Err(e) = start() {
        rfd::MessageDialog::new()
            .set_title(PRODUCT)
            .set_description(format!("启动失败 / Startup failed\n{e:#}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}
