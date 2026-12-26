use crate::*;
use egui::{
    Align, Button, Color32, Context, Label, Layout, RichText, ScrollArea, TextEdit, Ui, vec2,
};
use egui_phosphor::regular as ic;

pub struct Browser {
    pub q: Query,
    pub data: jobs::Results,
    pub selection: Vec<i64>,
    pub anchor: Option<i64>,
    pub reveal: bool,
    pub left: bool,
    pub right: bool,
    pub view: Arrangement,
    pub thumb: f32,
    pub columns: usize,
    pub grid: gallery::GridState,
    pub pan: egui::Vec2,
    pub motion: animation::Motion,
    pub hidden: bool,
    pub initial_preview: Option<i64>,
    pub next_page: Option<(usize, usize)>,
    pub text_was_active: bool,
    pinned: bool,
    pub preview: bool,
    pub zoom: f32,
    pub timeline: media::Timeline,
    pub editor: inspector::Editor,
    pub compare: bool,
    pub ai_open: bool,
    ai: assistant::Panel,
    about: delivery::Panel,
    pub about_open: bool,
    share: share::Share,
    pub confirm_exit: bool,
    pub undo: Option<(Vec<i64>, Patch, Instant)>,
    remove: Option<Library>,
    save_search: Option<String>,
    filter: String,
    more: bool,
    back: Vec<Query>,
    forward: Vec<Query>,
    pub focused: bool,
    pub pending: Option<(Vec<i64>, Patch)>,
}
pub const PAGE: usize = 1000;
impl Browser {
    pub fn new(prefs: &Preferences, mut q: Query) -> Self {
        q.limit = PAGE;
        Self {
            q,
            data: Default::default(),
            selection: vec![],
            anchor: None,
            reveal: false,
            left: true,
            right: true,
            view: if prefs.list {
                Arrangement::List
            } else {
                prefs.view
            },
            thumb: prefs.thumb,
            columns: 1,
            grid: Default::default(),
            pan: egui::Vec2::ZERO,
            motion: Default::default(),
            hidden: false,
            initial_preview: None,
            next_page: None,
            pinned: false,
            text_was_active: false,
            preview: false,
            zoom: 1.,
            timeline: Default::default(),
            editor: Default::default(),
            compare: false,
            ai: Default::default(),
            ai_open: false,
            about: Default::default(),
            about_open: false,
            share: Default::default(),
            confirm_exit: false,
            undo: None,
            remove: None,
            save_search: None,
            filter: String::new(),
            more: false,
            back: vec![],
            forward: vec![],
            focused: false,
            pending: None,
        }
    }
    pub fn update_window_level(&self, ctx: &Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.pinned {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        }));
    }
    pub fn dirty(&self) -> bool {
        self.editor.any()
    }
    pub fn drop_files(&mut self, s: &mut Shared, paths: Vec<PathBuf>) {
        let mut files = vec![];
        let mut ids = vec![];
        for p in paths {
            if p.is_dir() {
                match s.add_folder(p) {
                    Ok(id) => ids.push(id),
                    Err(e) => s.fail(e),
                }
            } else {
                files.push(p);
            }
        }
        if !files.is_empty() {
            match s.import(files, &self.q.libraries) {
                Ok(id) => ids.push(id),
                Err(e) => s.fail(e),
            }
        }
        if !ids.is_empty() {
            ids.sort();
            ids.dedup();
            self.navigate(Query {
                libraries: ids,
                ..Default::default()
            });
        }
    }
    pub fn add(&mut self, s: &mut Shared) {
        let en = s.prefs.en;
        if let Some(paths) = rfd::FileDialog::new()
            .set_title(tr(
                en,
                "添加素材库 · 文件夹或 .library",
                "Add library · Folder or .library",
            ))
            .pick_folders()
        {
            self.drop_files(s, paths);
        }
    }
    pub fn files(&mut self, s: &mut Shared) {
        if let Some(paths) = rfd::FileDialog::new().pick_files() {
            self.drop_files(s, paths);
        }
    }
    pub fn navigate(&mut self, mut q: Query) {
        self.set_preview(false);
        q.limit = PAGE;
        self.next_page = None;
        self.forward.clear();
        if self.back.len() > 60 {
            self.back.remove(0);
        }
        self.back.push(std::mem::replace(&mut self.q, q));
        self.data.error = None;
    }
    pub fn clear(&mut self) {
        self.navigate(Query {
            libraries: self.q.libraries.clone(),
            sort: self.q.sort.clone(),
            ..Default::default()
        });
    }
    pub fn rescan(&self, s: &mut Shared) {
        for l in &self.data.libs {
            if self.q.libraries.is_empty() || self.q.libraries.contains(&l.id) {
                s.imports.add(l.id, vec![l.path.clone()], false);
            }
        }
    }
    pub fn modal_open(&self) -> bool {
        self.ai_open
            || self.about_open
            || self.share.visible
            || self.confirm_exit
            || self.remove.is_some()
            || self.save_search.is_some()
            || self.pending.is_some()
    }
    pub fn show(&mut self, ctx: &Context, s: &mut Shared) {
        let en = s.prefs.en;
        if self.data.poll(ctx, &s.cat, &self.q) {
            if self.data.page.items.is_empty() && self.q.offset > 0 {
                self.q.offset = self.data.page.total.saturating_sub(1) / PAGE * PAGE;
            }
            let items = &self.data.page.items;
            self.selection
                .retain(|id| items.iter().any(|a| a.id == *id));
            if let Some(id) = self.initial_preview.take() {
                if items.iter().any(|asset| asset.id == id) {
                    self.selection = vec![id];
                    self.anchor = Some(id);
                    self.set_preview(true);
                } else {
                    s.fail(tr(
                        en,
                        "素材已不在当前结果中",
                        "Asset no longer in the results",
                    ));
                }
            }
            if let Some((offset, idx)) = self.next_page.take()
                && offset == self.q.offset
                && let Some(asset) = self
                    .data
                    .page
                    .items
                    .get(idx.min(self.data.page.items.len().saturating_sub(1)))
            {
                self.selection = vec![asset.id];
                self.anchor = Some(asset.id);
                self.reveal = true;
                if self.preview {
                    self.set_preview(true);
                }
            }
            if self.selection.is_empty() {
                self.anchor = None;
                if self.preview {
                    self.set_preview(false);
                }
            }
            if self.selection.len() < 2 {
                self.compare = false;
            }
        }
        let modal = self.modal_open();
        if !modal {
            self.shortcuts(ctx, s);
            let dropped = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect::<Vec<_>>()
            });
            if !dropped.is_empty()
                && s.last_drag
                    .is_none_or(|t| t.elapsed() > Duration::from_millis(500))
            {
                self.drop_files(s, dropped);
            }
        }
        let width = ctx.content_rect().width();
        let side = self.left && !self.hidden;
        let right = self.right && !self.hidden;
        let window = ctx.viewport_id().0;
        self.grid.begin_frame(ctx, modal || self.preview);
        egui::TopBottomPanel::top(window.with("tools"))
            .exact_height(46.)
            .show_separator_line(false)
            .frame(bg(BAR, 10, 0))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| self.header(ui, s));
            });
        egui::TopBottomPanel::bottom(window.with("status"))
            .exact_height(30.)
            .show_separator_line(false)
            .frame(bg(BAR, 11, 0))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| self.status(ui, s));
            });
        if side {
            egui::SidePanel::left(window.with("libraries"))
                .default_width(210.)
                .show_separator_line(false)
                .width_range(164.0..=(width * 0.235).clamp(180., 330.))
                .frame(bg(PANE, 9, 8))
                .show(ctx, |ui| {
                    ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.sidebar(ui, s));
                });
        }
        if right {
            let max_right = (ctx.available_rect().width() - 386.).clamp(230., 405.);
            egui::SidePanel::right(window.with("inspector"))
                .default_width(262.)
                .show_separator_line(false)
                .width_range(230.0..=max_right)
                .frame(bg(PANE, 11, 9))
                .show(ctx, |ui| {
                    self.inspector(ui, s);
                });
        }
        egui::CentralPanel::default()
            .frame(bg(CANVAS, 11, 8))
            .show(ctx, |ui| {
                ui.push_id(window, |ui| {
                    if self.preview {
                        self.preview_ui(ui, s);
                    } else {
                        self.gallery(ui, s);
                    }
                });
            });
        self.grid
            .finish_frame(self.preview || self.modal_open() || s.prefs.hover_off);
        if !modal && ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let painter =
                ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "drop".into()));
            painter.rect_filled(ctx.content_rect(), 0, Color32::from_black_alpha(205));
            painter.text(
                ctx.content_rect().center(),
                egui::Align2::CENTER_CENTER,
                tr(
                    en,
                    "松开以添加素材或文件夹",
                    "Drop to import files or folders",
                ),
                egui::FontId::proportional(23.),
                ACC,
            );
        }
        self.dialogs(ctx, s);
        self.text_was_active = ctx
            .memory(|m| m.focused())
            .is_some_and(|id| TextEdit::load_state(ctx, id).is_some());
    }
    fn header(&mut self, ui: &mut Ui, s: &mut Shared) {
        let en = s.prefs.en;
        let t = |a: &'static str, b: &'static str| tr(en, a, b);
        let width = ui.available_width();
        ui.spacing_mut().item_spacing.x = 4.;
        ui.add(egui::Image::new(&s.logo).fit_to_exact_size(vec2(31., 31.)));
        if width > 930. {
            ui.add_space(3.);
            ui.label(RichText::new(PRODUCT).size(18.).strong());
            ui.add_space(if width > 1130. { 37. } else { 8. });
        }
        if icon(
            ui,
            ic::SIDEBAR_SIMPLE,
            t("显示或隐藏目录", "Toggle libraries"),
            self.left && !self.hidden,
        )
        .clicked()
        {
            self.left = self.hidden || !self.left;
            self.hidden = false;
        }
        ui.add_enabled_ui(!self.back.is_empty(), |ui| {
            if icon(ui, ic::CARET_LEFT, t("后退", "Back"), false).clicked()
                && let Some(q) = self.back.pop()
            {
                self.set_preview(false);
                self.forward.push(std::mem::replace(&mut self.q, q));
            }
        });
        ui.add_enabled_ui(!self.forward.is_empty(), |ui| {
            if icon(ui, ic::CARET_RIGHT, t("前进", "Forward"), false).clicked()
                && let Some(q) = self.forward.pop()
            {
                self.set_preview(false);
                self.back.push(std::mem::replace(&mut self.q, q));
            }
        });
        if icon(
            ui,
            ic::BROWSERS,
            t("新窗口  Ctrl+N", "New window  Ctrl+N"),
            false,
        )
        .clicked()
        {
            s.open = Some(self.q.clone());
        }
        if icon(
            ui,
            ic::PUSH_PIN_SIMPLE,
            t("窗口置顶", "Keep on top"),
            self.pinned,
        )
        .clicked()
        {
            self.pinned = !self.pinned;
            self.update_window_level(ui.ctx());
        }
        ui.add_space(6.);
        let sw = (ui.available_width() - if en { 344. } else { 322. }).clamp(138., 520.);
        bg(WELL, 8, 1).corner_radius(7).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ic::MAGNIFYING_GLASS).size(17.).color(SUB));
                let r = ui.add(
                    TextEdit::singleline(&mut self.q.text)
                        .hint_text(
                            RichText::new(t(
                                "搜索名称、标签、备注    Ctrl+F",
                                "Search assets, tags, notes    Ctrl+F",
                            ))
                            .color(SUB),
                        )
                        .id_salt("asset_search")
                        .char_limit(400)
                        .desired_width(sw - 56.)
                        .frame(false)
                        .vertical_align(Align::Center),
                );
                if self.focused {
                    r.request_focus();
                    self.focused = false;
                }
                if r.changed() {
                    self.set_preview(false);
                    self.q.offset = 0;
                    self.data.error = None;
                    self.data.debounce();
                }
                if !self.q.text.is_empty()
                    && icon(ui, ic::X, t("清除搜索", "Clear"), false).clicked()
                {
                    self.set_preview(false);
                    self.q.text.clear();
                    self.q.offset = 0;
                }
            });
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon(
                ui,
                ic::FADERS,
                t("属性栏", "Inspector"),
                self.right && !self.hidden,
            )
            .clicked()
            {
                self.right = self.hidden || !self.right;
                self.hidden = false;
            }
            if icon(
                ui,
                ic::INFO,
                t("关于、更新与诊断", "About, updates & diagnostics"),
                false,
            )
            .clicked()
            {
                self.about_open = true;
            }
            if ui
                .add(Button::new(if en { "中" } else { "EN" }).frame_when_inactive(false))
                .on_hover_text("中文 / English")
                .clicked()
            {
                s.prefs.en = !en;
                s.save();
            }
            if icon(
                ui,
                ic::GLOBE,
                t("网页与 Agent 访问", "Web & Agent access"),
                s.service.is_some(),
            )
            .clicked()
            {
                self.share.visible = true;
            }
            if ui
                .add_enabled(
                    !self.selection.is_empty(),
                    Button::new(RichText::new(format!("{}  AI", ic::SPARKLE)).color(ACC))
                        .frame_when_inactive(false),
                )
                .on_hover_text(t(
                    "选择素材后分析与整理",
                    "Select assets to analyze and organize",
                ))
                .clicked()
            {
                self.ai_open = true;
            }
            ui.add_space(4.);
            ui.menu_button(ic::CARET_DOWN, |ui| {
                if ui
                    .button(t("添加文件夹为素材库", "Add folder as library"))
                    .clicked()
                {
                    ui.close();
                    self.add(s);
                }
                if ui.button(t("从剪贴板导入文件", "Paste files")).clicked() {
                    ui.close();
                    match platform::pasted_files() {
                        Ok(v) if v.is_empty() => {
                            s.fail(t("剪贴板没有文件", "No files on clipboard"))
                        }
                        Ok(v) => self.drop_files(s, v),
                        Err(e) => s.fail(e),
                    }
                }
                if ui
                    .add_enabled(
                        !s.imports.busy() && !self.data.libs.is_empty(),
                        Button::new(t("重新扫描当前库", "Rescan current libraries")),
                    )
                    .clicked()
                {
                    self.rescan(s);
                    ui.close();
                }
                ui.separator();
                if ui
                    .checkbox(
                        &mut s.prefs.copy,
                        t("导入单独文件时保留副本", "Copy individually imported files"),
                    )
                    .changed()
                {
                    s.save();
                }
                ui.small(t("文件夹始终按原位置索引", "Folders always stay in place"));
            });
            if ui
                .add(primary(format!("{}  {}", ic::PLUS, t("导入", "Import"))))
                .on_hover_text(t("选择文件  Ctrl+O", "Choose files  Ctrl+O"))
                .clicked()
            {
                self.files(s);
            }
        });
    }
    fn status(&mut self, ui: &mut Ui, s: &mut Shared) {
        let en = s.prefs.en;
        if let Some(p) = s.imports.state() {
            ui.spinner();
            ui.label(format!(
                "{} {}  ·  {} {}",
                tr(en, "已处理", "Processed"),
                p.done,
                tr(en, "失败", "Failed"),
                p.failed
            ));
            ui.add_sized(
                [ui.available_width().min(225.), 20.],
                Label::new(p.current).truncate(),
            );
            if ui.small_button(tr(en, "取消", "Cancel")).clicked() {
                s.imports.cancel();
            }
        } else {
            let total = self.data.page.total;
            ui.label(
                RichText::new(format!(
                    "{} {}   ·   {} {}",
                    total,
                    tr(en, "项", "items"),
                    self.selection.len(),
                    tr(en, "已选", "selected")
                ))
                .color(SUB)
                .size(12.),
            );
            if self.data.loading() {
                ui.spinner();
            }
            if total > PAGE {
                if ui
                    .add_enabled(self.q.offset > 0, Button::new(ic::CARET_LEFT))
                    .clicked()
                {
                    self.page_to(false, usize::MAX);
                }
                ui.label(format!(
                    "{} / {}",
                    self.q.offset / PAGE + 1,
                    total.div_ceil(PAGE)
                ));
                if ui
                    .add_enabled(self.q.offset + PAGE < total, Button::new(ic::CARET_RIGHT))
                    .clicked()
                {
                    self.page_to(true, 0);
                }
            }
            if self
                .undo
                .as_ref()
                .is_some_and(|(_, _, at)| at.elapsed() < Duration::from_secs(12))
                && ui
                    .button(tr(en, "撤销移入 / 还原", "Undo trash / restore"))
                    .clicked()
                && let Some((ids, patch, _)) = self.undo.take()
            {
                s.action(s.cat.patch(&ids, &patch), "已撤销", "Undone");
            }
            if let Some((msg, bad)) = &s.imports.summary
                && (*bad
                    || s.imports
                        .elapsed
                        .is_some_and(|t| t.elapsed() < Duration::from_secs(10)))
            {
                ui.add_sized(
                    [(ui.available_width() - 195.).clamp(10., 370.), 22.],
                    Label::new(
                        RichText::new(msg)
                            .size(12.)
                            .color(if *bad { BAD } else { OK }),
                    )
                    .truncate(),
                )
                .on_hover_text(msg);
                if ui.small_button(ic::X).clicked() {
                    s.imports.summary = None;
                }
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if self.view != Arrangement::List && !self.preview {
                ui.label(RichText::new(ic::IMAGES).color(SUB));
                let r = ui.add(egui::Slider::new(&mut self.thumb, 96.0..=316.).show_value(false));
                if r.drag_stopped() || r.clicked() {
                    s.prefs.thumb = self.thumb;
                    s.save();
                }
            }
            if !self.preview && ui.available_width() > 55. {
                let muted = s.prefs.silent_audio && !s.prefs.video_sound;
                let symbol = if s.prefs.hover_off {
                    ic::PAUSE_CIRCLE
                } else if muted {
                    ic::SPEAKER_X
                } else {
                    ic::SPEAKER_HIGH
                };
                ui.menu_button(RichText::new(symbol).size(16.).color(SUB), |ui| {
                    ui.label(
                        RichText::new(tr(en, "悬停预览", "Hover preview"))
                            .color(SUB)
                            .size(12.),
                    );
                    let mut on = !s.prefs.hover_off;
                    let mut sound = !s.prefs.silent_audio;
                    if ui
                        .checkbox(&mut on, tr(en, "悬停时自动播放", "Play when hovering"))
                        .changed()
                    {
                        s.prefs.hover_off = !on;
                        s.save();
                    }
                    ui.add_enabled_ui(on, |ui| {
                        if ui
                            .checkbox(&mut sound, tr(en, "试听音频", "Play audio with sound"))
                            .changed()
                        {
                            s.prefs.silent_audio = !sound;
                            s.save();
                        }
                        if ui
                            .checkbox(
                                &mut s.prefs.video_sound,
                                tr(en, "播放视频声音", "Play video with sound"),
                            )
                            .changed()
                        {
                            s.save();
                        }
                    });
                })
                .response
                .on_hover_text(tr(
                    en,
                    "悬停播放与声音",
                    "Hover playback and sound",
                ));
            }
            if ui.available_width() > 140. {
                ui.label(
                    RichText::new(if let Some(server) = &s.service {
                        format!(
                            "{}  {} · {}",
                            ic::GLOBE,
                            if s.prefs.sharing.lan {
                                "LAN"
                            } else {
                                "localhost"
                            },
                            server.port()
                        )
                    } else {
                        format!("{}  {}", ic::HARD_DRIVE, tr(en, "仅本机", "Local only"))
                    })
                    .size(12.)
                    .color(if s.service.is_some() { OK } else { SUB }),
                );
            }
        });
    }

    fn sidebar(&mut self, ui: &mut Ui, s: &mut Shared) {
        let en = s.prefs.en;
        let t = |a: &'static str, b: &'static str| tr(en, a, b);
        ui.spacing_mut().item_spacing.y = 2.;
        let f = &self.data.facets;
        let current = self.scope_name(en);
        let groups = [
            (ic::IMAGES, t("全部素材", "All assets"), Some(f.all)),
            (ic::HEART, t("收藏", "Favorites"), Some(f.favorites)),
            (ic::TAG_SIMPLE, t("未标记", "Untagged"), Some(f.untagged)),
            (ic::COPY_SIMPLE, t("重复文件", "Duplicates"), None),
            (ic::TRASH, t("回收站", "Trash"), Some(f.trashed)),
        ];
        for (i, (g, name, count)) in groups.into_iter().enumerate() {
            if nav(ui, g, name, count, current == name).clicked() {
                self.navigate(Query {
                    libraries: self.q.libraries.clone(),
                    favorites: i == 1,
                    untagged: i == 2,
                    duplicates: i == 3,
                    trashed: i == 4,
                    sort: self.q.sort.clone(),
                    ..Default::default()
                });
            }
        }
        ui.add_space(9.);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(t("素材库", "LIBRARIES"))
                    .color(SUB)
                    .size(12.)
                    .strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon(ui, ic::PLUS, t("添加素材库", "Add library"), false).clicked() {
                    self.add(s);
                }
                if !s.imports.busy()
                    && !self.data.libs.is_empty()
                    && icon(
                        ui,
                        ic::ARROWS_CLOCKWISE,
                        t("重新扫描  F5", "Rescan  F5"),
                        false,
                    )
                    .clicked()
                {
                    self.rescan(s);
                }
            });
        });
        if nav(
            ui,
            ic::STACK,
            t("跨库浏览", "All libraries"),
            Some(self.data.libs.len()),
            self.q.libraries.is_empty() && !self.data.libs.is_empty(),
        )
        .clicked()
        {
            self.navigate(Query {
                sort: self.q.sort.clone(),
                ..Default::default()
            });
        }
        let mut target = None;
        for l in &self.data.libs {
            let on = self.q.libraries.contains(&l.id);
            let watching = s.watches.iter().any(|w| w.lib.id == l.id);
            let r = nav(
                ui,
                if watching {
                    ic::ARROWS_CLOCKWISE
                } else {
                    ic::DATABASE
                },
                &l.name,
                None,
                on,
            )
            .on_hover_text(format!(
                "{}\n{}",
                l.path.display(),
                t(
                    "Ctrl + 单击组合多个库",
                    "Ctrl + click for multiple libraries"
                )
            ));
            if r.clicked() {
                let mut libs = if ui.input(|i| i.modifiers.command) {
                    self.q.libraries.clone()
                } else {
                    vec![]
                };
                if libs.contains(&l.id) {
                    libs.retain(|id| *id != l.id)
                } else {
                    libs.push(l.id)
                }
                target = Some(Query {
                    libraries: libs,
                    sort: self.q.sort.clone(),
                    ..Default::default()
                });
            }
            r.context_menu(|ui| {
                if cfg!(windows) && !l.path.starts_with(&s.dir) {
                    let name = if s.prefs.watched.contains(&l.id) {
                        t("停止监听文件夹", "Stop watching folder")
                    } else {
                        t("自动索引新增与更改", "Watch for new and changed files")
                    };
                    if ui
                        .button(name)
                        .on_hover_text(t(
                            "此库的授权用户也能访问新增的文件。",
                            "New files are visible to this library's authorized users.",
                        ))
                        .clicked()
                    {
                        if s.prefs.watched.contains(&l.id) {
                            s.unwatch(l.id);
                        } else {
                            match s.watch(l) {
                                Ok(()) => {
                                    s.prefs.watched.push(l.id);
                                    s.save();
                                }
                                Err(e) => s.fail(e),
                            }
                        }
                        ui.close();
                    }
                }
                if ui
                    .button(t("在新窗口中打开", "Open in new window"))
                    .clicked()
                {
                    s.open = Some(Query {
                        libraries: vec![l.id],
                        ..Default::default()
                    });
                    ui.close();
                }
                if ui.button(t("在文件管理器中显示", "Show folder")).clicked() {
                    if let Err(e) = platform::open(&l.path) {
                        s.fail(e);
                    }
                    ui.close();
                }
                if ui
                    .add_enabled(!s.imports.busy(), Button::new(t("重新扫描", "Rescan")))
                    .clicked()
                {
                    s.imports.add(l.id, vec![l.path.clone()], false);
                    ui.close();
                }
                if ui
                    .add_enabled(
                        !s.imports.busy(),
                        Button::new(RichText::new(t("移除素材库…", "Remove library…")).color(BAD)),
                    )
                    .clicked()
                {
                    self.remove = Some(l.clone());
                    ui.close();
                }
            });
        }
        if !s.prefs.saved.is_empty() {
            section(ui, t("智能文件夹", "SMART FOLDERS"));
            let mut remove = None;
            for (i, (name, q)) in s.prefs.saved.iter().enumerate() {
                let r = nav(ui, ic::FOLDER_STAR, name, None, false);
                if r.clicked() {
                    target = Some(q.clone());
                }
                r.context_menu(|ui| {
                    if ui
                        .button(t("移除已存搜索", "Remove saved search"))
                        .clicked()
                    {
                        remove = Some(i);
                        ui.close();
                    }
                });
            }
            if let Some(i) = remove {
                s.prefs.saved.remove(i);
                s.save();
            }
        }
        let f = &self.data.facets;
        if f.folders.len() + f.tags.len() > 14 {
            ui.add_space(8.);
            ui.add(
                TextEdit::singleline(&mut self.filter)
                    .desired_width(f32::INFINITY)
                    .hint_text(t("筛选目录与标签", "Filter folders & tags")),
            );
        }
        let needle = self.filter.to_lowercase();
        for (is_tag, items) in [(false, &f.folders), (true, &f.tags)] {
            if items.is_empty() {
                continue;
            }
            section(
                ui,
                if is_tag {
                    t("标签", "TAGS")
                } else {
                    t("文件夹", "FOLDERS")
                },
            );
            let limit = if self.more || !needle.is_empty() {
                usize::MAX
            } else {
                14
            };
            for (name, n) in items
                .iter()
                .filter(|(v, _)| needle.is_empty() || v.to_lowercase().contains(&needle))
                .take(limit)
            {
                let selected = if is_tag { &self.q.tag } else { &self.q.folder } == name;
                if nav(
                    ui,
                    if is_tag { ic::TAG } else { ic::FOLDER },
                    name,
                    Some(*n),
                    selected,
                )
                .on_hover_text(name)
                .clicked()
                {
                    let mut q = self.q.clone();
                    q.offset = 0;
                    let field = if is_tag { &mut q.tag } else { &mut q.folder };
                    *field = if selected {
                        String::new()
                    } else {
                        name.clone()
                    };
                    target = Some(q);
                }
            }
            if items.len() > 14
                && needle.is_empty()
                && ui
                    .small_button(if self.more {
                        t("收起", "Show less")
                    } else {
                        t("显示全部", "Show all")
                    })
                    .clicked()
            {
                self.more = !self.more;
            }
        }
        if let Some(q) = target {
            self.navigate(q);
        }
    }
    pub fn scope_name(&self, en: bool) -> &'static str {
        if self.q.favorites {
            tr(en, "收藏", "Favorites")
        } else if self.q.untagged {
            tr(en, "未标记", "Untagged")
        } else if self.q.duplicates {
            tr(en, "重复文件", "Duplicates")
        } else if self.q.trashed {
            tr(en, "回收站", "Trash")
        } else {
            tr(en, "全部素材", "All assets")
        }
    }
    pub fn save_smart(&mut self) {
        self.save_search = Some(self.q.text.clone());
    }
    pub fn open_access(&mut self) {
        self.share.visible = true;
    }
    fn dialogs(&mut self, ctx: &Context, s: &mut Shared) {
        let en = s.prefs.en;
        let t = |a: &'static str, b: &'static str| tr(en, a, b);
        if let Some(l) = self.remove.clone() {
            let m=egui::Modal::new("remove".into()).show(ctx,|ui|{
                ui.set_width(395.);
                ui.heading(format!("{}「{}」?",t("移除素材库","Remove library "),l.name));
                ui.label(t("原文件和副本会保留。此库在 XG素材管理 中的标签、备注和评分将被永久移除。","Originals and copies remain. This library's tags, notes and ratings in XG Asset Manager will be permanently removed."));
                ui.horizontal(|ui|{
                    if ui.button(t("取消","Cancel")).clicked(){self.remove=None;}
                    if ui.button(RichText::new(t("移除索引和编辑","Remove index and edits")).color(BAD)).clicked(){
                        match s.cat.remove_library(l.id){Ok(())=>{s.unwatch(l.id);self.navigate(Query::default());s.say(t("已移除素材库","Library removed"));},Err(e)=>s.fail(e)}
                        self.remove=None;
                    }
                });
            });
            if m.should_close() {
                self.remove = None;
            }
        }
        if let Some(name) = &mut self.save_search {
            let mut close = false;
            let m = egui::Modal::new("smart".into()).show(ctx, |ui| {
                ui.heading(t("保存为智能文件夹", "Save smart folder"));
                ui.label(t("名称", "Name"));
                ui.add(
                    TextEdit::singleline(name)
                        .desired_width(320.)
                        .char_limit(72),
                );
                ui.horizontal(|ui| {
                    if ui.button(t("取消", "Cancel")).clicked() {
                        close = true;
                    }
                    if ui
                        .add_enabled(
                            !name.trim().is_empty(),
                            primary(t("保存当前筛选", "Save filters")),
                        )
                        .clicked()
                    {
                        let mut q = self.q.clone();
                        q.offset = 0;
                        s.prefs.saved.push((name.trim().to_owned(), q));
                        s.save();
                        close = true;
                    }
                });
            });
            if m.should_close() || close {
                self.save_search = None;
            }
        }
        if let Some((ids, p)) = self.pending.clone() {
            let m = egui::Modal::new("batch".into()).show(ctx, |ui| {
                ui.heading(format!(
                    "{} {} {}",
                    t("修改", "Update"),
                    ids.len(),
                    t("项素材？", "assets?")
                ));
                ui.label(t(
                    "更改将直接应用到所选素材的元数据。",
                    "Apply metadata changes to all selected items.",
                ));
                ui.horizontal(|ui| {
                    if ui.button(t("取消", "Cancel")).clicked() {
                        self.pending = None;
                    }
                    if ui.add(primary(t("批量应用", "Apply changes"))).clicked() {
                        self.pending = None;
                        self.apply(s, ids, p);
                    }
                });
            });
            if m.should_close() {
                self.pending = None;
            }
        }
        self.share.show(ctx, s, &self.data.libs);
        self.about.show(ctx, &mut self.about_open, &s.dir, en);
        self.ai
            .show(ctx, &mut self.ai_open, &s.cat, &self.selection, &s.dir, en);
        if let Some((msg, bad, at)) = s.notice.as_ref()
            && at.elapsed() < Duration::from_secs(if *bad { 9 } else { 3 })
        {
            let mut close = false;
            egui::Area::new("notice".into())
                .anchor(egui::Align2::CENTER_TOP, vec2(0., 54.))
                .order(egui::Order::Tooltip)
                .show(ctx, |ui| {
                    bg(FIELD, 14, 5).corner_radius(7).show(ui, |ui| {
                        ui.set_max_width(470.);
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(
                                if *bad { BAD } else { OK },
                                if *bad { ic::WARNING_CIRCLE } else { ic::CHECK },
                            );
                            ui.label(msg);
                            if ui.small_button(ic::X).clicked() {
                                close = true;
                            }
                        });
                    });
                });
            if close {
                s.notice = None;
            }
        }
    }
}
fn nav(ui: &mut Ui, g: &str, name: &str, count: Option<usize>, active: bool) -> egui::Response {
    use egui::*;
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 29.), Sense::click());
    if ui.is_rect_visible(r) {
        let selected = if active {
            ACC
        } else {
            Color32::from_rgb(183, 190, 204)
        };
        let painter = ui.painter();
        if response.is_pointer_button_down_on()
            || active
            || response.hovered()
            || response.has_focus()
        {
            painter.rect_filled(
                r,
                5,
                if response.is_pointer_button_down_on() {
                    FIELD
                } else if active {
                    ACTIVE
                } else {
                    BAR
                },
            );
        }
        let y = r.center().y;
        painter.text(
            pos2(r.left() + 17., y),
            Align2::CENTER_CENTER,
            g,
            FontId::proportional(17.),
            selected,
        );
        let mut right = r.right() - 8.;
        if let Some(n) = count {
            right = painter
                .text(
                    pos2(right, y),
                    Align2::RIGHT_CENTER,
                    n.to_string(),
                    FontId::proportional(12.),
                    if active { ACC } else { SUB },
                )
                .left()
                - 7.;
        }
        let mut job = egui::text::LayoutJob::simple_singleline(
            name.into(),
            FontId::proportional(13.5),
            if active { ACC } else { FG },
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - r.left() - 33.).max(1.));
        let galley = painter.layout_job(job);
        painter.galley(pos2(r.left() + 33., y - galley.size().y * 0.5), galley, FG);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}
