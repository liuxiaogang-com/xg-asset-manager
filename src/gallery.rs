use crate::*;
use egui::{self, Context, *};
use egui_phosphor::regular as ic;
use std::collections::HashSet;

fn is_media(a: &Asset) -> bool {
    matches!(a.kind.as_str(), "video" | "audio")
}
fn gif(a: &Asset) -> bool {
    a.ext.eq_ignore_ascii_case("gif")
}

struct Hover {
    id: i64,
    since: Instant,
    x: f32,
    target: Option<f32>,
}
struct Marquee {
    origin: Pos2,
    prior: Vec<i64>,
}
#[derive(Default)]
pub struct GridState {
    pub offset: f32,
    plan: arrangement::Placement,
    save_zoom: Option<Instant>,
    first: usize,
    rows: usize,
    preferred_x: Option<f32>,
    hover: Option<Hover>,
    player: media::HoverPlayer,
    motion: animation::Motion,
    quiet: bool,
    enabled: bool,
    active: bool,
    marquee: Option<Marquee>,
    #[cfg(feature = "capture")]
    pub cells: Vec<(i64, Rect)>,
    #[cfg(feature = "capture")]
    pub zones: Vec<(i64, Rect)>,
    #[cfg(feature = "capture")]
    pub sample: Option<(i64, f64, f32, bool)>,
}
impl GridState {
    pub fn begin_frame(&mut self, ctx: &Context, blocked: bool) {
        self.active = false;
        #[cfg(feature = "capture")]
        {
            self.cells.clear();
            self.zones.clear();
            self.sample = None;
        }
        let (focused, scrolling, moved, down) = ctx.input(|i| {
            (
                i.focused,
                i.smooth_scroll_delta != Vec2::ZERO || i.raw_scroll_delta != Vec2::ZERO,
                i.pointer.delta() != Vec2::ZERO,
                i.pointer.any_down(),
            )
        });
        if moved {
            self.quiet = false;
        }
        if blocked || !focused {
            self.marquee = None;
        }
        self.enabled =
            !blocked && focused && !scrolling && !down && !self.quiet && !Popup::is_any_open(ctx);
    }
    pub fn finish_frame(&mut self, blocked: bool) {
        if blocked || !self.active {
            self.cancel();
        }
    }
    fn cancel(&mut self) {
        if self.hover.take().is_some() {
            self.player.stop();
            self.motion.stop();
        }
    }
    fn play(
        &mut self,
        ui: &Ui,
        a: &Asset,
        zone: Rect,
        clicked: bool,
        muted: bool,
    ) -> Option<NowPlaying> {
        if !self.enabled {
            return None;
        }
        let mouse = ui.input(|i| i.pointer.hover_pos())?;
        self.active = true;
        if self.hover.as_ref().is_none_or(|h| h.id != a.id) {
            self.cancel();
            self.hover = Some(Hover {
                id: a.id,
                since: Instant::now(),
                x: mouse.x,
                target: None,
            });
        }
        let h = self.hover.as_mut()?;
        if zone.contains(mouse) && ((h.x - mouse.x).abs() >= 0.5 || clicked) {
            h.x = mouse.x;
            h.target = Some(((mouse.x - zone.left()) / zone.width()).clamp(0., 1.));
        }
        let wait = Duration::from_millis(if gif(a) { 0 } else { 145 });
        if !clicked && h.since.elapsed() < wait {
            ui.ctx()
                .request_repaint_after(wait.saturating_sub(h.since.elapsed()));
            return None;
        }
        let target = h.target.take();
        let now = if gif(a) {
            let (frame, progress) = self.motion.update(ui, &a.path, target);
            NowPlaying {
                frame,
                progress,
                time: 0.,
                duration: 0.,
                error: false,
            }
        } else {
            let duration = self.player.duration().max(a.duration);
            let seek = target
                .filter(|_| duration > 0.)
                .map(|f| (f as f64 * duration).min((duration - 0.04).max(0.)));
            let (frame, time) = self.player.update(ui, &a.path, a.duration, seek, muted);
            let duration = self.player.duration().max(a.duration);
            let progress = if duration > 0. {
                (time / duration).clamp(0., 1.) as f32
            } else {
                0.
            };
            NowPlaying {
                frame,
                progress,
                time,
                duration,
                error: self.player.error().is_some(),
            }
        };
        #[cfg(feature = "capture")]
        {
            self.sample = Some((a.id, now.time, now.progress, now.frame.is_some()));
        }
        Some(now)
    }
}
struct NowPlaying {
    frame: Option<TextureHandle>,
    progress: f32,
    time: f64,
    duration: f64,
    error: bool,
}

impl Browser {
    pub fn selected(&self) -> Option<&Asset> {
        let id = *self.selection.last()?;
        self.data.page.items.iter().find(|a| a.id == id)
    }
    pub fn paths(&self) -> Vec<PathBuf> {
        let ids: HashSet<_> = self.selection.iter().copied().collect();
        self.data
            .page
            .items
            .iter()
            .filter(|a| ids.contains(&a.id))
            .map(|a| a.path.clone())
            .collect()
    }
    fn select(&mut self, idx: usize, toggle: bool, range: bool) {
        let items = &self.data.page.items;
        let Some(a) = items.get(idx) else { return };
        if range
            && let Some(anchor) = self
                .anchor
                .and_then(|id| items.iter().position(|a| a.id == id))
        {
            self.selection = items[idx.min(anchor)..=idx.max(anchor)]
                .iter()
                .map(|a| a.id)
                .collect();
            if idx < anchor {
                self.selection.reverse();
            }
        } else {
            if toggle {
                if self.selection.contains(&a.id) {
                    self.selection.retain(|&id| id != a.id)
                } else {
                    self.selection.push(a.id)
                }
            } else {
                self.selection = vec![a.id]
            }
            self.anchor = self.selection.last().copied();
        }
        if self.selection.len() < 2 {
            self.compare = false;
        }
    }
    fn position(&self) -> Option<usize> {
        let last = self.selection.last()?;
        self.data.page.items.iter().position(|a| &a.id == last)
    }
    fn move_to(&mut self, idx: usize, shift: bool) {
        if idx >= self.data.page.items.len() || self.position() == Some(idx) {
            return;
        }
        self.select(idx, false, shift && !self.preview);
        self.grid.quiet = true;
        self.grid.cancel();
        if self.preview {
            self.set_preview(true);
        }
        self.reveal = true;
    }
    pub fn page_to(&mut self, forward: bool, idx: usize) {
        if self.next_page.is_some() && self.data.error.is_none() {
            return;
        }
        let offset = if forward {
            if self.q.offset + browser::PAGE >= self.data.page.total {
                return;
            }
            self.q.offset + browser::PAGE
        } else {
            if self.q.offset == 0 {
                return;
            }
            self.q.offset.saturating_sub(browser::PAGE)
        };
        self.q.offset = offset;
        self.next_page = Some((offset, idx));
        self.grid.cancel();
        self.grid.quiet = true;
        self.timeline.stop();
    }
    pub fn step(&mut self, by: isize, shift: bool) {
        let n = self.data.page.items.len();
        if n == 0 {
            return;
        }
        if !shift && let Some(index) = self.position() {
            if index == 0 && by < 0 {
                self.page_to(false, usize::MAX);
                return;
            }
            if index + 1 == n && by > 0 {
                self.page_to(true, 0);
                return;
            }
        }
        let idx = self
            .position()
            .map(|i| i.saturating_add_signed(by))
            .unwrap_or(self.grid.first)
            .min(n - 1);
        self.grid.preferred_x = None;
        self.move_to(idx, shift);
    }
    fn horizontal(&mut self, right: bool, shift: bool) {
        if !self.preview
            && self.view == Arrangement::Masonry
            && let Some(idx) = self.position()
        {
            if let Some(next) = self.grid.plan.horizontal(idx, right) {
                self.grid.preferred_x = None;
                self.move_to(next, shift);
            }
        } else {
            self.step(if right { 1 } else { -1 }, shift);
        }
    }
    fn vertical(&mut self, amount: isize, shift: bool) {
        let Some(index) = self.position() else {
            self.step(0, shift);
            return;
        };
        let Some(cell) = self.grid.plan.bounds.get(index) else {
            return;
        };
        let x = self.grid.preferred_x.unwrap_or(cell.center().x);
        let mut idx = index;
        for _ in 0..amount.unsigned_abs() {
            let Some(next) = self.grid.plan.vertical(idx, amount > 0, x) else {
                break;
            };
            idx = next;
        }
        if index == idx && !shift {
            let cols = self.grid.plan.columns.max(1);
            let target = if amount > 0 {
                index % cols
            } else {
                (browser::PAGE - 1) / cols * cols + index % cols
            };
            self.page_to(amount > 0, target);
            return;
        }
        self.move_to(idx, shift);
        self.grid.preferred_x = Some(x);
    }
    pub fn set_preview(&mut self, value: bool) {
        let was_preview = self.preview;
        self.preview = value && !self.selection.is_empty();
        self.zoom = 1.;
        self.pan = Vec2::ZERO;
        self.compare = false;
        self.motion.stop();
        self.timeline.stop();
        self.grid.cancel();
        if self.preview {
            if self.selected().is_some_and(is_media) {
                self.timeline.open();
            }
        } else if was_preview {
            self.grid.quiet = true;
            self.reveal = true;
        }
    }
    pub fn compare_pair(&mut self) {
        if self.selection.len() == 2 {
            self.set_preview(true);
            self.timeline.stop();
            self.compare = true;
        }
    }
    pub fn shortcuts(&mut self, ctx: &Context, s: &mut Shared) {
        if !ctx.input(|i| i.focused) || Popup::is_any_open(ctx) {
            return;
        }
        // A button, list row or slider can own focus. Only text controls need
        // the navigation keys for their own caret and selection.
        let focused = ctx.memory(|m| m.focused());
        if focused.is_some_and(|id| TextEdit::load_state(ctx, id).is_some())
            || (self.text_was_active && ctx.input(|i| i.key_pressed(Key::Escape)))
        {
            return;
        }
        let modifiers = ctx.input(|i| i.modifiers);
        let cmd = modifiers.command;
        let shift = modifiers.shift;
        let key = |k| {
            ctx.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, Event::Key{key,pressed:true,repeat:false,..} if *key==k))
            })
        };
        let take = |k| ctx.input_mut(|i| i.consume_key(modifiers, k));
        let media = self.preview && !self.compare && self.selected().is_some_and(is_media);
        let arrows = ctx.input(|i| {
            [
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::ArrowUp,
                Key::ArrowDown,
            ]
            .iter()
            .any(|k| i.key_pressed(*k))
        });
        if arrows {
            ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
        }
        if cmd && key(Key::N) {
            if shift {
                s.open_asset = self.selection.last().copied();
            }
            s.open = Some(self.q.clone());
        }
        if cmd && key(Key::O) {
            self.files(s);
        }
        if cmd && key(Key::F) {
            self.set_preview(false);
            self.focused = true;
            return;
        }
        if key(Key::F5) && !s.imports.busy() {
            self.rescan(s);
        }
        if cmd && key(Key::A) && !self.preview {
            self.selection = self.data.page.items.iter().map(|a| a.id).collect();
            self.anchor = self.selection.first().copied();
        }
        if key(Key::Escape) {
            if self.grid.marquee.is_some() {
                self.grid.marquee = None;
            } else if self.preview {
                self.set_preview(false)
            } else {
                self.selection.clear();
                self.anchor = None;
            }
            return;
        }
        if !cmd && !modifiers.alt {
            if key(Key::Tab) && !shift {
                take(Key::Tab);
                ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
                self.hidden = !self.hidden;
                self.reveal = true;
            }
            if take(Key::ArrowLeft) {
                self.horizontal(false, shift);
            }
            if take(Key::ArrowRight) {
                self.horizontal(true, shift);
            }
            if take(Key::ArrowUp) {
                if self.preview {
                    self.step(-1, false);
                } else {
                    self.vertical(-1, shift);
                }
            }
            if take(Key::ArrowDown) {
                if self.preview {
                    self.step(1, false);
                } else {
                    self.vertical(1, shift);
                }
            }
            if !media {
                if take(Key::Home) {
                    self.grid.preferred_x = None;
                    self.move_to(0, shift);
                }
                if take(Key::End) {
                    self.grid.preferred_x = None;
                    self.move_to(self.data.page.items.len().saturating_sub(1), shift);
                }
            }
            if !self.preview {
                let rows = self.grid.rows.max(1) as isize;
                if take(Key::PageUp) {
                    self.vertical(-rows, shift);
                }
                if take(Key::PageDown) {
                    self.vertical(rows, shift);
                }
            }
        }
        if self.selection.is_empty() {
            return;
        }
        if shift && key(Key::Enter) {
            take(Key::Enter);
            self.external(s);
        } else if !cmd && (key(Key::Enter) || (!media && key(Key::Space))) {
            take(Key::Space);
            take(Key::Enter);
            self.set_preview(!self.preview);
        }
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy))) || cmd && key(Key::C) {
            self.copy(s);
        }
        if key(Key::Delete) {
            self.trash(s);
        }
        if !cmd && !modifiers.alt {
            if key(Key::F) && !shift {
                self.favorite(s);
            }
            for (rating, k) in [
                Key::Num0,
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
            ]
            .into_iter()
            .enumerate()
            {
                if key(k) {
                    self.edit(
                        s,
                        Patch {
                            rating: Some(rating as u8),
                            ..Default::default()
                        },
                    );
                }
            }
        }
    }
    pub fn copy(&self, s: &mut Shared) {
        s.action(
            platform::copy_files(&self.paths()),
            "文件已复制",
            "Files copied",
        );
    }
    pub fn drag(&mut self, ctx: &Context, s: &mut Shared) {
        self.grid.cancel();
        if let Err(e) = platform::drag_files(&self.paths()) {
            s.fail(e);
        }
        s.last_drag = Some(Instant::now());
        ctx.stop_dragging();
        ctx.request_repaint();
    }
    fn filters(&mut self, ui: &mut Ui, s: &mut Shared) {
        let en = s.prefs.en;
        let t = |a: &'static str, b: &'static str| tr(en, a, b);
        let w = ui.available_width();
        let n = self.data.page.total;
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.scope_name(en)).size(17.).strong());
            ui.label(RichText::new(n.to_string()).color(SUB));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                let modes = [
                    (Arrangement::Grid, ic::SQUARES_FOUR, t("网格", "Grid")),
                    (Arrangement::Justified, ic::ROWS, t("自适应", "Justified")),
                    (Arrangement::Masonry, ic::COLUMNS, t("瀑布流", "Masonry")),
                    (Arrangement::List, ic::LIST, t("列表", "List")),
                ];
                let mut chosen = None;
                if w >= 510. {
                    for (layout, ico, label) in modes.into_iter().rev() {
                        if icon(ui, ico, label, self.view == layout).clicked() {
                            chosen = Some(layout);
                        }
                    }
                } else {
                    let symbol = modes
                        .iter()
                        .find(|m| m.0 == self.view)
                        .map_or(ic::LAYOUT, |m| m.1);
                    ui.menu_button(format!("{symbol}  {}", ic::CARET_DOWN), |ui| {
                        for (layout, ico, label) in modes {
                            if ui
                                .selectable_label(self.view == layout, format!("{ico}  {label}"))
                                .clicked()
                            {
                                chosen = Some(layout);
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text(t("布局", "View mode"));
                }
                if let Some(view) = chosen {
                    self.view = view;
                    self.reveal = true;
                    s.prefs.list = false;
                    s.prefs.view = view;
                    s.save();
                }
                ui.add_space(6.);
                let sorts = [
                    ("added", t("导入时间", "Added")),
                    ("modified", t("修改时间", "Modified")),
                    ("name", t("名称", "Name")),
                    ("size", t("大小", "Size")),
                    ("rating", t("评分", "Rating")),
                    ("duration", t("时长", "Duration")),
                ];
                let active = self.q.sort.trim_start_matches('-');
                let title = sorts
                    .iter()
                    .find(|(id, _)| *id == active)
                    .map_or(sorts[0].1, |p| p.1);
                let asc = (active == "name") ^ self.q.sort.starts_with('-');
                ui.menu_button(
                    format!(
                        "{}  {}",
                        if asc {
                            ic::SORT_ASCENDING
                        } else {
                            ic::SORT_DESCENDING
                        },
                        if w < 605. { "" } else { title }
                    ),
                    |ui| {
                        for (id, label) in sorts {
                            if ui.selectable_label(label == title, label).clicked() {
                                self.q.sort = if label == title && !self.q.sort.starts_with('-') {
                                    format!("-{id}")
                                } else {
                                    id.into()
                                };
                                self.q.offset = 0;
                                ui.close();
                            }
                        }
                        ui.small(t("再次选择可反向排序", "Select again to reverse"));
                    },
                );
                if icon(
                    ui,
                    ic::FOLDER_STAR,
                    t("保存为智能文件夹", "Save smart folder"),
                    false,
                )
                .clicked()
                {
                    self.save_smart();
                }
                ui.menu_button(
                    format!(
                        "{} {}",
                        ic::FUNNEL_SIMPLE,
                        if w < 565. { "" } else { t("筛选", "Filter") }
                    ),
                    |ui| {
                        ui.set_width(238.);
                        ui.label(t("类型", "Type"));
                        ui.horizontal_wrapped(|ui| {
                            for k in KINDS {
                                if ui.selectable_label(self.q.kind == k, kind(en, k)).clicked() {
                                    self.q.kind = k.into();
                                    self.q.offset = 0;
                                }
                            }
                        });
                        section(ui, t("最低评分", "Minimum stars"));
                        ui.horizontal(|ui| {
                            for v in 0..=5 {
                                if ui
                                    .selectable_value(
                                        &mut self.q.min_rating,
                                        v,
                                        if v == 0 {
                                            t("不限", "Any").into()
                                        } else {
                                            v.to_string()
                                        },
                                    )
                                    .changed()
                                {
                                    self.q.offset = 0;
                                }
                            }
                        });
                        section(ui, t("相近颜色", "Similar color"));
                        ui.horizontal_wrapped(|ui| {
                            for hex in [
                                "#de4040", "#ef8638", "#e6ce52", "#4ba860", "#53bfd1", "#4378da",
                                "#915edf", "#df78bc", "#f2f2f2", "#858585", "#202020",
                            ] {
                                let c = Color32::from_hex(hex).unwrap();
                                let (r, a) = ui.allocate_exact_size(vec2(24., 24.), Sense::click());
                                ui.painter().circle_filled(
                                    r.center(),
                                    if a.hovered() { 11. } else { 9. },
                                    c,
                                );
                                if hex == self.q.color {
                                    ui.painter().circle_stroke(
                                        r.center(),
                                        11.,
                                        Stroke::new(1_f32, FG),
                                    );
                                }
                                if a.clicked() {
                                    self.q.color = if hex == self.q.color {
                                        String::new()
                                    } else {
                                        hex.into()
                                    };
                                    self.q.offset = 0;
                                }
                            }
                        });
                        ui.small(t("基于已生成缩略图的主色", "From generated thumbnails"));
                        section(ui, t("扩展名", "Extension"));
                        if ui
                            .add(
                                TextEdit::singleline(&mut self.q.ext)
                                    .char_limit(20)
                                    .hint_text("png"),
                            )
                            .changed()
                        {
                            self.q.ext = self.q.ext.trim_start_matches('.').to_lowercase();
                            self.q.offset = 0;
                            self.data.debounce();
                        }
                        line(ui);
                        if ui.button(t("清除所有筛选", "Clear all filters")).clicked() {
                            self.clear();
                            ui.close();
                        }
                    },
                );
            });
        });
        let mut fields = vec![];
        if !self.q.folder.is_empty() {
            fields.push(format!("{} {}", ic::FOLDER, self.q.folder));
        }
        if !self.q.tag.is_empty() {
            fields.push(format!("{} {}", ic::TAG, self.q.tag));
        }
        if !self.q.ext.is_empty() {
            fields.push(self.q.ext.clone());
        }
        if self.q.min_rating > 0 {
            fields.push(format!("{} {}+", ic::STAR, self.q.min_rating));
        }
        if !self.q.color.is_empty() {
            fields.push(self.q.color.clone());
        }
        if w > 450. || !fields.is_empty() || !self.q.kind.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().button_padding = vec2(8., 3.);
                ui.spacing_mut().item_spacing.x = 4.;
                if w > 450. {
                    for k in &KINDS[..6] {
                        let on = *k == self.q.kind;
                        let label = kind(en, k);
                        let name = if !k.is_empty() && w > 600. {
                            format!("{}  {}", glyph(k), label)
                        } else {
                            label.to_string()
                        };
                        if ui
                            .add(
                                Button::new(RichText::new(name).size(13.).color(if on {
                                    ACC
                                } else {
                                    SUB
                                }))
                                .selected(on)
                                .frame_when_inactive(on),
                            )
                            .clicked()
                        {
                            self.q.kind = k.to_string();
                            self.q.offset = 0;
                        }
                    }
                }
                if !self.q.kind.is_empty()
                    && (w <= 450. || !KINDS[..6].contains(&self.q.kind.as_str()))
                {
                    fields.push(kind(en, &self.q.kind).into());
                }
                if !fields.is_empty()
                    && ui
                        .add(
                            Button::new(
                                RichText::new(format!("{}  {}", fields.join(" · "), ic::X))
                                    .color(ACC),
                            )
                            .truncate(),
                        )
                        .clicked()
                {
                    self.clear();
                }
            });
        }
        ui.add_space(4.);
    }
    pub fn gallery(&mut self, ui: &mut Ui, s: &mut Shared) {
        let en = s.prefs.en;
        let t = |a: &'static str, b: &'static str| tr(en, a, b);
        self.filters(ui, s);
        if let Some(error) = &self.data.error {
            ui.colored_label(BAD, error);
            if ui.button(t("重试", "Retry")).clicked() {
                self.data.refresh();
            }
            return;
        }
        let n = self.data.page.items.len();
        if n == 0 {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.38 - 80.).max(12.));
                if s.imports.busy() || self.data.loading() {
                    ui.spinner();
                    ui.label(t("正在读取素材…", "Reading assets…"));
                } else if self.data.libs.is_empty() {
                    ui.add(Image::new(&s.logo).fit_to_exact_size(vec2(82., 82.)));
                    ui.add_space(8.);
                    ui.heading(t("添加第一个素材库", "Add your first library"));
                    ui.add_space(2.);
                    ui.colored_label(
                        SUB,
                        t(
                            "将文件夹或 .library 素材库拖到这里，原文件保留在原位。",
                            "Drop a folder or a .library package here. Files stay in place.",
                        ),
                    );
                    ui.add_space(12.);
                    if ui
                        .add(primary(format!(
                            "{}  {}",
                            ic::FOLDER_PLUS,
                            t("选择文件夹", "Choose folder")
                        )))
                        .clicked()
                    {
                        self.add(s);
                    }
                    if ui
                        .add(
                            Button::new(t("或导入单独文件", "Or import individual files"))
                                .frame(false),
                        )
                        .clicked()
                    {
                        self.files(s);
                    }
                } else {
                    ui.label(RichText::new(ic::FILE_SEARCH).size(41.).color(SUB));
                    ui.heading(t("没有匹配的素材", "No matches"));
                    if ui.button(t("清除筛选", "Clear filters")).clicked() {
                        self.clear();
                    }
                    if ui.button(t("添加素材库", "Add library")).clicked() {
                        self.add(s);
                    }
                }
            });
            return;
        }
        let w = (ui.available_width() - 5.).max(1.);
        let height = ui.available_height().max(1.);
        let viewport = ui.available_rect_before_wrap();
        let list = self.view == Arrangement::List;
        if !list && ui.rect_contains_pointer(viewport) {
            let zoom = ui.input(|i| i.zoom_delta());
            if zoom != 1. {
                self.thumb = (self.thumb * zoom).clamp(96., 316.);
                s.prefs.thumb = self.thumb;
                self.grid.save_zoom = Some(Instant::now());
            }
        }
        if self
            .grid
            .save_zoom
            .is_some_and(|at| at.elapsed() > Duration::from_millis(450))
        {
            self.grid.save_zoom = None;
            s.save();
        }
        let old = &self.grid.plan;
        let resize =
            old.view != self.view || (old.width - w).abs() > 0.1 || self.thumb != old.thumb;
        let reset = std::mem::take(&mut self.data.reset_scroll);
        let plan = arrangement::Placement::new(&self.data.page.items, w, self.thumb, self.view);
        let mut offset = self.grid.offset;
        if reset {
            offset = 0.;
            self.grid.preferred_x = None;
        } else if resize {
            if let Some(anchor) = plan.bounds.get(self.grid.first) {
                offset = anchor.top();
            }
            self.grid.preferred_x = None;
        }
        let reveal = std::mem::take(&mut self.reveal);
        if (reveal || resize && !reset)
            && let Some(idx) = self.position()
        {
            let cell = plan.bounds[idx];
            if cell.top() < offset || cell.height() > height {
                offset = cell.top();
            } else if cell.bottom() > offset + height {
                offset = cell.bottom() - height;
            }
        }
        self.columns = plan.columns;
        self.grid.rows = (height / (plan.height / (n.div_ceil(plan.columns)) as f32))
            .floor()
            .max(1.) as usize;
        self.grid.plan = plan;
        ui.spacing_mut().item_spacing.y = 0.;
        let blank = ui.interact(
            viewport.shrink2(vec2(3., 0.)),
            ui.id().with("blank"),
            Sense::click_and_drag(),
        );
        let mut area = ScrollArea::vertical()
            .auto_shrink([false, false])
            .scroll_source(egui::scroll_area::ScrollSource {
                drag: false,
                ..Default::default()
            })
            .id_salt("assets");
        if reset || resize || reveal {
            area = area.vertical_scroll_offset(offset);
        }
        let out = area.show_viewport(ui, |ui, visible| {
            ui.set_min_height(self.grid.plan.height);
            let origin = ui.max_rect().min.to_vec2();
            for idx in 0..n {
                let local = self.grid.plan.bounds[idx];
                if !visible.intersects(local) {
                    continue;
                }
                let r = local.translate(origin);
                let a = &self.data.page.items[idx];
                let response =
                    ui.interact(r, ui.id().with(("asset", a.id)), Sense::click_and_drag());
                #[cfg(feature = "capture")]
                self.grid.cells.push((a.id, r));
                let selected = self.selection.contains(&a.id);
                let moving = is_media(a) || gif(a);
                let img = image_rect(r, list);
                let thumbnail = s.cache.get(a, false);
                let scrub = scrub_area(r, list, a, thumbnail.as_ref());
                #[cfg(feature = "capture")]
                self.grid.zones.push((a.id, scrub));
                let on_art = list
                    || ui.input(|i| i.pointer.hover_pos().is_some_and(|pos| img.contains(pos)));
                let now = if moving && !s.prefs.hover_off && response.hovered() && on_art {
                    self.grid.play(
                        ui,
                        a,
                        scrub,
                        response.clicked(),
                        if a.kind == "video" {
                            !s.prefs.video_sound
                        } else {
                            s.prefs.silent_audio
                        },
                    )
                } else {
                    None
                };
                paint_item(
                    ui,
                    r,
                    &response,
                    (thumbnail, s.cache.pending(a)),
                    a,
                    selected,
                    list,
                    now.as_ref(),
                    scrub,
                );
                let name = a.name.clone();
                if response.clicked() || response.secondary_clicked() || response.drag_started() {
                    self.grid.preferred_x = None;
                    response.surrender_focus();
                }
                if response.double_clicked() {
                    self.select(idx, false, false);
                    self.set_preview(true);
                } else if response.clicked() {
                    let m = ui.input(|i| i.modifiers);
                    self.select(idx, m.command, m.shift);
                } else if response.secondary_clicked() && !selected {
                    self.select(idx, false, false);
                }
                if response.drag_started_by(PointerButton::Primary) {
                    if !selected {
                        self.select(idx, false, false);
                    }
                    self.drag(ui.ctx(), s);
                }
                response.context_menu(|ui| {
                    if ui
                        .button(t("快速预览    Space", "Quick look    Space"))
                        .clicked()
                    {
                        self.set_preview(true);
                        ui.close();
                    }
                    if ui
                        .button(t(
                            "在新窗口预览    Ctrl+Shift+N",
                            "Preview in new window    Ctrl+Shift+N",
                        ))
                        .clicked()
                    {
                        s.open = Some(self.q.clone());
                        s.open_asset = self.selection.last().copied();
                        ui.close();
                    }
                    if ui
                        .button(t("使用默认程序打开", "Open externally"))
                        .clicked()
                    {
                        self.external(s);
                        ui.close();
                    }
                    if ui.button(t("显示文件位置", "Reveal in folder")).clicked() {
                        self.reveal_file(s);
                        ui.close();
                    }
                    if ui
                        .button(t("复制文件    Ctrl+C", "Copy files    Ctrl+C"))
                        .clicked()
                    {
                        self.copy(s);
                        ui.close();
                    }
                    if ui
                        .button(t("切换收藏    F", "Toggle favorite    F"))
                        .clicked()
                    {
                        self.favorite(s);
                        ui.close();
                    }
                    if ui.button(t("AI 整理", "AI organization")).clicked() {
                        self.ai_open = true;
                        ui.close();
                    }
                    if self.selection.len() == 2
                        && ui.button(t("对比所选", "Compare pair")).clicked()
                    {
                        self.compare_pair();
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .button(if self.q.trashed {
                            t("还原", "Restore")
                        } else {
                            t("移入回收站", "Move to trash")
                        })
                        .clicked()
                    {
                        self.trash(s);
                        ui.close();
                    }
                });
                let response = response.on_hover_cursor(CursorIcon::PointingHand);
                if moving {
                    if now.as_ref().is_some_and(|n| n.error) {
                        response.on_hover_text(self.grid.player.error().unwrap_or_default());
                    }
                } else {
                    if name.chars().count() as f32 * 10.
                        > (r.width() - if list { 183. } else { 12. })
                    {
                        response.on_hover_text(name);
                    }
                }
            }
        });
        self.grid.offset = out.state.offset.y;
        self.grid.first = self
            .grid
            .plan
            .bounds
            .iter()
            .position(|r| r.center().y >= self.grid.offset)
            .unwrap_or(n - 1);
        if blank.clicked() && !ui.input(|i| i.modifiers.command || i.modifiers.shift) {
            self.selection.clear();
            self.anchor = None;
            self.grid.preferred_x = None;
            blank.surrender_focus();
        }
        if blank.drag_started_by(PointerButton::Primary)
            && let Some(start) = ui.input(|i| i.pointer.press_origin())
        {
            self.grid.marquee = Some(Marquee {
                origin: start + vec2(0., self.grid.offset),
                prior: if ui.input(|i| i.modifiers.command || i.modifiers.shift) {
                    self.selection.clone()
                } else {
                    vec![]
                },
            });
        }
        let ending = blank.drag_stopped_by(PointerButton::Primary);
        if !ending && !blank.dragged_by(PointerButton::Primary) {
            self.grid.marquee = None;
        }
        if let Some(m) = &self.grid.marquee
            && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        {
            let rect = Rect::from_two_pos(m.origin - vec2(0., self.grid.offset), p);
            let clip = out.inner_rect.intersect(rect);
            let painter = ui.painter_at(out.inner_rect);
            painter.rect_filled(clip, 2, Color32::from_rgba_unmultiplied(130, 184, 255, 42));
            painter.rect_stroke(
                clip,
                2,
                Stroke::new(1_f32, ACC.gamma_multiply(0.75)),
                StrokeKind::Inside,
            );
            self.selection.clone_from(&m.prior);
            for (idx, a) in self.data.page.items.iter().enumerate() {
                let pos = out.inner_rect.min.to_vec2() - vec2(0., self.grid.offset);
                if rect.intersects(self.grid.plan.bounds[idx].translate(pos))
                    && !self.selection.contains(&a.id)
                {
                    self.selection.push(a.id);
                }
            }
            self.anchor = self.selection.first().copied();
            let edge = (height * 0.25).min(10.);
            let delta = p.y - p.y.clamp(viewport.top() + edge, viewport.bottom() - edge);
            if !ending && delta != 0. {
                let mut state = out.state;
                state.offset.y = (state.offset.y + delta.clamp(-12., 12.)).max(0.);
                state.store(ui.ctx(), out.id);
                ui.ctx().request_repaint();
            }
        }
        if ending {
            self.grid.marquee = None;
            ui.ctx().request_repaint();
        }
    }
}
fn image_rect(r: Rect, list: bool) -> Rect {
    if list {
        Rect::from_min_size(r.min + vec2(6., 4.), vec2(59., 42.))
    } else {
        Rect::from_min_max(r.min, r.max - vec2(0., 25.))
    }
}
pub fn scrub_area(r: Rect, list: bool, a: &Asset, thumb: Option<&TextureHandle>) -> Rect {
    let img = image_rect(r, list);
    let w = r.width() - 183.;
    if a.kind == "audio" && list && w > 380. && thumb.is_some() {
        Rect::from_min_size(
            pos2(r.left() + 82. + w * 0.55, r.top() + 6.),
            vec2(w * 0.45 - 12., r.height() - 12.),
        )
    } else if list && a.kind != "audio" {
        r
    } else {
        thumb.map_or(img, |t| fit(img, t.size_vec2()))
    }
}
fn truncated(p: &Painter, at: Pos2, text: String, width: f32, font: f32, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text, FontId::proportional(font), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(8.));
    let g = p.layout_job(job);
    p.galley(at - vec2(0., g.size().y / 2.), g, color);
}
#[allow(clippy::too_many_arguments)]
fn paint_item(
    ui: &Ui,
    r: Rect,
    res: &Response,
    (thumbnail, pending): (Option<TextureHandle>, bool),
    a: &Asset,
    selected: bool,
    list: bool,
    playing: Option<&NowPlaying>,
    scrub: Rect,
) {
    let p = ui.painter_at(r);
    let img = image_rect(r, list);
    let hot = res.hovered();
    let active = playing.filter(|m| !m.error);
    let fill = if selected {
        ACTIVE
    } else if res.is_pointer_button_down_on() {
        FIELD
    } else if hot {
        BAR
    } else {
        Color32::TRANSPARENT
    };
    let caption = Rect::from_min_max(pos2(r.left(), img.bottom() + 2.), r.max);
    p.rect_filled(if list { r } else { caption }, 4, fill);
    let tex = active.and_then(|v| v.frame.clone()).or(thumbnail);
    let art = if let Some(t) = &tex {
        let dest = fit(img, t.size_vec2());
        draw_texture(ui, t, dest, 4);
        dest
    } else {
        p.rect_filled(img, 4, PANE);
        p.text(
            img.center(),
            Align2::CENTER_CENTER,
            glyph(&a.kind),
            FontId::proportional(if list { 22. } else { 34. }),
            if pending { FIELD } else { SUB },
        );
        img
    };
    let ext = a.ext.to_uppercase();
    let badge = if let Some(now) = active.filter(|n| n.duration > 0.) {
        if img.width() > 132. || list {
            format!("{} / {}", clock_floor(now.time), clock(now.duration))
        } else {
            clock_floor(now.time)
        }
    } else if a.duration > 0. {
        format!("{} {}", glyph(&a.kind), clock(a.duration))
    } else {
        ext.clone()
    };
    if !list && !badge.is_empty() && (hot || a.kind != "image" || gif(a)) && img.width() >= 48. {
        let rect = if art.width() > 75. { art } else { img };
        let g = p.layout_no_wrap(
            badge.chars().take(18).collect(),
            FontId::proportional(11.5),
            Color32::WHITE,
        );
        let at = rect.right_bottom() - g.size() - vec2(8., if active.is_some() { 10. } else { 6. });
        p.rect_filled(
            Rect::from_min_size(at, g.size()).expand2(vec2(4., 1.)),
            3,
            Color32::from_black_alpha(166),
        );
        p.galley(at, g, FG);
    }
    let waveform = list && a.kind == "audio" && scrub.left() > img.right();
    if waveform && let Some(t) = &tex {
        draw_texture(ui, t, scrub, 3);
    }
    if let Some(now) = active {
        let strip = scrub;
        let track = Rect::from_min_max(strip.left_bottom() - vec2(0., 3.), strip.right_bottom());
        p.rect_filled(track, 1, Color32::from_white_alpha(48));
        let x = track.left() + track.width() * now.progress;
        p.rect_filled(
            Rect::from_min_max(track.min, pos2(x, track.bottom())),
            1,
            ACC,
        );
        if a.kind == "audio" {
            p.line_segment(
                [pos2(x, scrub.top()), pos2(x, scrub.bottom())],
                Stroke::new(1.5_f32, ACC),
            );
        }
    }
    let title = if list {
        pos2(r.left() + 76., r.center().y - 9.)
    } else {
        pos2(r.left() + 5., r.bottom() - 12.)
    };
    let w = if list {
        r.width() - 183.
    } else {
        r.width() - if a.favorite { 30. } else { 10. }
    };
    let color = if selected { Color32::WHITE } else { FG };
    if list {
        let width = if waveform { w * 0.55 } else { w };
        let mut desc = vec![ext];
        if a.width > 0 && a.height > 0 {
            desc.push(format!("{} × {}", a.width, a.height));
        }
        if a.duration > 0. {
            desc.push(badge);
        }
        if a.rating > 0 {
            desc.push("★".repeat(a.rating as usize));
        }
        if !a.tags.is_empty() {
            desc.push(a.tags.join("  "));
        }
        truncated(&p, title, a.name.clone(), width, 14., color);
        truncated(
            &p,
            title + vec2(0., 18.),
            desc.join("   ·   "),
            width,
            12.,
            SUB,
        );
        p.text(
            r.right_center() - vec2(10., 0.),
            Align2::RIGHT_CENTER,
            size(a.size),
            FontId::proportional(13.),
            SUB,
        );
    } else {
        truncated(&p, title, a.name.clone(), w, 13., color);
        if a.rating > 0 {
            let stars = "★".repeat(a.rating as usize);
            let g = p.layout_no_wrap(
                stars,
                FontId::proportional(12.),
                Color32::from_rgb(255, 211, 123),
            );
            let pos = art.left_top() + vec2(7., 4.);
            p.rect_filled(
                Rect::from_min_size(pos, g.size()).expand2(vec2(3., 1.)),
                3,
                Color32::from_black_alpha(160),
            );
            p.galley(pos, g, FG);
        }
    }
    if a.favorite {
        p.text(
            pos2(r.right() - if list { 93. } else { 13. }, title.y),
            Align2::CENTER_CENTER,
            ic::HEART,
            FontId::proportional(15.),
            ACC,
        );
    }
}
fn clock_floor(n: f64) -> String {
    clock(n.floor())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_preserves_column_on_short_row_and_list_moves_once() {
        let mut b = Browser::new(&Preferences::default(), Query::default());
        b.data.page.items = (1..=8)
            .map(|id| Asset {
                id,
                ..Default::default()
            })
            .collect();
        b.data.page.total = 8;
        b.grid.plan =
            arrangement::Placement::new(&b.data.page.items, 542., 174., Arrangement::Grid);
        b.select(2, false, false);
        b.vertical(-1, false);
        assert_eq!(b.selection, [3]);
        b.vertical(1, false);
        assert_eq!(b.selection, [6]);
        b.vertical(1, true);
        assert_eq!(b.selection, [6, 7, 8]);
        b.vertical(-1, false);
        assert_eq!(b.selection, [6]);
        b.grid.plan =
            arrangement::Placement::new(&b.data.page.items, 542., 174., Arrangement::List);
        b.vertical(1, false);
        assert_eq!(b.selection, [7]);
        b.set_preview(true);
        b.step(-1, false);
        assert!(b.preview);
        assert_eq!(b.selection, [6]);
        b.set_preview(false);
        assert!(b.reveal);
    }
}
