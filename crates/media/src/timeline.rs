use crate::player::{Settings, Stream, texture};
use crate::{Kind, clip, frame, kind, still};
use anyhow::Result;
use egui::{
    Align2, Button, Color32, ColorImage, FontId, Rect, RichText, Sense, TextureHandle, Ui, pos2,
    vec2,
};
use egui_phosphor::regular as ic;
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Duration,
};

#[derive(Default)]
pub struct Timeline {
    source: PathBuf,
    cursor: f64,
    start: f64,
    end: f64,
    duration: f64,
    texture: Option<TextureHandle>,
    requested: Option<f64>,
    seeking: Option<Receiver<Result<ColorImage>>>,
    playback: Option<Stream>,
    autoplay: bool,
    muted: bool,
    volume: Option<f64>,
    speed: Option<f64>,
    looping: bool,
    fps: Option<f64>,
    frame_rate: Option<Receiver<Option<f64>>>,
    waveform: Option<Receiver<Result<Vec<f32>>>>,
    peaks: Option<Vec<f32>>,
    wave_error: Option<String>,
    export: Option<Receiver<Result<PathBuf>>>,
    output: Option<PathBuf>,
    notice: Option<String>,
    preview_error: Option<String>,
}

const BACKGROUND: Color32 = Color32::from_rgb(32, 33, 36);
const ACCENT: Color32 = Color32::from_rgb(130, 184, 255);
const DIM: Color32 = Color32::from_rgb(161, 167, 177);
const SPEEDS: [f64; 11] = [0.25, 0.5, 0.75, 1., 1.25, 1.5, 2., 3., 4., 6., 8.];
const FALLBACK_FPS: f64 = 30.;

fn icon(ui: &mut Ui, glyph: &str, tip: &str) -> egui::Response {
    ui.add(
        Button::new(RichText::new(glyph).size(18.))
            .min_size(vec2(25., 24.))
            .frame_when_inactive(false),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .on_hover_text(tip)
}

fn clock(seconds: f64) -> String {
    let ms = (seconds * 1000.0).round() as u64;
    let prefix = if ms >= 3_600_000 {
        format!("{:02}:", ms / 3_600_000)
    } else {
        String::new()
    };
    format!(
        "{prefix}{:02}:{:02}.{:03}",
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

impl Timeline {
    pub fn open(&mut self) {
        self.autoplay = true;
    }

    pub fn stop(&mut self) {
        self.autoplay = false;
        self.playback = None;
    }

    fn toggle(&mut self) {
        if self.playback.is_some() {
            self.stop();
        } else {
            self.play();
        }
    }

    fn play(&mut self) {
        self.preview_error = None;
        if self.cursor < self.start || self.cursor >= self.end - 0.01 {
            self.cursor = self.start;
        }
        self.seeking = None;
        #[cfg(windows)]
        {
            self.playback = Some(Stream::new(
                &self.source,
                Settings {
                    start: self.cursor,
                    end: self.end,
                    looping: false,
                    muted: self.muted,
                    resolution: 1440,
                },
            ));
            if let Some(player) = &self.playback {
                player.volume(self.volume.unwrap_or(1.));
                player.rate(self.speed.unwrap_or(1.));
                player.loop_from(self.looping.then_some(self.start));
            }
        }
        #[cfg(not(windows))]
        if let Err(err) = platform::open(&self.source) {
            self.preview_error = Some(err.to_string());
        }
    }

    fn seek(&mut self, t: f64) {
        self.cursor = t.clamp(0.0, self.duration);
        if let Some(player) = &mut self.playback {
            player.seek(self.cursor);
        }
    }

    fn step(&mut self, frames: i32) {
        self.stop();
        let fps = self.fps.unwrap_or(FALLBACK_FPS);
        let current = (self.sample_time() * fps).round();
        let last = ((self.duration * fps - 0.001).ceil() - 1.).max(0.);
        self.seek((current + f64::from(frames)).clamp(0., last) / fps);
    }

    fn set_speed(&mut self, value: f64) {
        self.speed = Some(value);
        if let Some(player) = &self.playback {
            player.rate(value);
        }
    }

    fn set_in(&mut self) {
        self.start = self.cursor;
        if self.looping
            && let Some(player) = &self.playback
        {
            player.loop_from(Some(self.start));
        }
    }

    fn poll(&mut self, ui: &Ui, video: bool) {
        if let Some(rx) = &self.frame_rate {
            match rx.try_recv() {
                Ok(fps) => {
                    self.fps = fps;
                    self.frame_rate = None;
                }
                Err(TryRecvError::Disconnected) => self.frame_rate = None,
                Err(TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(40))
                }
            }
        }
        if let Some(export) = &self.export {
            match export.try_recv() {
                Ok(Ok(path)) => {
                    self.output = Some(path);
                    self.export = None;
                }
                Ok(Err(err)) => {
                    self.notice = Some(format!("{err:#}"));
                    self.export = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.notice = Some("Export stopped".into());
                    self.export = None;
                }
                Err(TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(100))
                }
            }
        }
        if let Some(wave) = &self.waveform {
            match wave.try_recv() {
                Ok(Ok(peaks)) => {
                    self.peaks = Some(peaks);
                    self.waveform = None;
                }
                Ok(Err(err)) => {
                    self.wave_error = Some(err.to_string());
                    self.waveform = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.wave_error = Some("Waveform stopped".to_owned());
                    self.waveform = None;
                }
                Err(TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(60))
                }
            }
        }
        if let Some(play) = &self.playback {
            match play.poll() {
                Ok(Ok(sample)) => {
                    if self.duration <= 0. {
                        self.duration = sample.duration;
                        self.end = self.duration;
                    }
                    self.cursor = sample.time.clamp(0.0, self.duration);
                    if let Some(image) = sample.frame {
                        texture(ui, &mut self.texture, image);
                        self.requested = Some(self.cursor);
                    }
                }
                Ok(Err(err)) => {
                    self.preview_error = Some(err.to_string());
                    self.stop();
                }
                Err(TryRecvError::Disconnected) => self.stop(),
                Err(TryRecvError::Empty) => {}
            }
            ui.ctx().request_repaint_after(Duration::from_millis(16));
            return;
        }
        if let Some(rx) = &self.seeking {
            match rx.try_recv() {
                Ok(Ok(image)) => {
                    texture(ui, &mut self.texture, image);
                    self.seeking = None;
                }
                Ok(Err(err)) => {
                    self.preview_error = Some(err.to_string());
                    self.seeking = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.preview_error = Some("Preview stopped".into());
                    self.seeking = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let time = self.sample_time();
        if video && self.seeking.is_none() && self.requested != Some(time) {
            // Coalesce slider motion: at most one seek in flight, then jump to the latest position.
            self.requested = Some(time);
            self.preview_error = None;
            let (tx, rx) = mpsc::channel();
            let path = self.source.clone();
            std::thread::spawn(move || {
                let image = still(&path, time, 960).map(|image| {
                    let rgb = image.into_rgb8();
                    ColorImage::from_rgb([rgb.width() as usize, rgb.height() as usize], &rgb)
                });
                let _ = tx.send(image);
            });
            self.seeking = Some(rx);
        }
        if self.seeking.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(24));
        }
    }

    fn sample_time(&self) -> f64 {
        self.cursor
            .min((self.duration - 1. / self.fps.unwrap_or(FALLBACK_FPS)).max(0.0))
    }

    fn save(&mut self, ext: &'static str, english: bool) {
        self.stop();
        let stem = self
            .source
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        let from = if ext == "jpg" {
            self.sample_time()
        } else {
            self.start
        };
        let name = format!("{stem}-{}.{ext}", clock(from).replace(':', "-"));
        let picker = rfd::FileDialog::new()
            .add_filter(ext.to_uppercase(), &[ext])
            .set_file_name(name);
        let Some(mut output) = picker.save_file() else {
            return;
        };
        if output.extension().is_none() {
            output.set_extension(ext);
        }
        if output.exists()
            || !output
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        {
            self.notice = Some(if english {
                format!("Choose a new .{ext} filename")
            } else {
                format!("请选择未使用的 .{ext} 文件名")
            });
            return;
        }
        let (tx, rx) = mpsc::channel();
        let path = self.source.clone();
        let end = self.end;
        std::thread::spawn(move || {
            let result = if ext == "jpg" {
                frame(&path, from, &output)
            } else {
                clip(&path, from, end, &output)
            };
            let _ = tx.send(result.map(|_| output));
        });
        self.export = Some(rx);
        self.notice = None;
        self.output = None;
    }

    fn load_waveform(&mut self) {
        let (tx, rx) = mpsc::channel();
        let path = self.source.clone();
        let duration = self.duration;
        self.waveform = Some(rx);
        self.wave_error = None;
        std::thread::spawn(move || {
            let data = crate::ffmpeg::waveform(&path, duration);
            #[cfg(windows)]
            let data = data.or_else(|_| crate::native::waveform(&path, duration));
            let _ = tx.send(data.and_then(|samples| {
                anyhow::ensure!(samples.len() >= 2, "No audio samples");
                let size = (samples.len() / 2).div_ceil(1600) * 2;
                let peaks = samples
                    .chunks(size)
                    .map(|chunk| {
                        let peak = chunk
                            .chunks_exact(2)
                            .map(|p| i16::from_le_bytes([p[0], p[1]]).unsigned_abs())
                            .max()
                            .unwrap_or_default();
                        (peak as f32 / 32768.).sqrt()
                    })
                    .collect();
                Ok(peaks)
            }));
        });
    }

    fn volume(&mut self, value: f64) {
        let volume = value.clamp(0., 1.);
        self.volume = Some(volume);
        self.muted = volume == 0.;
        if let Some(player) = &mut self.playback {
            player.volume(volume);
            player.mute(self.muted);
        }
    }

    fn shortcuts(&mut self, ui: &Ui, opening: bool) {
        if ui
            .memory(|m| m.focused())
            .is_some_and(|id| egui::TextEdit::load_state(ui.ctx(), id).is_some())
            || egui::Popup::is_any_open(ui.ctx())
            || ui.memory(|m| m.top_modal_layer().is_some())
            || !ui.input(|i| i.focused)
        {
            return;
        }
        use egui::{Key, Modifiers};
        let key = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let ctrl = |key| ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
        let shift = |key| ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, key));
        if kind(&self.source) == Kind::Video {
            if shift(Key::OpenBracket) || shift(Key::OpenCurlyBracket) {
                self.step(-10);
            } else if shift(Key::CloseBracket) || shift(Key::CloseCurlyBracket) {
                self.step(10);
            } else if key(Key::OpenBracket) {
                self.step(-1);
            } else if key(Key::CloseBracket) {
                self.step(1);
            }
        }
        let index = SPEEDS
            .iter()
            .position(|&speed| speed == self.speed.unwrap_or(1.))
            .unwrap_or(3);
        if shift(Key::Period) {
            self.set_speed(SPEEDS[(index + 1).min(SPEEDS.len() - 1)]);
        }
        if shift(Key::Comma) {
            self.set_speed(SPEEDS[index.saturating_sub(1)]);
        }
        if !opening && key(Key::Space) {
            self.toggle();
        }
        if ctrl(Key::ArrowLeft) {
            self.seek(self.cursor - 5.);
        }
        if ctrl(Key::ArrowRight) {
            self.seek(self.cursor + 5.);
        }
        if ctrl(Key::ArrowUp) {
            self.volume(if self.muted {
                0.05
            } else {
                self.volume.unwrap_or(1.) + 0.05
            });
        }
        if ctrl(Key::ArrowDown) {
            self.volume(self.volume.unwrap_or(1.) - 0.05);
        }
        if key(Key::Home) {
            self.seek(0.);
        }
        if key(Key::End) {
            self.stop();
            self.seek(self.duration);
        }
        if key(Key::I) && self.cursor < self.end {
            self.set_in();
        }
        if key(Key::O) && self.cursor > self.start {
            self.end = self.cursor;
            self.stop();
        }
    }

    fn pointer_seek(&mut self, hit: &egui::Response) {
        if let Some(pointer) = hit.interact_pointer_pos()
            && (hit.is_pointer_button_down_on() || hit.clicked() || hit.dragged())
            && hit.ctx.input(|i| {
                i.pointer.button_pressed(egui::PointerButton::Primary) || i.pointer.delta().x != 0.
            })
        {
            let fraction = ((pointer.x - hit.rect.left()) / hit.rect.width()).clamp(0., 1.);
            self.seek(f64::from(fraction) * self.duration);
            hit.ctx.request_repaint();
        }
    }

    fn preview(&mut self, ui: &mut Ui, height: f32, video: bool, english: bool) {
        let width = ui.available_width().max(1.);
        let (rect, hit) = ui.allocate_exact_size(
            vec2(width, height),
            if video {
                Sense::click()
            } else {
                Sense::click_and_drag()
            },
        );
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0, BACKGROUND);
        if video {
            if let Some(tex) = &self.texture {
                let size = tex.size_vec2();
                let scale = (rect.width() / size.x).min(rect.height() / size.y);
                egui::Image::new(tex)
                    .paint_at(ui, Rect::from_center_size(rect.center(), size * scale));
            } else if self.seeking.is_some() || self.playback.is_some() {
                egui::Spinner::new()
                    .color(ACCENT)
                    .paint_at(ui, Rect::from_center_size(rect.center(), vec2(20., 20.)));
            }
            if self.playback.is_none() && self.fps.is_none() && self.frame_rate.is_none() {
                let hint = if english {
                    "Frame step estimated at 30 fps"
                } else {
                    "逐帧按 30 fps 估算"
                };
                let label = painter.layout_no_wrap(
                    hint.to_owned(),
                    FontId::proportional(12.),
                    Color32::WHITE,
                );
                let position = rect.left_bottom() + vec2(12., -label.size().y - 9.);
                painter.rect_filled(
                    Rect::from_min_size(position, label.size()).expand(4.),
                    3,
                    Color32::from_black_alpha(168),
                );
                painter.galley(position, label, Color32::WHITE);
            }
            if hit
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.toggle();
            }
            return;
        }
        if let Some(peaks) = &self.peaks {
            let count = (width / 2.).max(1.) as usize;
            let step = width / count as f32;
            let center = rect.center().y;
            let current = (self.cursor / self.duration.max(0.001)) as f32;
            for index in 0..count {
                let ratio = index as f32 / count as f32;
                let min = index * peaks.len() / count;
                let max = ((index + 1) * peaks.len() / count).max(min + 1);
                let peak = peaks[min..max].iter().copied().fold(0.0_f32, f32::max);
                let h = (peak * height.min(330.) * 0.42).max(0.65);
                let x = rect.left() + ratio * width;
                let selected = ratio <= current;
                let bar =
                    Rect::from_min_max(pos2(x, center - h), pos2(x + step * 0.72, center + h));
                painter.rect_filled(
                    bar,
                    0,
                    if selected {
                        ACCENT
                    } else {
                        Color32::from_rgb(100, 114, 133)
                    },
                );
            }
            let x = rect.left() + current * width;
            painter.rect_filled(
                Rect::from_center_size(pos2(x, center), vec2(1.5, height.min(330.) * 0.90)),
                0,
                Color32::WHITE,
            );
            self.pointer_seek(&hit.on_hover_cursor(egui::CursorIcon::ResizeHorizontal));
        } else if let Some(message) = &self.wave_error {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                if english {
                    "Waveform unavailable · Retry"
                } else {
                    "波形不可用 · 点击重试"
                },
                FontId::proportional(13.),
                DIM,
            );
            if hit
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(message)
                .clicked()
            {
                self.load_waveform();
            }
        } else {
            egui::Spinner::new()
                .color(ACCENT)
                .paint_at(ui, Rect::from_center_size(rect.center(), vec2(20., 20.)));
        }
    }

    fn scrub(&mut self, ui: &mut Ui) {
        let (rect, hit) = ui.allocate_exact_size(
            vec2(ui.available_width().max(1.), 18.),
            Sense::click_and_drag(),
        );
        self.pointer_seek(&hit);
        let x = |time: f64| rect.left() + rect.width() * (time / self.duration.max(0.001)) as f32;
        let y = rect.center().y;
        let bar = |left, right, height, color| {
            ui.painter().rect_filled(
                Rect::from_min_max(pos2(left, y - height), pos2(right, y + height)),
                1,
                color,
            );
        };
        bar(rect.left(), rect.right(), 1.5, Color32::from_gray(71));
        bar(
            x(self.start),
            x(self.end),
            1.5,
            Color32::from_rgb(75, 107, 148),
        );
        bar(rect.left(), x(self.cursor), 1.5, ACCENT);
        for t in [self.start, self.end] {
            bar(x(t) - 1., x(t) + 1., 5., ACCENT);
        }
        ui.painter().circle_filled(
            pos2(x(self.cursor), y),
            if hit.hovered() { 5.5 } else { 4. },
            Color32::WHITE,
        );
        if let Some(p) = hit.hover_pos() {
            let time = f64::from((p.x - rect.left()) / rect.width()) * self.duration;
            hit.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text_at_pointer(clock(time));
        }
    }

    fn transport(&mut self, ui: &mut Ui, english: bool) {
        let tr = |en: &'static str, zh: &'static str| if english { en } else { zh };
        let width = ui.available_width();
        let video = kind(&self.source) == Kind::Video;
        ui.horizontal(|ui| {
            let playing = self.playback.is_some();
            let frames = if ui.input(|i| i.modifiers.shift) {
                10
            } else {
                1
            };
            if video
                && icon(
                    ui,
                    ic::SKIP_BACK,
                    tr(
                        "Previous frame   [   ·   Shift + [   −10",
                        "上一帧   [   ·   Shift + [   后退 10 帧",
                    ),
                )
                .clicked()
            {
                self.step(-frames);
            }
            if icon(
                ui,
                if playing { ic::PAUSE } else { ic::PLAY },
                tr("Play / pause   Space", "播放 / 暂停   空格"),
            )
            .clicked()
            {
                self.toggle();
            }
            if video
                && icon(
                    ui,
                    ic::SKIP_FORWARD,
                    tr(
                        "Next frame   ]   ·   Shift + ]   +10",
                        "下一帧   ]   ·   Shift + ]   前进 10 帧",
                    ),
                )
                .clicked()
            {
                self.step(frames);
            }
            if width > 600.
                && icon(ui, ic::ARROW_LINE_LEFT, tr("Go to in point", "跳到入点")).clicked()
            {
                self.seek(self.start);
            }
            let name = format!("{}  /  {}", clock(self.cursor), clock(self.duration));
            ui.label(
                RichText::new(if width < 445. {
                    clock(self.cursor)
                } else {
                    name.clone()
                })
                .monospace()
                .size(if width < 390. { 11.5 } else { 12.5 }),
            )
            .on_hover_text(name);
            if width > 670.
                && let Some(fps) = self.fps
            {
                ui.label(RichText::new(format!("{fps:.2} fps")).size(11.5).color(DIM));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut speed = self.speed.unwrap_or(1.);
                egui::ComboBox::from_id_salt("timeline-speed")
                    .width(66.)
                    .height(185.)
                    .selected_text(format!("{speed}×"))
                    .show_ui(ui, |ui| {
                        for rate in SPEEDS {
                            ui.selectable_value(&mut speed, rate, format!("{rate}×"));
                        }
                    })
                    .response
                    .on_hover_text(tr("Speed   Shift + , / .", "播放速度   Shift + , / ."));
                if speed != self.speed.unwrap_or(1.) {
                    self.set_speed(speed);
                }
                let repeat =
                    Button::new(RichText::new(ic::REPEAT).size(18.).color(if self.looping {
                        BACKGROUND
                    } else {
                        ui.visuals().text_color()
                    }))
                    .selected(self.looping)
                    .frame_when_inactive(self.looping)
                    .min_size(vec2(25., 24.));
                if ui
                    .add(repeat)
                    .on_hover_text(if self.looping {
                        tr("Stop looping", "取消循环播放")
                    } else {
                        tr("Loop in/out range", "循环播放入出点范围")
                    })
                    .clicked()
                {
                    self.looping = !self.looping;
                    if let Some(player) = &self.playback {
                        player.loop_from(self.looping.then_some(self.start));
                    }
                }
                let mut volume = if self.muted {
                    0.
                } else {
                    self.volume.unwrap_or(1.)
                };
                let label = format!(
                    "{}  {:.0}%   Ctrl + ↑ / ↓",
                    tr("Volume", "音量"),
                    volume * 100.
                );
                ui.spacing_mut().slider_width = (ui.available_width() - 40.).clamp(32., 100.);
                if ui.available_width() > 72.
                    && ui
                        .add(
                            egui::Slider::new(&mut volume, 0.0..=1.)
                                .step_by(0.01)
                                .show_value(false),
                        )
                        .on_hover_text(&label)
                        .changed()
                {
                    self.volume(volume);
                }
                if icon(
                    ui,
                    if self.muted {
                        ic::SPEAKER_SLASH
                    } else {
                        ic::SPEAKER_HIGH
                    },
                    &label,
                )
                .clicked()
                {
                    if self.muted {
                        self.volume(self.volume.filter(|v| *v > 0.).unwrap_or(0.8));
                    } else {
                        self.muted = true;
                        if let Some(player) = &mut self.playback {
                            player.mute(true);
                        }
                    }
                }
            });
        });
    }

    fn edit(&mut self, ui: &mut Ui, video: bool, english: bool) {
        let tr = |en: &'static str, zh: &'static str| if english { en } else { zh };
        let width = ui.available_width();
        ui.horizontal(|ui| {
            if icon(
                ui,
                ic::CARET_LINE_LEFT,
                tr("Set in point   I", "设入点   I"),
            )
            .clicked()
                && self.cursor < self.end
            {
                self.set_in();
            }
            let decimals = if width < 390. && self.duration >= 3600. {
                2
            } else {
                3
            };
            if ui
                .add(
                    egui::DragValue::new(&mut self.start)
                        .speed(0.01)
                        .fixed_decimals(decimals)
                        .range(0.0..=(self.end - 0.001).max(0.0)),
                )
                .on_hover_text(tr("In point (s)", "入点（秒）"))
                .changed()
            {
                self.stop();
                self.seek(self.start);
            }
            if icon(
                ui,
                ic::CARET_LINE_RIGHT,
                tr("Set out point   O", "设出点   O"),
            )
            .clicked()
                && self.cursor > self.start
            {
                self.end = self.cursor;
                self.stop();
            }
            if ui
                .add(
                    egui::DragValue::new(&mut self.end)
                        .speed(0.01)
                        .fixed_decimals(decimals)
                        .range((self.start + 0.001).min(self.duration)..=self.duration),
                )
                .on_hover_text(tr("Out point (s)", "出点（秒）"))
                .changed()
            {
                self.stop();
                self.seek(self.end);
            }
            if icon(
                ui,
                ic::ARROW_COUNTER_CLOCKWISE,
                tr("Reset range", "重置范围"),
            )
            .clicked()
            {
                self.start = 0.;
                self.end = self.duration;
                if self.playback.is_some() {
                    self.play();
                }
            }
            if width > 525. {
                ui.label(
                    RichText::new(format!("{:.2}s", self.end - self.start))
                        .size(12.)
                        .color(DIM),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let busy = self.export.is_some();
                let text = if width < 425. {
                    if video { "MP4" } else { "WAV" }
                } else if video {
                    tr("Export MP4", "导出 MP4")
                } else {
                    tr("Export WAV", "导出 WAV")
                };
                let label = Button::new(RichText::new(text).color(BACKGROUND).size(13.).strong())
                    .fill(ACCENT)
                    .min_size(vec2(44., 24.));
                let tip = format!(
                    "{}  {:.3}s",
                    tr("Export range", "导出片段"),
                    self.end - self.start
                );
                if ui.add_enabled(!busy, label).on_hover_text(tip).clicked() {
                    self.save(if video { "mp4" } else { "wav" }, english);
                }
                ui.add_enabled_ui(!busy, |ui| {
                    if video
                        && icon(ui, ic::CAMERA, tr("Save frame as JPEG", "抽帧保存为 JPEG"))
                            .clicked()
                    {
                        self.save("jpg", english);
                    }
                    if video
                        && icon(
                            ui,
                            ic::WAVEFORM,
                            tr("Export audio as WAV", "提取音频为 WAV"),
                        )
                        .clicked()
                    {
                        self.save("wav", english);
                    }
                });
            });
        });
    }

    fn status(&mut self, ui: &mut Ui, english: bool) {
        let tr = |en: &'static str, zh: &'static str| if english { en } else { zh };
        if let Some(err) = &self.preview_error {
            let retry = ui
                .horizontal(|ui| {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        tr("Could not preview", "无法预览"),
                    )
                    .on_hover_text(err);
                    ui.small_button(tr("Retry", "重试")).clicked()
                })
                .inner;
            if retry {
                self.play();
            }
        } else if let Some(notice) = &self.notice {
            let dismiss = ui
                .horizontal(|ui| {
                    let dismiss = icon(ui, ic::X, tr("Dismiss", "关闭")).clicked();
                    ui.add(
                        egui::Label::new(RichText::new(notice).color(ui.visuals().error_fg_color))
                            .truncate(),
                    )
                    .on_hover_text(notice);
                    dismiss
                })
                .inner;
            if dismiss {
                self.notice = None;
            }
        } else if self.export.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak(tr("Exporting", "正在导出"));
            });
        } else if let Some(path) = &self.output {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let label = format!("{}  {name}", tr("Drag", "拖出"));
            let item = ui
                .add(Button::new(label).truncate().sense(Sense::click_and_drag()))
                .on_hover_cursor(egui::CursorIcon::Grab)
                .on_hover_text(tr(
                    "Click to reveal or drag into your editor",
                    "点击定位文件，或拖到剪辑软件中",
                ));
            let result = if item.drag_started_by(egui::PointerButton::Primary) {
                let result = platform::drag_files(std::slice::from_ref(path));
                ui.ctx().stop_dragging();
                ui.ctx().request_repaint();
                result
            } else if item.clicked() {
                platform::reveal(path)
            } else {
                Ok(())
            };
            if let Err(err) = result {
                self.notice = Some(err.to_string());
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, path: &Path, duration: f64, english: bool) {
        let known = if duration.is_finite() {
            duration.max(0.)
        } else {
            0.
        };
        let changed = path != self.source;
        let opening = self.autoplay || changed;
        let video = kind(path) == Kind::Video;
        if changed {
            *self = Self {
                source: path.to_owned(),
                duration: known,
                end: known,
                volume: self.volume,
                speed: self.speed,
                looping: self.looping,
                muted: self.muted,
                export: self.export.take(),
                output: self.output.take(),
                ..Default::default()
            };
            if video {
                let (tx, rx) = mpsc::channel();
                self.frame_rate = Some(rx);
                let path = path.to_owned();
                std::thread::spawn(move || {
                    #[cfg(windows)]
                    let fps = crate::native::frame_rate(&path)
                        .ok()
                        .or_else(|| crate::ffmpeg::frame_rate(&path));
                    #[cfg(not(windows))]
                    let fps = crate::ffmpeg::frame_rate(&path);
                    let _ = tx.send(fps);
                });
            }
        } else if self.duration <= 0. && known > 0. {
            self.duration = known;
            self.end = known;
        }
        if opening {
            self.autoplay = false;
            self.play();
        }
        self.poll(ui, video);
        if !video
            && self.duration > 0.
            && self.peaks.is_none()
            && self.waveform.is_none()
            && self.wave_error.is_none()
        {
            self.load_waveform();
        }
        self.shortcuts(ui, opening);
        ui.scope(|ui| {
            ui.spacing_mut().button_padding = vec2(4., 2.);
            ui.spacing_mut().interact_size = vec2(22., 24.);
            ui.spacing_mut().item_spacing = vec2(4., 3.);
            ui.visuals_mut().selection.bg_fill = ACCENT;
            let has_status = self.preview_error.is_some()
                || self.export.is_some()
                || self.output.is_some()
                || self.notice.is_some();
            let height = (ui.available_height() - 83. - if has_status { 29. } else { 0. }).max(20.);
            self.preview(ui, height, video, english);
            ui.add_enabled_ui(self.duration > 0., |ui| {
                self.scrub(ui);
                self.transport(ui, english);
                self.edit(ui, video, english);
            });
            self.status(ui, english);
        });
    }
}

#[cfg(all(test, windows))]
#[test]
fn frame_steps_and_selected_range_loop() -> Result<()> {
    use crate::{native, player::Command};
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("timeline.mp4");
    crate::tests::test_film(&path)?;
    let fps = native::frame_rate(&path)?;
    assert!((fps - 25.).abs() < 0.01);
    let mut timeline = Timeline {
        source: path.clone(),
        fps: Some(fps),
        duration: 2.,
        end: 2.,
        ..Default::default()
    };
    timeline.step(1);
    assert!((timeline.cursor - 0.04).abs() < 0.001);
    timeline.step(10);
    assert!((timeline.cursor - 0.44).abs() < 0.001);
    timeline.step(-10);
    assert!((timeline.cursor - 0.04).abs() < 0.001);
    timeline.step(-1);
    assert_eq!(timeline.cursor, 0.);
    timeline.fps = None;
    timeline.step(1);
    assert!((timeline.cursor - 1. / 30.).abs() < 0.0001);

    let (tx, commands) = mpsc::channel();
    tx.send(Command::Rate(2.0))?;
    tx.send(Command::LoopFrom(Some(0.4)))?;
    let mut advanced = false;
    let mut looped = false;
    let mut first = None;
    let timeout = std::time::Instant::now();
    let settings = Settings {
        start: 0.4,
        end: 1.6,
        looping: false,
        muted: true,
        resolution: 240,
    };
    native::play(&path, settings, &commands, |sample| {
        let start = first.get_or_insert_with(std::time::Instant::now);
        if sample.time > 1.34 {
            advanced = true;
        }
        if advanced && (0.38..0.7).contains(&sample.time) {
            looped = true;
            assert!(
                start.elapsed() < Duration::from_secs_f32(1.1),
                "2× playback did not accelerate"
            );
        }
        !looped && timeout.elapsed() < Duration::from_secs(6)
    })?;
    assert!(looped, "Loop must restart at the selected in point");
    Ok(())
}
