use crate::{
    AiConfig, settings, tr,
    worker::{Analysis, Fields, Job, Row},
};
use catalog::Catalog;
use egui::{
    Align, Button, Color32, Context, Frame, Key, Label, Layout, Margin, Modal, Modifiers, Response,
    RichText, ScrollArea, Stroke, TextEdit, Ui, vec2,
};
use std::{path::Path, time::Duration};

const SURFACE: Color32 = Color32::from_rgb(37, 38, 41);
const WELL: Color32 = Color32::from_rgb(27, 28, 31);
const MUTED: Color32 = Color32::from_rgb(172, 177, 186);
const ACCENT: Color32 = Color32::from_rgb(130, 184, 255);
const ACTIVE: Color32 = Color32::from_rgb(47, 66, 91);
const DANGER: Color32 = Color32::from_rgb(255, 141, 137);
const CONTROL: f32 = 28.;
const GAP: f32 = 8.;

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
enum Mode {
    #[default]
    Rules,
    Model,
    Ocr,
}

fn primary(ui: &mut Ui, enabled: bool, label: String) -> bool {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = ACCENT;
        widgets.hovered.weak_bg_fill = Color32::from_rgb(157, 201, 255);
        widgets.active.weak_bg_fill = Color32::from_rgb(104, 163, 233);
        ui.add_enabled(
            enabled,
            Button::new(
                RichText::new(label)
                    .color(Color32::from_rgb(17, 31, 49))
                    .strong(),
            )
            .min_size(vec2(116., CONTROL))
            .truncate(),
        )
        .clicked()
    })
    .inner
}

fn column(ui: &mut Ui, width: f32, value: impl Into<egui::WidgetText>) -> Response {
    ui.allocate_ui_with_layout(
        vec2(width, CONTROL),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_width(width);
            ui.add(Label::new(value).truncate().selectable(false))
        },
    )
    .inner
}

fn caption(ui: &mut Ui, label: &str, en: bool) -> Response {
    column(
        ui,
        if en { 122. } else { 94. },
        RichText::new(label).color(MUTED),
    )
}

fn note(ui: &mut Ui, value: &str) {
    ui.add(Label::new(RichText::new(value).color(MUTED)).wrap());
}

fn input<'a>(text: &'a mut String, id: &'static str) -> TextEdit<'a> {
    TextEdit::singleline(text)
        .id_salt(id)
        .margin(Margin::symmetric(8, 3))
        .vertical_align(Align::Center)
        .min_size(vec2(0., CONTROL))
        .desired_width(f32::INFINITY)
}

#[derive(Default)]
pub struct Panel {
    config: AiConfig,
    initialized: bool,
    show_key: bool,
    remember: bool,
    mode: Mode,
    #[cfg(windows)]
    ocr_language: String,
    vision: bool,
    job: Option<Job>,
    review: bool,
    rows: Vec<Row>,
    current: usize,
    skip_tags: bool,
    notes: bool,
    folders: bool,
    error: String,
    status: String,
    focus_invalid: bool,
}

impl Panel {
    pub fn show(
        &mut self,
        ctx: &Context,
        open: &mut bool,
        catalog: &Catalog,
        ids: &[i64],
        dir: &Path,
        english: bool,
    ) {
        if !*open {
            return;
        }
        let en = english;
        if !self.initialized {
            self.initialized = true;
            match settings::load(dir) {
                Ok(config) => {
                    self.remember = !config.key.is_empty();
                    self.config = config;
                }
                Err(_) => {
                    self.error = tr(
                        en,
                        "模型设置无法读取，请重新配置。",
                        "Could not load model settings. Configure the model again.",
                    )
                    .into()
                }
            }
        }
        self.poll(ctx, en);
        let modal = Modal::new(ctx.viewport_id().0.with("asset-assistant"))
            .frame(
                Frame::popup(&ctx.style())
                    .fill(SURFACE)
                    .stroke(Stroke::NONE)
                    .inner_margin(Margin::symmetric(18, 14))
                    .corner_radius(9),
            )
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 62.).clamp(320., 618.));
                ui.spacing_mut().item_spacing = vec2(GAP, 6.);
                ui.spacing_mut().interact_size.y = CONTROL;
                ui.visuals_mut().selection.bg_fill = ACTIVE;
                ui.visuals_mut().selection.stroke = Stroke::new(1_f32, ACCENT);
                ui.visuals_mut().extreme_bg_color = WELL;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr(en, "整理助手", "Organize assets"))
                            .size(17.)
                            .strong(),
                    );
                    if self.review {
                        ui.colored_label(
                            MUTED,
                            match self.mode {
                                Mode::Model => tr(en, "AI 建议", "AI suggestions"),
                                Mode::Rules => tr(en, "离线规则", "Offline rules"),
                                Mode::Ocr => tr(en, "本机文字识别", "Local OCR"),
                            },
                        );
                    } else {
                        ui.colored_label(
                            MUTED,
                            format!("{} {}", ids.len(), tr(en, "项已选", "selected")),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                Button::new(RichText::new("×").size(18.))
                                    .frame_when_inactive(false)
                                    .min_size(vec2(CONTROL, CONTROL)),
                            )
                            .on_hover_text(tr(en, "关闭  Esc", "Close  Esc"))
                            .clicked()
                        {
                            *open = false;
                        }
                    });
                });
                ui.add_space(2.);
                let height = (ctx.content_rect().height() - 210.).clamp(112., 400.);
                if self.review {
                    self.review(ui, catalog, height, en);
                } else {
                    self.setup(ui, catalog, ids, dir, height, en);
                }
            });
        if modal.should_close() && !modal.backdrop_response.clicked() {
            *open = false;
        }
        if !*open {
            self.show_key = false;
            self.vision = false;
            self.job = None;
            self.review = false;
            self.rows.clear();
            self.status.clear();
            self.error.clear();
        }
    }

    fn poll(&mut self, ctx: &Context, en: bool) {
        let Some(job) = &mut self.job else {
            return;
        };
        let Some(result) = job.poll(&mut self.rows, en) else {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        };
        if let Err(err) = result {
            self.error = err.to_string();
        } else if job.done < job.total {
            self.status = tr(
                en,
                "已停止。已完成的结果会保留。",
                "Stopped. Completed results were kept.",
            )
            .into();
        }
        self.job = None;
    }

    fn feedback(&self, ui: &mut Ui, hint: &str) {
        let (message, color) = if !self.error.is_empty() {
            (self.error.as_str(), DANGER)
        } else if !self.status.is_empty() {
            (self.status.as_str(), ACCENT)
        } else {
            (hint, MUTED)
        };
        ui.add(Label::new(RichText::new(message).color(color)).wrap());
    }

    fn setup(
        &mut self,
        ui: &mut Ui,
        catalog: &Catalog,
        ids: &[i64],
        dir: &Path,
        height: f32,
        en: bool,
    ) {
        #[cfg(windows)]
        let languages = crate::ocr::languages();
        #[cfg(not(windows))]
        let languages = Some(&[] as &[String]);
        if languages.is_none() {
            ui.ctx().request_repaint_after(Duration::from_millis(80));
        }
        let old = self.mode;
        Frame::NONE
            .fill(WELL)
            .corner_radius(6)
            .inner_margin(3)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                ui.horizontal(|ui| {
                    let modes = [
                        (Mode::Rules, tr(en, "离线规则", "Offline rules")),
                        (Mode::Model, tr(en, "AI 模型", "AI model")),
                        (Mode::Ocr, tr(en, "本机文字识别", "Local OCR")),
                    ];
                    let count = if cfg!(windows) { 3 } else { 2 };
                    let width = (ui.available_width() - 3. * (count - 1) as f32) / count as f32;
                    let mut buttons = Vec::new();
                    for &(mode, name) in &modes[..count] {
                        let available =
                            mode != Mode::Ocr || languages.is_some_and(|v| !v.is_empty());
                        let active = self.mode == mode;
                        let label = if active {
                            RichText::new(name).color(ACCENT).strong()
                        } else {
                            RichText::new(name)
                        };
                        let button = ui.add_enabled(
                            available,
                            Button::selectable(active, label)
                                .min_size(vec2(width, CONTROL))
                                .truncate(),
                        );
                        if button.clicked() {
                            self.mode = mode;
                        }
                        if available {
                            buttons.push((mode, button));
                        } else {
                            let tip = if languages.is_none() {
                                tr(en, "正在检查本机 OCR", "Checking local OCR")
                            } else {
                                tr(
                                    en,
                                    "系统未提供可用的 OCR 语言包",
                                    "No Windows OCR languages available",
                                )
                            };
                            button.on_disabled_hover_text(tip);
                        }
                    }
                    if let Some(current) = buttons
                        .iter()
                        .position(|(_, response)| response.has_focus())
                    {
                        let n = buttons.len();
                        let next = ui.input_mut(|input| {
                            if input.consume_key(Modifiers::NONE, Key::ArrowRight) {
                                Some((current + 1) % n)
                            } else if input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                                Some((current + n - 1) % n)
                            } else {
                                None
                            }
                        });
                        if let Some(i) = next {
                            self.mode = buttons[i].0;
                            buttons[i].1.request_focus();
                        }
                    }
                });
            });
        if self.mode != old {
            self.error.clear();
            self.status.clear();
            self.show_key = false;
            self.vision = false;
            self.focus_invalid = false;
        }
        let ai = self.mode == Mode::Model;
        ui.add_space(3.);
        ScrollArea::vertical().id_salt(("organize-mode",self.mode))
            .auto_shrink([false,true]).max_height(height.min(246.)).show(ui,|ui| {
            if ai {
                self.model_form(ui,dir,en);
            } else if self.mode==Mode::Ocr {
                #[cfg(windows)]
                if let Some(tags)=languages.filter(|v|!v.is_empty()) {
                    if self.ocr_language.is_empty() {
                        let prefix=tr(en,"zh","en");
                        self.ocr_language=tags.iter().find(|s|s.starts_with(prefix)).unwrap_or(&tags[0]).clone();
                    }
                    ui.horizontal_wrapped(|ui| {
                        caption(ui,tr(en,"识别语言","Language"),en);
                        for tag in tags {
                            let label=match tag.as_str() {
                                "zh-Hans-CN"|"zh-CN"=>tr(en,"简体中文","Simplified Chinese"),
                                "en-US"=>tr(en,"英语","English"),
                                _=>tag,
                            };
                            ui.radio_value(&mut self.ocr_language,tag.clone(),label);
                        }
                    });
                }
                ui.horizontal(|ui| {
                    caption(ui,tr(en,"写入位置","Save to"),en);
                    ui.add(Label::new(tr(en,"空备注，写入后可按文字搜索","Empty notes, searchable after applying")).wrap());
                });
                note(ui,tr(en,"Windows 在本机识别原图，跳过非图片和已有备注的素材。","Windows reads images locally and skips other files and existing notes."));
            } else {
                for (label,value) in [
                    (tr(en,"标签依据","Tag sources"),tr(en,"格式、横竖版、分辨率、时长与色调","Format, orientation, resolution, duration and tone")),
                    (tr(en,"分类目录","Folders"),tr(en,"按素材类型建议目录，保留已有分类","Suggest by file type and keep existing categories")),
                ] {
                    ui.horizontal(|ui| {
                        caption(ui,label,en);
                        ui.add(Label::new(value).wrap());
                    });
                }
                note(ui,tr(en,"只使用素材库已有信息，无需联网。","Uses existing library metadata. No network access."));
            }
        });
        ui.add_space(4.);
        ui.horizontal(|ui| {
            let action = match self.mode {
                Mode::Model => tr(en, "发送并分析", "Send and analyze"),
                Mode::Rules => tr(en, "生成建议", "Generate suggestions"),
                Mode::Ocr => tr(en, "识别文字", "Recognize text"),
            };
            let hint = if ids.is_empty() {
                tr(
                    en,
                    "请先在素材库中选择素材。",
                    "Select assets in the library first.",
                )
            } else {
                tr(
                    en,
                    "先预览，确认后才写入素材库。",
                    "Review before applying changes.",
                )
            };
            ui.allocate_ui_with_layout(
                vec2(
                    (ui.available_width() - if en { 205. } else { 155. }).max(110.),
                    CONTROL,
                ),
                Layout::left_to_right(Align::Center),
                |ui| {
                    self.feedback(ui, hint);
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !primary(ui, !ids.is_empty(), format!("{action} · {}", ids.len())) {
                    return;
                }
                if ai && let Err(error) = self.config.validate(en) {
                    self.error = error.to_string();
                    self.focus_invalid = true;
                    return;
                }
                let args = Analysis {
                    ids: ids.to_owned(),
                    config: ai.then(|| self.config.clone()),
                    vision: ai && self.vision,
                    #[cfg(windows)]
                    ocr: (self.mode == Mode::Ocr).then(|| self.ocr_language.clone()),
                };
                match Job::analyze(catalog.clone(), args, en) {
                    Ok(job) => {
                        self.rows.clear();
                        self.current = 0;
                        self.review = true;
                        self.job = Some(job);
                        self.skip_tags = self.mode == Mode::Ocr;
                        self.notes = self.mode != Mode::Rules;
                        self.folders = false;
                        self.vision = false;
                        self.show_key = false;
                        self.error.clear();
                        self.status.clear();
                        ui.ctx().request_repaint();
                    }
                    Err(_) => {
                        self.error = tr(
                            en,
                            "任务启动失败，请稍后重试。",
                            "Could not start task. Please retry.",
                        )
                        .into()
                    }
                }
            });
        });
    }

    fn model_form(&mut self, ui: &mut Ui, dir: &Path, en: bool) {
        let url = ui
            .horizontal(|ui| {
                let label = caption(ui, tr(en, "服务地址", "API base URL"), en);
                ui.add(
                    input(&mut self.config.endpoint, "endpoint")
                        .hint_text("http://127.0.0.1:11434/v1"),
                )
                .labelled_by(label.id)
            })
            .inner;
        if url.changed() {
            self.config.key.clear();
            self.show_key = false;
            self.remember = false;
            self.vision = false;
        }
        let model = ui
            .horizontal(|ui| {
                let label = caption(ui, tr(en, "模型名称", "Model"), en);
                ui.add(input(&mut self.config.model, "model").hint_text(tr(
                    en,
                    "服务商或 Ollama 中的模型名称",
                    "Provider or Ollama model name",
                )))
                .labelled_by(label.id)
            })
            .inner;
        let mut changed = url.changed() || model.changed();
        let key = ui
            .horizontal(|ui| {
                let label = caption(ui, tr(en, "密钥（可选）", "API key (optional)"), en);
                let w = if en { 58. } else { 52. };
                let width = (ui.available_width() - 2. * (w + GAP) - 16.).max(36.);
                let key = ui
                    .add(
                        input(&mut self.config.key, "key")
                            .desired_width(width)
                            .password(!self.show_key),
                    )
                    .labelled_by(label.id);
                changed |= key.changed();
                let toggle = if self.show_key {
                    tr(en, "隐藏", "Hide")
                } else {
                    tr(en, "显示", "Show")
                };
                if ui.add_sized([w, CONTROL], Button::new(toggle)).clicked() {
                    self.show_key = !self.show_key;
                }
                if ui
                    .add_sized([w, CONTROL], Button::new(tr(en, "清空", "Clear")))
                    .clicked()
                {
                    self.config.key.clear();
                    self.remember = false;
                    self.show_key = false;
                    changed = true;
                }
                key
            })
            .inner;
        let mut save = [&url, &model, &key].iter().any(|r| r.lost_focus())
            && ui.input(|i| i.key_pressed(Key::Enter));
        ui.horizontal(|ui| {
            ui.add_space(if en { 130. } else { 102. });
            #[cfg(windows)]
            {
                changed |= ui
                    .checkbox(
                        &mut self.remember,
                        tr(
                            en,
                            "用 Windows 账户加密保存密钥",
                            "Protect key with Windows account",
                        ),
                    )
                    .changed();
            }
            #[cfg(not(windows))]
            note(ui, tr(en, "密钥仅用于本次会话", "Session-only API key"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                save |= ui.button(tr(en, "保存设置", "Save settings")).clicked();
            });
        });
        if changed {
            self.status.clear();
            self.error.clear();
        }
        if save {
            match self.config.validate(en) {
                Err(err) => {
                    self.error = err.to_string();
                    self.focus_invalid = true;
                }
                Ok(_) => match settings::save(dir, &self.config, self.remember) {
                    Ok(()) => {
                        self.error.clear();
                        self.status = tr(
                            en,
                            "模型设置已保存到本机。",
                            "Model settings saved locally.",
                        )
                        .into();
                    }
                    Err(_) => {
                        self.error = tr(
                            en,
                            "设置写入失败，请检查本机数据目录权限。",
                            "Cannot save settings. Check data folder permissions.",
                        )
                        .into()
                    }
                },
            }
        }
        if self.focus_invalid {
            let invalid = if self.config.url(en).is_err() {
                url
            } else if self.config.model.trim().is_empty()
                || self.config.model.contains(char::is_control)
            {
                model
            } else {
                key
            };
            invalid.request_focus();
            invalid.scroll_to_me(Some(Align::Center));
            self.focus_invalid = false;
        }
        ui.add_space(2.);
        Frame::NONE
            .fill(WELL)
            .inner_margin(Margin::symmetric(10, 6))
            .corner_radius(5)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.checkbox(
                    &mut self.vision,
                    tr(
                        en,
                        "本批同时发送图片和视频缩略图",
                        "Include image and video thumbnails in this batch",
                    ),
                );
                note(
                    ui,
                    tr(
                        en,
                        "每项发送名称、类型、格式、尺寸和时长。模型服务可能按量计费。",
                        "Sends name, type, format, size and duration. Provider charges may apply.",
                    ),
                );
            });
    }

    fn review(&mut self, ui: &mut Ui, catalog: &Catalog, height: f32, en: bool) {
        let busy = self.job.is_some();
        let applying = self.job.as_ref().is_some_and(|j| j.applying);
        let mut tags = !self.skip_tags;
        ui.add_enabled_ui(!applying, |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.mode == Mode::Ocr {
                    ui.weak(tr(
                        en,
                        "仅填补空备注。请核对识别文字。",
                        "Only empty notes will be filled. Check the recognized text.",
                    ));
                    return;
                }
                ui.checkbox(&mut tags, tr(en, "添加标签", "Add tags"));
                if self.mode == Mode::Model {
                    ui.checkbox(&mut self.notes, tr(en, "填补空备注", "Fill empty notes"));
                }
                ui.checkbox(
                    &mut self.folders,
                    tr(en, "填补空目录", "Fill empty folders"),
                );
            });
        });
        self.skip_tags = !tags;
        let fields = Fields {
            tags,
            notes: self.notes,
            folders: self.folders,
        };
        let mut ready = 0;
        let mut selected = 0;
        let mut applied = 0;
        let mut failed = 0;
        for row in &self.rows {
            if row.ready(fields) {
                ready += 1;
                selected += usize::from(row.selected);
            }
            applied += usize::from(row.applied);
            failed += usize::from(row.error.is_some());
        }
        ui.horizontal(|ui| {
            let mut all = ready > 0 && selected == ready;
            if ui
                .add_enabled(
                    !busy && ready > 0,
                    egui::Checkbox::new(&mut all, tr(en, "全选", "Select all")),
                )
                .changed()
            {
                for row in &mut self.rows {
                    row.selected = all && row.ready(fields);
                }
                selected = if all { ready } else { 0 };
            }
            ui.weak(if en {
                format!("{selected} selected · {applied} applied · {failed} failed")
            } else {
                format!("已选 {selected} · 已应用 {applied} · 失败 {failed}")
            });
        });
        let detail_height = (height * 0.36).clamp(54., 118.);
        let list_limit = (height - detail_height - 24.).max(44.);
        let row_height = CONTROL;
        let list_height = if busy {
            list_limit
        } else {
            let rows = self.rows.len().max(1) as f32;
            ((row_height + 3.) * rows - 3.).min(list_limit)
        };
        Frame::NONE
            .fill(WELL)
            .inner_margin(Margin::symmetric(6, 5))
            .corner_radius(5)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 3.;
                ScrollArea::vertical()
                    .id_salt("review-rows")
                    .max_height(list_height)
                    .min_scrolled_height(list_height)
                    .auto_shrink([false, false])
                    .show_rows(ui, row_height, self.rows.len(), |ui, range| {
                        for index in range {
                            let row = &mut self.rows[index];
                            let ready = row.ready(fields);
                            let summary = if let Some(error) = &row.error {
                                RichText::new(error).color(DANGER)
                            } else if let Some(reason) = &row.skipped {
                                RichText::new(reason).weak()
                            } else if row.applied {
                                RichText::new(tr(en, "已应用", "Applied")).color(ACCENT)
                            } else if !ready {
                                RichText::new(tr(
                                    en,
                                    "所选字段无新增内容",
                                    "No additions for selected fields",
                                ))
                                .weak()
                            } else if tags && !row.suggestion.tags.is_empty() {
                                RichText::new(row.suggestion.tags.join(" · "))
                            } else if self.notes && !row.suggestion.note.is_empty() {
                                RichText::new(
                                    row.suggestion
                                        .note
                                        .lines()
                                        .next()
                                        .unwrap_or("")
                                        .chars()
                                        .take(120)
                                        .collect::<String>(),
                                )
                            } else {
                                RichText::new(&row.suggestion.folder)
                            };
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(
                                        !busy && ready,
                                        egui::Checkbox::without_text(&mut row.selected),
                                    )
                                    .changed()
                                {
                                    self.current = index;
                                }
                                let width = (ui.available_width() - 4.).max(100.);
                                let (rect, response) = ui.allocate_exact_size(
                                    vec2(width, row_height),
                                    egui::Sense::click(),
                                );
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::SelectableLabel,
                                        true,
                                        &row.name,
                                    )
                                });
                                if response.clicked() || response.gained_focus() {
                                    self.current = index;
                                }
                                let current = self.current == index;
                                let visual = ui.style().interact_selectable(&response, current);
                                if current || response.hovered() || response.has_focus() {
                                    ui.painter().rect_filled(rect, 4, visual.weak_bg_fill);
                                }
                                let text = if current {
                                    RichText::new(&row.name).color(ACCENT).strong()
                                } else {
                                    RichText::new(&row.name)
                                };
                                ui.scope_builder(
                                    egui::UiBuilder::new()
                                        .max_rect(rect.shrink2(vec2(7., 0.)))
                                        .layout(Layout::left_to_right(Align::Center)),
                                    |ui| {
                                        column(ui, width * 0.36, text);
                                        column(ui, ui.available_width().max(1.), summary);
                                    },
                                );
                                response.on_hover_cursor(egui::CursorIcon::PointingHand);
                            });
                        }
                    });
            });
        ScrollArea::vertical()
            .id_salt(("details", self.current))
            .max_height(detail_height)
            .min_scrolled_height(detail_height)
            .auto_shrink([false, self.rows.len() <= 1 && !busy])
            .show(ui, |ui| {
                if let Some(row) = self.rows.get(self.current) {
                    ui.add(Label::new(RichText::new(&row.name).strong()).truncate())
                        .on_hover_text(&row.name);
                    if let Some(err) = &row.error {
                        ui.colored_label(DANGER, err);
                    } else if let Some(reason) = &row.skipped {
                        note(ui, reason);
                    } else {
                        let tags_text = row.suggestion.tags.join(", ");
                        for (title, value, enabled) in [
                            (tr(en, "标签", "Tags"), tags_text.as_str(), tags),
                            (
                                tr(en, "备注", "Note"),
                                row.suggestion.note.as_str(),
                                self.notes,
                            ),
                            (
                                tr(en, "目录", "Folder"),
                                row.suggestion.folder.as_str(),
                                self.folders,
                            ),
                        ] {
                            if !value.is_empty() {
                                ui.horizontal_top(|ui| {
                                    ui.allocate_ui_with_layout(
                                        vec2(53., 18.),
                                        Layout::top_down(Align::Min),
                                        |ui| {
                                            ui.set_width(53.);
                                            ui.colored_label(MUTED, title);
                                        },
                                    );
                                    ui.add_enabled(enabled, Label::new(value).wrap());
                                });
                            }
                        }
                    }
                } else if !busy && self.error.is_empty() {
                    note(ui, tr(en, "没有生成建议。", "No suggestions generated."));
                }
            });
        ui.add_space(2.);
        if let Some(job) = &self.job {
            ui.horizontal(|ui| {
                ui.spinner();
                let stage = if job.cancelling() {
                    tr(en, "完成当前项后停止", "Stopping after this item")
                } else if job.applying {
                    tr(en, "正在应用", "Applying")
                } else {
                    tr(en, "正在分析", "Analyzing")
                };
                ui.label(format!("{stage}  {} / {}", job.done, job.total));
                if ui
                    .add_enabled(!job.cancelling(), Button::new(tr(en, "停止", "Stop")))
                    .clicked()
                {
                    job.cancel();
                }
                ui.weak(tr(
                    en,
                    "关闭也会停止后续任务。",
                    "Closing stops remaining tasks.",
                ));
            });
            return;
        }
        ui.horizontal(|ui| {
            if ui.button(tr(en, "返回设置", "Back to setup")).clicked() {
                self.review = false;
                self.rows.clear();
                self.status.clear();
                self.error.clear();
                return;
            }
            let hint = if selected == 0 {
                tr(en, "勾选要应用的素材。", "Select assets to apply changes.")
            } else {
                tr(
                    en,
                    "仅更新素材库，原文件保持不变。",
                    "Updates the catalog only.",
                )
            };
            ui.allocate_ui_with_layout(
                vec2((ui.available_width() - 156.).max(100.), CONTROL),
                Layout::left_to_right(Align::Center),
                |ui| {
                    self.feedback(ui, hint);
                },
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if en {
                    format!("Apply to {selected}")
                } else {
                    format!("应用到 {selected} 项")
                };
                if primary(ui, selected > 0, label) {
                    let changes = self
                        .rows
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| r.selected && r.ready(fields))
                        .map(|(i, r)| (i, r.id, r.patch(fields)))
                        .collect();
                    match Job::apply(catalog.clone(), changes, en) {
                        Ok(job) => {
                            self.job = Some(job);
                            self.error.clear();
                            self.status.clear();
                            ui.ctx().request_repaint();
                        }
                        Err(_) => {
                            self.error = tr(
                                en,
                                "无法启动写入，请稍后重试。",
                                "Could not start applying changes. Please retry.",
                            )
                            .into()
                        }
                    }
                }
            });
        });
    }
}
