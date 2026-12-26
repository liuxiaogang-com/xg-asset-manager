use anyhow::Result;
use egui::{ColorImage, TextureHandle, TextureOptions, Ui};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    time::Duration,
};

pub(crate) struct Settings {
    pub start: f64,
    pub end: f64,
    pub muted: bool,
    pub looping: bool,
    pub resolution: u32,
}

pub(crate) enum Command {
    Seek(f64, u64),
    Mute(bool),
    Volume(f64),
    Rate(f64),
    LoopFrom(Option<f64>),
}

pub(crate) struct Sample {
    pub time: f64,
    pub duration: f64,
    pub generation: u64,
    pub frame: Option<ColorImage>,
}

/// One active decoder, one queued frame. Dropping the UI handle wakes the decoder
/// and closes the player without joining a potentially slow network file operation.
pub(crate) struct Stream {
    request: Sender<Command>,
    result: Receiver<Result<Sample>>,
    muted: bool,
    generation: u64,
    latest: f64,
}

impl Stream {
    pub fn new(path: &Path, settings: Settings) -> Self {
        let (request, commands) = mpsc::channel();
        let (send, result) = mpsc::sync_channel(1);
        let muted = settings.muted;
        let file = path.to_owned();
        std::thread::spawn(move || {
            #[cfg(windows)]
            let work = crate::native::play(&file, settings, &commands, |sample| {
                !matches!(
                    send.try_send(Ok(sample)),
                    Err(mpsc::TrySendError::Disconnected(_))
                )
            });
            #[cfg(not(windows))]
            let work: Result<()> = {
                let _ = (commands, settings, file);
                Err(anyhow::anyhow!("Native player unavailable"))
            };
            if let Err(error) = work {
                let _ = send.send(Err(error));
            }
        });
        Self {
            request,
            result,
            muted,
            generation: 0,
            latest: 0.0,
        }
    }

    pub fn seek(&mut self, time: f64) {
        if !time.is_finite() {
            return;
        }
        self.latest = time;
        self.generation = self.generation.wrapping_add(1);
        let _ = self.request.send(Command::Seek(time, self.generation));
    }

    pub fn mute(&mut self, muted: bool) {
        if muted != self.muted {
            self.muted = muted;
            let _ = self.request.send(Command::Mute(muted));
        }
    }

    pub fn volume(&self, value: f64) {
        let _ = self.request.send(Command::Volume(value.clamp(0., 1.)));
    }

    pub fn rate(&self, value: f64) {
        let _ = self.request.send(Command::Rate(value));
    }

    pub fn loop_from(&self, start: Option<f64>) {
        let _ = self.request.send(Command::LoopFrom(start));
    }

    pub fn poll(&self) -> std::result::Result<Result<Sample>, TryRecvError> {
        match self.result.try_recv() {
            // Show the latest available image while a newer seek is in flight.
            // Do not rewind the progress marker to an earlier mouse position.
            Ok(Ok(mut sample)) if sample.generation != self.generation => {
                sample.time = self.latest.clamp(0.0, sample.duration);
                Ok(Ok(sample))
            }
            result => result,
        }
    }
}

pub(crate) fn texture(ui: &Ui, slot: &mut Option<TextureHandle>, image: ColorImage) {
    if let Some(texture) = slot {
        texture.set(image, TextureOptions::LINEAR);
    } else {
        *slot = Some(
            ui.ctx()
                .load_texture("media-frame", image, TextureOptions::LINEAR),
        );
    }
}

#[derive(Default)]
pub struct HoverPlayer {
    path: PathBuf,
    player: Option<Stream>,
    frame: Option<TextureHandle>,
    time: f64,
    duration: f64,
    error: Option<String>,
}

impl HoverPlayer {
    pub fn stop(&mut self) {
        *self = Self::default();
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub fn duration(&self) -> f64 {
        self.duration
    }

    /// Provide a seek target only on pointer movement. With no new target, playback continues.
    pub fn update(
        &mut self,
        ui: &Ui,
        path: &Path,
        duration: f64,
        seconds: Option<f64>,
        muted: bool,
    ) -> (Option<TextureHandle>, f64) {
        if !ui.input(|i| i.focused) {
            self.stop();
            return (None, 0.0);
        }
        let seconds = seconds
            .filter(|time| time.is_finite())
            .map(|time| time.max(0.));
        if self.path != path {
            self.stop();
            self.duration = if duration.is_finite() {
                duration.max(0.0)
            } else {
                0.0
            };
            self.path = path.to_owned();
            self.time = seconds.unwrap_or(0.0);
            self.player = Some(Stream::new(
                path,
                Settings {
                    start: self.time,
                    end: 0.,
                    muted,
                    looping: true,
                    resolution: 480,
                },
            ));
        } else if let Some(player) = &mut self.player {
            player.mute(muted);
            if let Some(time) = seconds {
                player.seek(time);
                self.time = if self.duration > 0. {
                    time.min(self.duration)
                } else {
                    time
                };
            }
        }
        if let Some(player) = &self.player {
            match player.poll() {
                Ok(Ok(sample)) => {
                    self.duration = sample.duration;
                    self.time = sample.time;
                    if let Some(frame) = sample.frame {
                        texture(ui, &mut self.frame, frame);
                    }
                }
                Ok(Err(err)) => {
                    self.error = Some(format!("{err:#}"));
                    self.player = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.error = Some("Preview stopped".to_owned());
                    self.player = None;
                }
                Err(TryRecvError::Empty) => {}
            }
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        (self.frame.clone(), self.time)
    }
}
