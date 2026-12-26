use crate::*;
use egui::{self, Ui, *};
use egui_phosphor::regular as ic;
use std::collections::HashMap;
#[derive(Default)]
struct Draft {
    name: String,
    tags: String,
    folder: String,
    url: String,
    note: String,
    revision: i64,
    remove: bool,
}
#[derive(Default)]
pub struct Editor {
    saved: HashMap<Vec<i64>, Draft>,
    ids: Vec<i64>,
    draft: Draft,
    pub dirty: bool,
}
impl Editor {
    #[cfg(feature = "capture")]
    pub fn demo_draft(&mut self, ids: &[i64], asset: &Asset) {
        self.sync(ids, asset);
        self.draft.note = "Notes for review.".to_owned();
        self.dirty = true;
    }
    pub fn any(&self) -> bool {
        self.dirty || !self.saved.is_empty()
    }
    fn sync(&mut self, ids: &[i64], a: &Asset) {
        if self.ids != ids {
            if self.dirty {
                self.saved.insert(
                    std::mem::take(&mut self.ids),
                    std::mem::take(&mut self.draft),
                );
            }
            self.ids = ids.to_vec();
            if let Some(d) = self.saved.remove(ids) {
                self.draft = d;
                self.dirty = true;
                return;
            }
            self.dirty = false;
            self.draft = Draft::default();
        }
        if !self.dirty && ids.len() == 1 {
            self.draft = Draft {
                name: a.name.clone(),
                tags: a.tags.join(", "),
                folder: a.folder.clone(),
                note: a.note.clone(),
                url: a.url.clone(),
                revision: a.revision,
                remove: false,
            };
        }
    }
}
fn row(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [63., 20.],
            Label::new(RichText::new(label).size(12.).color(SUB)).halign(Align::Min),
        );
        ui.add(Label::new(RichText::new(value).size(13.)).truncate())
            .on_hover_text(value);
    });
}
fn field(ui: &mut Ui, label: &str, value: &mut String, lines: usize, hint: &str) -> bool {
    ui.add_space(3.);
    ui.label(RichText::new(label).color(SUB).size(12.));
    let edit = if lines > 1 {
        TextEdit::multiline(value).desired_rows(lines)
    } else {
        TextEdit::singleline(value)
    };
    ui.add(
        edit.hint_text(RichText::new(hint).color(SUB))
            .margin(Margin::symmetric(7, 4))
            .desired_width(f32::INFINITY),
    )
    .changed()
}
fn tags(s: &str) -> Vec<String> {
    s.split([',', '，', ';', '；', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
impl Browser {
    pub fn apply(&mut self, s: &mut Shared, ids: Vec<i64>, patch: Patch) {
        let content = patch.tags.is_some()
            || !patch.add_tags.is_empty()
            || !patch.remove_tags.is_empty()
            || patch.name.is_some()
            || patch.url.is_some()
            || patch.note.is_some()
            || patch.folder.is_some();
        match s.cat.patch(&ids, &patch) {
            Ok(()) => {
                if let Some(trashed) = patch.trashed {
                    let mut undo = Patch {
                        trashed: Some(!trashed),
                        ..Default::default()
                    };
                    undo.expected_revision = patch.expected_revision.map(|v| v + 1);
                    undo.expected_revisions = patch
                        .expected_revisions
                        .iter()
                        .map(|(&id, &rev)| (id, rev + 1))
                        .collect();
                    self.undo = Some((ids.clone(), undo, Instant::now()));
                }
                if ids == self.editor.ids {
                    if content {
                        self.editor.dirty = false;
                        self.editor.draft = Draft::default();
                    } else if self.editor.dirty
                        && patch.expected_revision == Some(self.editor.draft.revision)
                    {
                        self.editor.draft.revision += 1;
                    }
                }
                // Reflect the committed version immediately, even if an older query is in flight.
                if let [id] = ids.as_slice()
                    && let Some(a) = self.data.page.items.iter_mut().find(|a| a.id == *id)
                    && let Ok(fresh) = s.cat.get(*id)
                {
                    *a = fresh;
                }
                self.data.committed();
                s.say(tr(s.prefs.en, "已保存到本机", "Saved locally"));
            }
            Err(e) if e.to_string().starts_with("Revision conflict") => {
                s.fail(tr(
                    s.prefs.en,
                    "素材已在其他位置修改，本次更改未写入，请刷新后重试。",
                    "Assets changed elsewhere. No changes were saved. Refresh and retry.",
                ));
                self.data.committed();
            }
            Err(e) => s.fail(e),
        }
    }
    pub fn edit(&mut self, s: &mut Shared, mut p: Patch) {
        if self.selection.is_empty() {
            return;
        }
        if self.selection.len() > 1 {
            let selected: std::collections::HashSet<_> = self.selection.iter().copied().collect();
            p.expected_revisions = self
                .data
                .page
                .items
                .iter()
                .filter(|a| selected.contains(&a.id))
                .map(|a| (a.id, a.revision))
                .collect();
            if p.expected_revisions.len() != selected.len() {
                s.fail(tr(s.prefs.en, "请重新选择素材", "Reselect assets"));
                return;
            }
            if p.trashed.is_none() {
                self.pending = Some((self.selection.clone(), p));
                return;
            }
        }
        if self.selection.len() == 1 && p.expected_revision.is_none() {
            p.expected_revision = self.selected().map(|a| a.revision);
        }
        self.apply(s, self.selection.clone(), p);
    }
    pub fn favorite(&mut self, s: &mut Shared) {
        let next = !self.selected().is_some_and(|a| a.favorite);
        self.edit(
            s,
            Patch {
                favorite: Some(next),
                ..Default::default()
            },
        );
    }
    pub fn trash(&mut self, s: &mut Shared) {
        self.edit(
            s,
            Patch {
                trashed: Some(!self.q.trashed),
                ..Default::default()
            },
        );
    }
    pub fn reveal_file(&self, s: &mut Shared) {
        if let Some(a) = self.selected()
            && let Err(e) = platform::reveal(&a.path)
        {
            s.fail(e);
        }
    }
    pub fn external(&self, s: &mut Shared) {
        if let Some(a) = self.selected()
            && let Err(e) = platform::open(&a.path)
        {
            s.fail(e);
        }
    }
    pub fn inspector(&mut self, ui: &mut Ui, s: &mut Shared) {
        let en = s.prefs.en;
        let t = |a: &'static str, b: &'static str| tr(en, a, b);
        let Some(a) = self.selected().cloned() else {
            ui.label(RichText::new(t("素材概览", "Overview")).strong().size(15.));
            line(ui);
            ScrollArea::vertical().show(ui, |ui| {
                let f = &self.data.facets;
                let count = if self.q.libraries.is_empty() {
                    self.data.libs.len()
                } else {
                    self.q.libraries.len()
                };
                ui.label(
                    RichText::new(format!(
                        "{} {}   ·   {} {}",
                        count,
                        t("个库", "libraries"),
                        f.all,
                        t("项素材", "assets")
                    ))
                    .color(SUB),
                );
                if f.all > 0 {
                    ui.add_space(6.);
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 6.), Sense::hover());
                    let mut x = rect.left();
                    for (i, (k, n)) in f.kinds.iter().enumerate() {
                        let color = [
                            ACC,
                            OK,
                            Color32::from_rgb(184, 158, 231),
                            Color32::from_rgb(226, 185, 118),
                            SUB,
                        ][i % 5];
                        let end = x + rect.width() * (*n as f32 / f.all as f32);
                        ui.painter().rect_filled(
                            Rect::from_min_max(pos2(x, rect.top()), pos2(end - 1., rect.bottom())),
                            2,
                            color,
                        );
                        x = end;
                        ui.horizontal(|ui| {
                            ui.colored_label(color, glyph(k));
                            if ui
                                .add(Button::new(kind(en, k)).frame_when_inactive(false))
                                .clicked()
                            {
                                self.q.kind = k.clone();
                                self.q.offset = 0;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.colored_label(SUB, n.to_string());
                            });
                        });
                    }
                    line(ui);
                }
                section(ui, t("常用快捷键", "SHORTCUTS"));
                for (key, title) in [
                    ("← ↑ ↓ →", t("切换素材", "Navigate")),
                    ("Shift + →", t("连续选择", "Extend selection")),
                    ("Ctrl+O", t("导入文件", "Import files")),
                    ("Ctrl+N", t("新建窗口", "New window")),
                    ("Ctrl+F", t("查找素材", "Find assets")),
                    ("Space", t("快速预览 / 剪辑", "Preview / trim")),
                    ("Ctrl+C", t("复制原文件", "Copy files")),
                    ("0 – 5", t("评分", "Rate")),
                    ("F", t("切换收藏", "Favorite")),
                    ("Tab", t("隐藏或恢复两栏", "Toggle panels")),
                    ("F5", t("扫描新增与变更", "Scan for changes")),
                ] {
                    row(ui, key, title);
                }
                line(ui);
                if ui
                    .button(format!(
                        "{}  {}",
                        ic::GLOBE,
                        t("网页与 Agent 访问", "Web & Agent access")
                    ))
                    .clicked()
                {
                    self.open_access();
                }
                ui.add_space(4.);
                ui.label(
                    RichText::new(t(
                        "生成访问密钥后，可在浏览器查看素材，或连接 MCP 客户端。",
                        "Issue an access key to browse the library or connect an MCP client.",
                    ))
                    .size(12.)
                    .color(SUB),
                );
            });
            return;
        };
        let n = self.selection.len();
        let one = n == 1;
        self.editor.sync(&self.selection, &a);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if one {
                    t("素材属性", "Inspector").to_owned()
                } else {
                    format!("{} {}", n, t("项已选", "selected"))
                })
                .size(15.)
                .strong(),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon(ui, ic::HEART, t("收藏  F", "Favorite  F"), a.favorite).clicked() {
                    self.favorite(s);
                }
                if icon(
                    ui,
                    if a.trashed {
                        ic::ARROW_U_UP_LEFT
                    } else {
                        ic::TRASH
                    },
                    if a.trashed {
                        t("还原", "Restore")
                    } else {
                        t("移入回收站", "Trash")
                    },
                    false,
                )
                .clicked()
                {
                    self.trash(s);
                }
            });
        });
        ui.add_space(1.);
        if self.editor.dirty {
            let allow_keys = !self.modal_open()
                && !egui::Popup::is_any_open(ui.ctx())
                && ui.input(|i| i.focused)
                && ui.memory(|m| m.top_modal_layer().is_none());
            egui::TopBottomPanel::bottom(ui.id().with("save_changes"))
                .show_separator_line(false)
                .frame(bg(PANE, 0, 4))
                .show_inside(ui, |ui| {
                    let e = &mut self.editor;
                    let d = &mut e.draft;
                    let conflict = one && e.dirty && d.revision != a.revision;
                    if conflict {
                        ui.colored_label(
                            BAD,
                            t(
                                "素材已变更，请先复制草稿再重新载入。",
                                "Changed elsewhere. Copy your draft before reloading.",
                            ),
                        );
                    }
                    let mut patch = None;
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui| {
                        let valid = e.dirty && !conflict && (!one || !d.name.trim().is_empty());
                        if ui
                            .add_enabled(valid, primary(t("保存更改", "Save")))
                            .on_hover_text("Ctrl+S")
                            .clicked()
                            || valid
                                && allow_keys
                                && ui.is_enabled()
                                && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S))
                        {
                            let tags = tags(&d.tags);
                            patch = Some(if one {
                                Patch {
                                    name: (d.name != a.name).then(|| d.name.clone()),
                                    tags: (d.tags != a.tags.join(", ")).then_some(tags),
                                    folder: (d.folder != a.folder).then(|| d.folder.clone()),
                                    note: (d.note != a.note).then(|| d.note.clone()),
                                    url: (d.url != a.url).then(|| d.url.clone()),
                                    expected_revision: Some(d.revision),
                                    ..Default::default()
                                }
                            } else {
                                let mut p = Patch {
                                    folder: (!d.folder.trim().is_empty()).then(|| d.folder.clone()),
                                    ..Default::default()
                                };
                                if d.remove {
                                    p.remove_tags = tags
                                } else {
                                    p.add_tags = tags
                                }
                                p
                            });
                        }
                        if e.dirty && ui.button(t("重新载入", "Reload")).clicked() {
                            e.dirty = false;
                            *d = Draft::default();
                        }
                    });
                    if let Some(p) = patch {
                        self.edit(s, p);
                    }
                });
        }
        ScrollArea::vertical()
            .id_salt(("editor", a.id, self.preview))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                if !self.preview {
                    let w = ui.available_width();
                    let h =
                        (w * 0.6).min((ui.ctx().content_rect().height() * 0.19).clamp(84., 175.));
                    let (r, res) = ui.allocate_exact_size(vec2(w, h), Sense::click_and_drag());

                    if let Some(tex) = s.cache.get(&a, false) {
                        draw_texture(ui, &tex, fit(r, tex.size_vec2()), 4);
                    } else {
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            glyph(&a.kind),
                            FontId::proportional(43.),
                            SUB,
                        );
                    }
                    if matches!(a.kind.as_str(), "audio" | "video") {
                        ui.painter()
                            .circle_filled(r.center(), 17., Color32::from_black_alpha(165));
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            ic::PLAY,
                            FontId::proportional(19.),
                            FG,
                        );
                    }
                    if res.clicked() {
                        self.set_preview(true);
                    }
                    if res.drag_started_by(PointerButton::Primary) {
                        self.drag(ui.ctx(), s);
                    }
                    res.on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(t(
                            "单击预览，拖动导出",
                            "Click to preview, drag to another app",
                        ));
                }
                let mut opened = false;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    if !self.preview {
                        let media = matches!(a.kind.as_str(), "video" | "audio");
                        let label = if media {
                            t("预览与剪辑", "Play and trim")
                        } else {
                            t("预览", "Preview")
                        };
                        let symbol = if media { ic::PLAY } else { ic::ARROWS_OUT };
                        let title = format!("{symbol}  {label}");
                        let label_width = ui
                            .painter()
                            .layout_no_wrap(
                                title.clone(),
                                TextStyle::Button.resolve(ui.style()),
                                FG,
                            )
                            .size()
                            .x
                            + 2. * ui.spacing().button_padding.x;
                        let remaining = if n == 2 { 5. } else { 4. };
                        let needed =
                            label_width + remaining * (ICON_WIDTH + ui.spacing().item_spacing.x);
                        opened = if ui.available_width() >= needed.ceil() {
                            ui.button(title).clicked()
                        } else {
                            icon(ui, symbol, label, false).clicked()
                        };
                    }
                    if icon(
                        ui,
                        ic::COPY,
                        t("复制文件  Ctrl+C", "Copy files  Ctrl+C"),
                        false,
                    )
                    .clicked()
                    {
                        self.copy(s);
                    }
                    if icon(
                        ui,
                        ic::FOLDER_OPEN,
                        t("显示文件位置", "Show in folder"),
                        false,
                    )
                    .clicked()
                    {
                        self.reveal_file(s);
                    }
                    if icon(
                        ui,
                        ic::ARROW_SQUARE_OUT,
                        t("外部打开", "Open externally"),
                        false,
                    )
                    .clicked()
                    {
                        self.external(s);
                    }
                    if icon(ui, ic::SPARKLE, t("AI 整理", "AI organization"), false).clicked() {
                        self.ai_open = true;
                    }
                    if n == 2
                        && icon(ui, ic::COLUMNS, t("并排对比", "Compare pair"), self.compare)
                            .clicked()
                    {
                        if self.compare {
                            self.set_preview(false);
                        } else {
                            self.compare_pair();
                        }
                    }
                });
                if opened {
                    self.set_preview(true);
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    ui.spacing_mut().button_padding = vec2(3., 2.);
                    for i in 1..=5 {
                        if ui
                            .add(
                                Button::new(
                                    RichText::new(if i <= a.rating { "★" } else { "☆" })
                                        .size(18.)
                                        .color(if i <= a.rating { ACC } else { SUB }),
                                )
                                .frame_when_inactive(false)
                                .min_size(vec2(23., 24.)),
                            )
                            .clicked()
                        {
                            self.edit(
                                s,
                                Patch {
                                    rating: Some(if i == a.rating && one { 0 } else { i }),
                                    ..Default::default()
                                },
                            );
                        }
                    }
                    if let Ok(c) = Color32::from_hex(&a.color) {
                        let (r, response) = ui.allocate_exact_size(vec2(24., 22.), Sense::click());
                        ui.painter().circle_filled(r.center(), 9., c);
                        if response
                            .on_hover_text(format!(
                                "{}  ·  {}",
                                a.color,
                                t("查找相近色", "Similar colors")
                            ))
                            .clicked()
                        {
                            self.q.color = a.color.clone();
                            self.q.offset = 0;
                        }
                    }
                });
                let e = &mut self.editor;
                let d = &mut e.draft;
                if one {
                    e.dirty |= field(ui, t("显示名称", "Display name"), &mut d.name, 1, "");
                    if !a.tags.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            for tag in &a.tags {
                                if ui
                                    .add(
                                        Button::new(RichText::new(tag).color(ACC))
                                            .small()
                                            .truncate(),
                                    )
                                    .on_hover_text(tag)
                                    .clicked()
                                {
                                    self.q.tag = tag.clone();
                                    self.q.offset = 0;
                                }
                            }
                        });
                    }
                }
                e.dirty |= field(
                    ui,
                    if one {
                        t("标签", "Tags")
                    } else {
                        t("批量添加标签", "Batch tags")
                    },
                    &mut d.tags,
                    2,
                    t("多个标签用逗号分隔", "Separate with commas"),
                );
                if !one {
                    e.dirty |= ui
                        .checkbox(
                            &mut d.remove,
                            t("从选中项移除这些标签", "Remove these tags instead"),
                        )
                        .changed();
                }
                e.dirty |= field(
                    ui,
                    t("文件夹", "Folder"),
                    &mut d.folder,
                    1,
                    if one {
                        t("虚拟目录", "Virtual folder")
                    } else {
                        t("留空保持不变", "Blank keeps originals")
                    },
                );
                if one {
                    e.dirty |= field(ui, t("备注", "Notes"), &mut d.note, 3, "");
                    e.dirty |= field(ui, t("来源网址", "Source URL"), &mut d.url, 1, "https://");
                    if d.url.starts_with("https://") || d.url.starts_with("http://") {
                        if ui.link(t("访问来源", "Visit source")).clicked()
                            && let Err(err) = platform::open_url(&d.url)
                        {
                            s.fail(err);
                        }
                    }
                }
                if one {
                    line(ui);
                    let lib = self
                        .data
                        .libs
                        .iter()
                        .find(|l| l.id == a.library_id)
                        .map_or("—", |l| &l.name);
                    row(ui, t("素材库", "Library"), lib);
                    row(ui, t("格式", "Format"), &a.ext.to_uppercase());
                    row(ui, t("大小", "Size"), &size(a.size));
                    if a.width > 0 {
                        row(
                            ui,
                            t("尺寸", "Pixels"),
                            &format!("{} × {}", a.width, a.height),
                        );
                    }
                    if a.duration > 0. {
                        row(ui, t("时长", "Length"), &clock(a.duration));
                    }
                    if !a.color.is_empty() {
                        row(ui, t("主色", "Color"), &a.color);
                    }
                    ui.add_space(5.);
                    ui.add(
                        Label::new(
                            RichText::new(a.path.display().to_string())
                                .size(12.)
                                .color(SUB),
                        )
                        .wrap(),
                    );
                    if ui.small_button(t("复制路径", "Copy path")).clicked() {
                        ui.ctx().copy_text(a.path.display().to_string());
                        s.say(t("已复制路径", "Path copied"));
                    }
                }
            });
    }
    pub fn preview_ui(&mut self, ui: &mut Ui, s: &mut Shared) {
        let en = s.prefs.en;
        let t = |zh: &'static str, eng: &'static str| tr(en, zh, eng);
        let Some(item) = self.selected() else {
            self.set_preview(false);
            return;
        };
        let width = ui.available_width();
        let index = self
            .data
            .page
            .items
            .iter()
            .position(|v| v.id == item.id)
            .unwrap_or(0);

        let media = matches!(item.kind.as_str(), "video" | "audio");
        let picture = !self.compare && !media;
        let mut zoom_change = 1.;
        let mut native = false;
        let mut reset = false;
        let mut step = 0;
        let mut close = false;
        let title = if self.compare {
            t("对比", "Compare").into()
        } else {
            item.name.clone()
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            close = icon(ui, ic::X, t("返回素材  Esc", "Back to library  Esc"), false).clicked();
            if !self.compare {
                ui.add_enabled_ui(index > 0 || self.q.offset > 0, |ui| {
                    if icon(ui, ic::CARET_LEFT, t("上一项  ←", "Previous  ←"), false).clicked()
                    {
                        step = -1;
                    }
                });
                ui.add_enabled_ui(self.q.offset + index + 1 < self.data.page.total, |ui| {
                    if icon(ui, ic::CARET_RIGHT, t("下一项  →", "Next  →"), false).clicked()
                    {
                        step = 1;
                    }
                });
                if width > 580. || media && width > 420. {
                    ui.label(
                        RichText::new(format!(
                            "{} / {}",
                            self.q.offset + index + 1,
                            self.data.page.total
                        ))
                        .size(12.)
                        .color(SUB),
                    );
                    ui.add_space(5.);
                }
            }
            let reserve = if picture {
                if width > 470. { 175. } else { 107. }
            } else {
                0.
            };
            ui.add_sized(
                [(ui.available_width() - reserve).max(12.), 26.],
                Label::new(RichText::new(&title).strong())
                    .halign(Align::Min)
                    .truncate(),
            )
            .on_hover_text(&title);
            if picture {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon(
                        ui,
                        ic::CORNERS_OUT,
                        t("适应窗口", "Fit to window"),
                        (self.zoom - 1.).abs() < 0.001,
                    )
                    .clicked()
                    {
                        reset = true;
                    }
                    if width > 470.
                        && icon(ui, ic::MAGNIFYING_GLASS_PLUS, t("放大", "Zoom in"), false)
                            .clicked()
                    {
                        zoom_change = 1.25;
                    }
                    if ui
                        .add(Button::new("1 : 1").frame_when_inactive(false))
                        .on_hover_text(t("原始像素大小", "Actual pixel size"))
                        .clicked()
                    {
                        native = true;
                    }
                    if width > 470.
                        && icon(ui, ic::MAGNIFYING_GLASS_MINUS, t("缩小", "Zoom out"), false)
                            .clicked()
                    {
                        zoom_change = 0.8;
                    }
                });
            }
        });
        if close {
            self.set_preview(false);
            return;
        }
        if step != 0 {
            self.step(step, false);
        }
        let Some(a) = self.selected().cloned() else {
            return;
        };
        ui.add_space(3.);
        if self.compare && self.selection.len() == 2 {
            ui.columns(2, |cols| {
                for (i, col) in cols.iter_mut().enumerate() {
                    let Some(item) = self
                        .data
                        .page
                        .items
                        .iter()
                        .find(|v| v.id == self.selection[i])
                    else {
                        continue;
                    };
                    col.add(Label::new(&item.name).truncate())
                        .on_hover_text(&item.name);
                    let (r, _) = col.allocate_exact_size(col.available_size(), Sense::hover());
                    if let Some(tex) = s
                        .cache
                        .get(item, item.kind == "image")
                        .or_else(|| s.cache.get(item, false))
                    {
                        draw_texture(col, &tex, fit(r, tex.size_vec2()), 2);
                    } else {
                        col.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            glyph(&item.kind),
                            FontId::proportional(38.),
                            SUB,
                        );
                    }
                }
            });
        } else if matches!(a.kind.as_str(), "audio" | "video") {
            self.timeline.show(ui, &a.path, a.duration, en);
        } else {
            let motion = if a.ext.eq_ignore_ascii_case("gif") {
                self.motion.update(ui, &a.path, None).0
            } else {
                None
            };
            let Some(tex) = motion
                .or_else(|| s.cache.get(&a, a.kind == "image"))
                .or_else(|| s.cache.get(&a, false))
            else {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.37);
                    if s.cache.pending(&a) {
                        ui.spinner();
                    } else {
                        ui.colored_label(
                            SUB,
                            t(
                                "该格式没有可用的预览，或文件已移动。",
                                "No preview. Unsupported format or file moved.",
                            ),
                        );
                        if ui.button(t("外部打开", "Open externally")).clicked() {
                            self.external(s);
                        }
                    }
                });
                return;
            };
            let (rect, hit) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
            let dims = tex.size_vec2();
            let pixels = if a.kind == "image" && a.width > 0 && a.height > 0 {
                let orig = vec2(a.width as f32, a.height as f32);
                if (orig.x > orig.y) != (dims.x > dims.y) {
                    vec2(orig.y, orig.x)
                } else {
                    orig
                }
            } else {
                dims
            };
            let fitted = fit(rect, pixels).size();
            let dpi = ui.ctx().pixels_per_point();
            let pixel_zoom = pixels.x / dpi / fitted.x;
            let old = self.zoom;
            let mut origin = rect.center();
            if hit.hovered() {
                let (wheel, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
                zoom_change *= (wheel * 0.005).clamp(-1., 1.).exp() * pinch;
                origin = hit.hover_pos().unwrap_or(rect.center());
            }
            if hit.double_clicked() {
                if (self.zoom - 1.).abs() < 0.01 {
                    if (pixel_zoom - 1.).abs() < 0.01 {
                        zoom_change = 2.;
                    } else {
                        native = true;
                    }
                } else {
                    reset = true;
                }
            }
            if reset {
                self.zoom = 1.;
                self.pan = Vec2::ZERO;
            } else if native {
                self.zoom = pixel_zoom;
            } else if zoom_change != 1. {
                self.zoom = (self.zoom * zoom_change)
                    .clamp(0.03_f32.min(pixel_zoom), 32_f32.max(pixel_zoom));
            }
            if !reset && self.zoom != old {
                let ratio = self.zoom / old;
                self.pan = self.pan * ratio + (origin - rect.center()) * (1. - ratio);
            }
            self.pan += hit.drag_delta();
            let display = fitted * self.zoom;
            let limit = ((display - rect.size()) * 0.5).max(Vec2::ZERO);
            self.pan = self.pan.clamp(-limit, limit);
            let dest = Rect::from_center_size(rect.center() + self.pan, display);
            let mut pane = ui.new_child(UiBuilder::new().max_rect(rect));
            pane.shrink_clip_rect(rect);
            draw_texture(&pane, &tex, dest, 0);
            if limit != Vec2::ZERO {
                hit.on_hover_and_drag_cursor(CursorIcon::Grab);
            } else {
                hit.on_hover_cursor(CursorIcon::ZoomIn);
            }
            if (self.zoom - 1.).abs() > 0.001 || native {
                let label = format!("{:.0}%", 100. * self.zoom / pixel_zoom);
                let p = pane.painter();
                let g = p.layout_no_wrap(label, FontId::proportional(12.), FG);
                let pos = rect.right_bottom() - g.size() - vec2(13., 10.);
                p.rect_filled(
                    Rect::from_min_size(pos, g.size()).expand2(vec2(6., 3.)),
                    4,
                    Color32::from_black_alpha(168),
                );
                p.galley(pos, g, FG);
            }
        }
    }
}
