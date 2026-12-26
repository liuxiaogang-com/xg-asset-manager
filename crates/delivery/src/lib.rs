//! Desktop-only About panel. No automatic network requests or executable replacement.

mod diagnostics;
mod update;

use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering::Relaxed},
    thread::{self, JoinHandle},
    time::Duration,
};

use diagnostics::Report;
pub use diagnostics::{Area, record_failure};
use egui::{Align, Button, Color32, Context, Layout, RichText, Stroke, TextureHandle, Ui, vec2};
use reqwest::{
    blocking::{Client, Response},
    redirect::Policy,
};
use serde::de::DeserializeOwned;
use update::{Progress, Release};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const IDENTIFIER: &str = "com.liuxiaogang.xgassets";
const HOMEPAGE: &str = "https://www.liuxiaogang.com";
const GAP: f32 = 6.0;
const BAR: f32 = 26.0;
const SURFACE: Color32 = Color32::from_rgb(37, 38, 41);
const MUTED: Color32 = Color32::from_rgb(170, 175, 184);
const ACCENT: Color32 = Color32::from_rgb(130, 184, 255);

fn row_button(english: bool, title: &'static str) -> Button<'static> {
    let width = if english { 148.0 } else { 92.0 };
    Button::new(title).min_size(vec2(width, BAR))
}

fn client(timeout: u64, follow: bool) -> Result<Client, Failure> {
    let policy = if follow {
        Policy::custom(|attempt| {
            if attempt.previous().len() > 4
                || attempt.url().scheme() != "https"
                || attempt.url().domain().is_none()
            {
                attempt.stop()
            } else {
                attempt.follow()
            }
        })
    } else {
        Policy::none()
    };
    Client::builder()
        .https_only(true)
        .redirect(policy)
        .referer(false)
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(timeout))
        .user_agent(concat!("xg-asset-manager/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| Failure::Network)
}

fn read_json<T: DeserializeOwned>(response: Response) -> Option<T> {
    let mut bytes = Vec::new();
    response.take(65_537).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 65_536 {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

#[derive(Debug, Clone, Copy)]
enum Failure {
    Network,
    Unavailable,
    Manifest,
    TooLarge,
    Storage,
    Integrity,
    Cleanup,
    Cancelled,
    Unconfigured,
    RejectedKey,
    Rejected,
    RateLimit,
    Unconfirmed,
    Interrupted,
    Reveal,
}

impl Failure {
    fn message(self, english: bool) -> &'static str {
        let (zh, en) = match self {
            Self::Network => (
                "连接失败，请检查网络后重试。",
                "Check your connection and try again.",
            ),
            Self::Unavailable => (
                "更新暂不支持下载，请稍后重试。",
                "Update unavailable. Try again later.",
            ),
            Self::Manifest => (
                "无法验证更新清单，请稍后重新检查。",
                "Invalid update information. Check again later.",
            ),
            Self::TooLarge => (
                "更新包超过 512 MiB，请联系作者。",
                "Archive exceeds 512 MiB. Contact the author.",
            ),
            Self::Storage => (
                "无法保存更新包，请检查磁盘空间和写入权限。",
                "Check disk space and write permissions.",
            ),
            Self::Cleanup => (
                "临时文件清理失败，请检查 updates 文件夹权限。",
                "Check permissions on the updates folder. A temporary file remains.",
            ),
            Self::Integrity => (
                "更新包校验失败，已丢弃。请重新检查更新。",
                "Archive verification failed. File discarded. Check again.",
            ),
            Self::Cancelled => ("下载已取消。", "Download cancelled."),
            Self::Unconfigured => (
                "诊断服务尚未配置。可检查更新获取写入标识，或复制摘要。",
                "No ARGUS write ID. Check for updates to get one, or copy the summary.",
            ),
            Self::RejectedKey => (
                "此版本的诊断通道已停用，请联系作者。",
                "Diagnostics disabled. Contact the author.",
            ),
            Self::Rejected => (
                "服务器拒收报告，请检查系统时间或联系作者。",
                "Report rejected. Check the system clock or contact the author.",
            ),
            Self::RateLimit => (
                "发送次数过多，请稍后再试。",
                "Too many reports. Please wait before retrying.",
            ),
            Self::Unconfirmed => (
                "未收到服务端确认，可重发同一报告。",
                "Receipt unconfirmed. You can retry the same report.",
            ),
            Self::Interrupted => (
                "任务未完成，请稍后重试。",
                "Task interrupted. Try again later.",
            ),
            Self::Reveal => (
                "无法定位文件，请检查下方路径。",
                "Cannot reveal the file. Check the path below.",
            ),
        };
        if english { en } else { zh }
    }
}

struct Task<T> {
    job: Option<JoinHandle<Result<T, Failure>>>,
    result: Option<T>,
    error: Option<Failure>,
}

impl<T> Default for Task<T> {
    fn default() -> Self {
        Self {
            job: None,
            result: None,
            error: None,
        }
    }
}

impl<T: Send + 'static> Task<T> {
    fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn start(&mut self, work: impl FnOnce() -> Result<T, Failure> + Send + 'static) {
        if self.busy() {
            return;
        }
        self.error = None;
        match thread::Builder::new().spawn(work) {
            Ok(job) => self.job = Some(job),
            Err(_) => self.error = Some(Failure::Interrupted),
        }
    }

    fn poll(&mut self, ctx: &Context) -> bool {
        if self.job.as_ref().is_some_and(|job| !job.is_finished()) {
            ctx.request_repaint_after(Duration::from_millis(100));
            return false;
        }
        let Some(job) = self.job.take() else {
            return false;
        };
        match job.join().unwrap_or(Err(Failure::Interrupted)) {
            Ok(result) => self.result = Some(result),
            Err(error) => self.error = Some(error),
        }
        true
    }

    fn show_error(&self, ui: &mut Ui, english: bool) {
        if let Some(error) = self.error {
            let color = if matches!(error, Failure::Cancelled) {
                ui.visuals().weak_text_color()
            } else {
                ui.visuals().error_fg_color
            };
            ui.colored_label(color, error.message(english));
        }
    }
}

#[derive(Default)]
pub struct Panel {
    icon: Option<TextureHandle>,
    check: Task<Release>,
    archive: Task<PathBuf>,
    progress: Arc<Progress>,
    area: Area,
    report: Option<Report>,
    upload: Task<String>,
    consent: bool,
    copied: bool,
}

impl Panel {
    pub fn show(&mut self, ctx: &Context, open: &mut bool, dir: &Path, english: bool) {
        if !*open {
            return;
        }
        let t = |zh: &'static str, en: &'static str| if english { en } else { zh };
        if self.icon.is_none() {
            if let Ok(image) = image::load_from_memory(include_bytes!("../../../assets/icon.png")) {
                let rgba = image.thumbnail(144, 144).to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
                self.icon =
                    Some(ctx.load_texture("xg-asset-manager-icon", pixels, egui::TextureOptions::LINEAR));
            }
        }
        let frame = egui::Frame::popup(&ctx.style())
            .inner_margin(egui::Margin::symmetric(16, 14))
            .fill(SURFACE)
            .corner_radius(9)
            .stroke(Stroke::NONE);
        let response = egui::Modal::new(egui::Id::new(("about", ctx.viewport_id())))
            .frame(frame)
            .show(ctx, |ui| {
                let viewport = ctx.content_rect().size();
                ui.set_width((viewport.x - 56.0).clamp(240.0, 448.0));
                ui.spacing_mut().item_spacing = vec2(8., GAP);
                ui.spacing_mut().interact_size.y = BAR;
                let v = ui.visuals_mut();
                v.hyperlink_color = ACCENT;
                v.weak_text_color = Some(MUTED);
                v.window_stroke = Stroke::NONE;
                v.selection.bg_fill = Color32::from_rgb(46, 67, 92);
                v.selection.stroke = Stroke::new(1_f32, ACCENT);
                for w in [
                    &mut v.widgets.inactive,
                    &mut v.widgets.hovered,
                    &mut v.widgets.active,
                    &mut v.widgets.open,
                ] {
                    w.bg_stroke = Stroke::NONE;
                    w.expansion = 0.;
                }
                ui.horizontal(|ui| {
                    if let Some(icon) = &self.icon {
                        ui.image((icon.id(), egui::Vec2::splat(42.0)));
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.;
                        ui.horizontal(|ui| {
                            ui.heading("XG素材管理");
                            ui.weak(format!("v{VERSION}"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        Button::new(RichText::new("×").size(18.))
                                            .frame_when_inactive(false),
                                    )
                                    .on_hover_text(t("关闭", "Close"))
                                    .clicked()
                                {
                                    ui.close();
                                }
                            });
                        });
                        ui.label(RichText::new(IDENTIFIER).small().color(MUTED));
                    });
                });
                ui.add_space(GAP);
                egui::ScrollArea::vertical()
                    .id_salt("delivery-body")
                    .auto_shrink([false, true])
                    .max_height((viewport.y - 152.0).clamp(72.0, 440.0))
                    .show(ui, |ui| {
                        self.updates(ui, dir, english);
                        ui.add_space(2. * GAP);
                        self.diagnostics(ui, english);
                        ui.add_space(2. * GAP);
                        ui.collapsing(t("使用许可", "License"), |ui| {
                            ui.label(
                                RichText::new(include_str!("../../../LICENSE"))
                                    .small()
                                    .color(MUTED),
                            );
                        });
                    });
                ui.add_space(GAP);
                ui.horizontal(|ui| {
                    ui.hyperlink_to(t("刘晓刚", "Xiaogang Liu"), HOMEPAGE);
                    if ui.available_width() >= 218. {
                        ui.label(RichText::new("liuxiaogang.com").small().color(MUTED));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(Button::new(t("关闭", "Close")).min_size(vec2(70., BAR)))
                            .clicked()
                        {
                            ui.close();
                        }
                    });
                });
            });
        if response.should_close() {
            self.consent = false;
            self.copied = false;
            *open = false;
        }
    }

    fn updates(&mut self, ui: &mut Ui, dir: &Path, english: bool) {
        let t = |zh: &'static str, en: &'static str| if english { en } else { zh };
        if !update::SUPPORTED {
            ui.strong(t("版本更新", "Updates"));
            ui.weak(t(
                "更新通道支持 Windows x64 和 macOS。",
                "Updates are available for Windows x64 and macOS.",
            ));
            return;
        }
        if self.check.poll(ui.ctx()) {
            if self.check.error.is_some() {
                record_failure(Area::Update);
            } else {
                self.consent = false;
                self.archive = Task::default();
            }
        }
        if self.archive.poll(ui.ctx())
            && self
                .archive
                .error
                .is_some_and(|e| !matches!(e, Failure::Cancelled))
        {
            record_failure(Area::Update);
        }
        let busy = self.check.busy() || self.archive.busy();
        ui.horizontal(|ui| {
            ui.strong(t("版本更新", "Updates"));
            if self.check.busy() {
                ui.spinner();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !busy,
                        row_button(english, t("检查更新", "Check for updates")),
                    )
                    .clicked()
                {
                    self.check.start(update::check);
                }
            });
        });
        self.check.show_error(ui, english);
        let Some(release) = &self.check.result else {
            return;
        };
        let status = if release.newer() {
            t("有新版本", "New release")
        } else {
            t("已是最新版本", "Up to date")
        };
        ui.colored_label(ACCENT, format!("{status}   v{}", release.version));
        let notes = if english && !release.notes_en.is_empty() {
            &release.notes_en
        } else {
            &release.notes
        };
        if !notes.is_empty() {
            ui.add(egui::Label::new(notes).wrap());
        }
        if !release.downloadable() {
            return;
        }
        if let Some(path) = &self.archive.result {
            ui.label(t(
                "校验通过。退出应用后解压，运行其中的安装程序。",
                "Verified. Quit the app, unzip and run the installer.",
            ));
            if ui.button(t("定位更新包", "Show archive")).clicked()
                && platform::reveal(path).is_err()
            {
                self.archive.error = Some(Failure::Reveal);
            }
            ui.add(
                egui::Label::new(
                    RichText::new(path.display().to_string())
                        .small()
                        .color(MUTED),
                )
                .wrap(),
            );
        } else {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !busy,
                        Button::new(t("下载安装包并校验", "Download & verify installer")),
                    )
                    .clicked()
                {
                    let release = release.clone();
                    let dir = dir.to_owned();
                    self.progress = Arc::default();
                    let progress = self.progress.clone();
                    self.archive
                        .start(move || update::download(&release, &dir, &progress));
                }
                if self.archive.busy() {
                    let amount = self.progress.received.load(Relaxed) as f64 / 1_048_576.0;
                    let total = self.progress.total.load(Relaxed) as f64 / 1_048_576.0;
                    ui.spinner();
                    ui.label(if total > 0.0 {
                        format!("{amount:.1} / {total:.1} MiB")
                    } else {
                        format!("{amount:.1} MiB")
                    });
                    if ui
                        .add_enabled(
                            !self.progress.cancel.load(Relaxed),
                            Button::new(t("取消", "Cancel")),
                        )
                        .clicked()
                    {
                        self.progress.cancel.store(true, Relaxed);
                    }
                }
            });
        }
        self.archive.show_error(ui, english);
    }

    fn diagnostics(&mut self, ui: &mut Ui, english: bool) {
        let t = |zh: &'static str, en: &'static str| if english { en } else { zh };
        self.upload.poll(ui.ctx());
        let mut copy = false;
        ui.horizontal(|ui| {
            let title = if ui.available_width() < 324. {
                "Diagnostics"
            } else {
                "Diagnostics & privacy"
            };
            ui.strong(t("诊断与隐私", title));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let title = if self.copied {
                    t("已复制", "Copied")
                } else {
                    t("复制摘要", "Copy summary")
                };
                copy = ui.add(row_button(english, title)).clicked();
            });
        });
        let initial = self.area;
        let mut refresh = false;
        ui.add_enabled_ui(!self.upload.busy(), |ui| {
            ui.horizontal_wrapped(|ui| {
                let wide = ui.available_width() >= 405.;
                let compact = ui.available_width() < 314.;
                if wide {
                    ui.weak(t("问题类别", "Category"));
                }
                egui::ComboBox::from_id_salt("support-area")
                    .width(142.0)
                    .height(168.)
                    .selected_text(self.area.label(english))
                    .show_ui(ui, |ui| {
                        for area in Area::ALL {
                            ui.selectable_value(&mut self.area, area, area.label(english));
                        }
                    });
                if compact {
                    refresh = ui.button(t("重新采样", "Resample")).clicked();
                } else {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        refresh = ui
                            .add(row_button(english, t("重新采样", "New snapshot")))
                            .clicked();
                    });
                }
            });
        });
        if refresh || initial != self.area || self.report.is_none() {
            self.report = Some(Report::capture(self.area));
            self.upload = Task::default();
            self.copied = false;
            self.consent = false;
        }
        let Some(report) = &self.report else {
            return;
        };
        if copy {
            ui.ctx().copy_text(report.summary());
            self.copied = true;
        }
        ui.label(report.details(english));
        ui.weak(t("手动发送时包含以上信息、版本、时间和随机编号。ARGUS 可见来源 IP。报告不含素材、路径或密钥。",
            "Reports include the details above, app version, time and random IDs. ARGUS sees your IP. No assets, paths or secrets."));
        let write_key = diagnostics::key();
        if write_key.is_none() {
            self.consent = false;
            if self.check.result.is_some() || !update::SUPPORTED {
                ui.weak(t(
                    "暂无可用的诊断通道，可复制摘要交给支持人员。",
                    "Diagnostics unavailable. Copy the summary to share with support.",
                ));
            } else {
                ui.weak(Failure::Unconfigured.message(english));
            }
        } else if self.upload.result.is_none() {
            ui.add_enabled(
                !self.upload.busy(),
                egui::Checkbox::new(
                    &mut self.consent,
                    t(
                        "同意本次发送至 argus.xiaoui.cn",
                        "Allow one report to argus.xiaoui.cn",
                    ),
                ),
            );
        }
        if let Some(key) = write_key
            && self.upload.result.is_none()
        {
            ui.horizontal(|ui| {
                let enabled = self.consent && !self.upload.busy();
                if self.upload.busy() {
                    ui.spinner();
                    ui.weak(t("正在发送…", "Sending…"));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(enabled, row_button(english, t("发送报告", "Send report")))
                        .clicked()
                    {
                        self.consent = false;
                        let report = report.clone();
                        self.upload.start(move || report.send(&key));
                    }
                });
            });
        }
        self.upload.show_error(ui, english);
        if let Some(id) = &self.upload.result {
            ui.label(
                RichText::new(t("已收到报告，会话编号", "Report received · session ID")).strong(),
            );
            ui.add(egui::Label::new(RichText::new(id).monospace()).wrap());
        }
    }
}
