use super::{Info, Kind};
use anyhow::{Result, ensure};
use image::DynamicImage;
use std::path::Path;
use windows::{
    Foundation::TimeSpan,
    Media::{
        Editing::{MediaClip, MediaComposition, MediaTrimmingPreference, VideoFramePrecision},
        MediaProperties::{AudioEncodingQuality, MediaEncodingProfile},
        Transcoding::{MediaTranscoder, TranscodeFailureReason},
    },
    Storage::{
        FileProperties::{ThumbnailMode, ThumbnailType},
        StorageFile,
        Streams::{Buffer, DataReader, IBuffer, InputStreamOptions},
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::HSTRING,
};

struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: thread_local drops on its owner thread, once per successful initialization.
            unsafe { RoUninitialize() }
        }
    }
}

fn storage(path: &Path) -> Result<StorageFile> {
    thread_local! {
        // SAFETY: a worker owns the lifetime of its COM apartment. A pre-existing STA is retained.
        static COM: Apartment = Apartment(unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok());
    }
    COM.with(|_| ());
    let path = std::path::absolute(path)?;
    Ok(StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?)
}

fn span(seconds: f64) -> TimeSpan {
    TimeSpan {
        Duration: (seconds * 10_000_000.).round() as i64,
    }
}

pub(crate) fn info(path: &Path, kind: Kind) -> Result<Info> {
    let properties = storage(path)?.Properties()?;
    match kind {
        Kind::Audio => {
            let p = properties.GetMusicPropertiesAsync()?.join()?;
            Ok(Info {
                duration: p.Duration()?.Duration as f64 / 10_000_000.,
                ..Default::default()
            })
        }
        Kind::Video => {
            let p = properties.GetVideoPropertiesAsync()?.join()?;
            let (mut width, mut height) = (p.Width()?, p.Height()?);
            if p.Orientation()?.0 % 180 != 0 {
                std::mem::swap(&mut width, &mut height);
            }
            Ok(Info {
                width,
                height,
                duration: p.Duration()?.Duration as f64 / 10_000_000.,
            })
        }
        _ => {
            let p = properties.GetImagePropertiesAsync()?.join()?;
            Ok(Info {
                width: p.Width()?,
                height: p.Height()?,
                duration: 0.0,
            })
        }
    }
}

fn decode(buffer: IBuffer) -> Result<DynamicImage> {
    let mut data = vec![0; buffer.Length()? as usize];
    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut data)?;
    Ok(image::load_from_memory(&data)?)
}

pub(crate) fn thumbnail(path: &Path, max: u32) -> Result<DynamicImage> {
    let source = storage(path)?;
    let stream = source
        .GetThumbnailAsyncOverloadDefaultOptions(ThumbnailMode::SingleItem, max)?
        .join()?;
    ensure!(stream.Type()? == ThumbnailType::Image, "No image preview");
    let size = stream.Size()?;
    ensure!(size > 0 && size <= 16 << 20, "Invalid shell thumbnail");
    let buffer = Buffer::Create(size as u32)?;
    decode(
        stream
            .ReadAsync(&buffer, size as u32, InputStreamOptions::None)?
            .join()?,
    )
}

pub(crate) fn frame(path: &Path, time: f64, max: u32) -> Result<DynamicImage> {
    let clip = MediaClip::CreateFromFileAsync(&storage(path)?)?.join()?;
    FrameSource::new(clip, max)?.at(time)
}

struct FrameSource {
    composition: MediaComposition,
    width: i32,
    height: i32,
}

impl FrameSource {
    fn new(clip: MediaClip, max: u32) -> Result<Self> {
        let metadata = clip.GetVideoEncodingProperties()?;
        let (width, height) = (metadata.Width()?, metadata.Height()?);
        let bound = width.max(height);
        let scale = if max == 0 || max >= bound {
            1.0
        } else {
            max as f64 / bound as f64
        };
        let dimension = |n: u32| (n as f64 * scale).round().max(1.0) as i32;
        let composition = MediaComposition::new()?;
        composition.Clips()?.Append(&clip)?;
        Ok(Self {
            composition,
            width: dimension(width),
            height: dimension(height),
        })
    }
    fn at(&self, time: f64) -> Result<DynamicImage> {
        let image = self
            .composition
            .GetThumbnailAsync(
                span(time),
                self.width,
                self.height,
                VideoFramePrecision::NearestFrame,
            )?
            .join()?;
        let size = image.Size()?;
        ensure!(size > 0 && size <= 64 << 20, "Invalid video preview");
        let buffer = Buffer::Create(size as u32)?;
        decode(
            image
                .ReadAsync(&buffer, size as u32, InputStreamOptions::None)?
                .join()?,
        )
    }
}

pub(crate) fn clip(path: &Path, start: f64, end: f64, output: &Path, audio: bool) -> Result<()> {
    let source = storage(path)?;
    let destination = storage(output)?;
    if !audio {
        // MediaComposition chooses a complete profile compatible with the input,
        // including frame rate and pixel aspect ratio.
        let clip = MediaClip::CreateFromFileAsync(&source)?.join()?;
        let duration = clip.OriginalDuration()?.Duration as f64 / 10_000_000.0;
        clip.SetTrimTimeFromStart(span(start))?;
        clip.SetTrimTimeFromEnd(span((duration - end).max(0.0)))?;
        let composition = MediaComposition::new()?;
        composition.Clips()?.Append(&clip)?;
        let reason = composition
            .RenderToFileWithTrimmingPreferenceAsync(
                &destination,
                MediaTrimmingPreference::Precise,
            )?
            .join()?;
        ensure!(
            reason == TranscodeFailureReason::None,
            "Video export failed ({reason:?})"
        );
        return Ok(());
    }
    let profile = MediaEncodingProfile::CreateWav(AudioEncodingQuality::High)?;
    let transcoder = MediaTranscoder::new()?;
    transcoder.SetTrimStartTime(span(start))?;
    transcoder.SetTrimStopTime(span(end))?;
    let prepared = transcoder
        .PrepareFileTranscodeAsync(&source, &destination, &profile)?
        .join()?;
    ensure!(
        prepared.CanTranscode()?,
        "Unsupported Windows codec ({:?})",
        prepared.FailureReason()?
    );
    prepared.TranscodeAsync()?.join()?;
    Ok(())
}

#[cfg(feature = "desktop")]
pub(crate) fn waveform(path: &Path, duration: f64) -> Result<Vec<u8>> {
    use windows::{
        Media::MediaProperties::AudioEncodingProperties,
        Storage::{FileAccessMode, Streams::InMemoryRandomAccessStream},
    };
    ensure!(
        duration > 0. && duration <= 1200.,
        "For long recordings, install FFmpeg to see the waveform"
    );
    let source = storage(path)?.OpenAsync(FileAccessMode::Read)?.join()?;
    let output = InMemoryRandomAccessStream::new()?;
    let profile = MediaEncodingProfile::CreateWav(AudioEncodingQuality::Low)?;
    profile.SetAudio(&AudioEncodingProperties::CreatePcm(8000, 1, 16)?)?;
    let transcoder = MediaTranscoder::new()?;
    let work = transcoder
        .PrepareStreamTranscodeAsync(&source, &output, &profile)?
        .join()?;
    ensure!(work.CanTranscode()?, "Audio decoder unavailable");
    work.TranscodeAsync()?.join()?;
    let len = output.Size()?;
    ensure!((44..=32 << 20).contains(&len), "Unexpected PCM length");
    output.Seek(0)?;
    let bytes = output
        .ReadAsync(
            &Buffer::Create(len as u32)?,
            len as u32,
            InputStreamOptions::None,
        )?
        .join()?;
    let mut wav = vec![0; bytes.Length()? as usize];
    DataReader::FromBuffer(&bytes)?.ReadBytes(&mut wav)?;
    let header = wav
        .windows(4)
        .position(|w| w == b"data")
        .ok_or_else(|| anyhow::anyhow!("PCM header missing"))?;
    ensure!(header + 8 < wav.len(), "No audio samples");
    wav.drain(..header + 8);
    Ok(wav)
}

#[cfg(feature = "desktop")]
pub(crate) fn frame_rate(path: &Path) -> Result<f64> {
    let profile = MediaEncodingProfile::CreateFromFileAsync(&storage(path)?)?.join()?;
    let rate = profile.Video()?.FrameRate()?;
    let fps = f64::from(rate.Numerator()?) / f64::from(rate.Denominator()?);
    ensure!(fps.is_finite() && fps > 0.0, "Unknown frame rate");
    Ok(fps)
}

#[cfg(feature = "desktop")]
use crate::player::{Command, Sample, Settings};
#[cfg(feature = "desktop")]
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError},
    time::{Duration, Instant},
};

#[cfg(feature = "desktop")]
#[derive(Default)]
struct Controls {
    time: Option<f64>,
    muted: bool,
    volume: Option<f64>,
    speed: f64,
    loop_from: Option<f64>,
    generation: u64,
}

#[cfg(feature = "desktop")]
impl Controls {
    // Wait through the frame interval, keeping only the newest pointer position.
    // Disconnect cancels immediately even if opening or waiting for another frame.
    fn read(&mut self, commands: &Receiver<Command>, interval: Duration) -> bool {
        let start = Instant::now();
        loop {
            let command = match commands.try_recv() {
                Ok(command) => command,
                Err(TryRecvError::Disconnected) => return false,
                Err(TryRecvError::Empty) => {
                    let remaining = interval.saturating_sub(start.elapsed());
                    if remaining.is_zero() {
                        return true;
                    }
                    match commands.recv_timeout(remaining) {
                        Ok(command) => command,
                        Err(RecvTimeoutError::Disconnected) => return false,
                        Err(RecvTimeoutError::Timeout) => return true,
                    }
                }
            };
            match command {
                Command::Seek(seconds, generation) => {
                    self.time = Some(seconds);
                    self.generation = generation;
                }
                Command::Mute(muted) => self.muted = muted,
                Command::Volume(level) => self.volume = Some(level),
                Command::Rate(value) => self.speed = value,
                Command::LoopFrom(start) => self.loop_from = start,
            }
        }
    }
}

#[cfg(feature = "desktop")]
pub(crate) fn play(
    path: &Path,
    settings: Settings,
    commands: &Receiver<Command>,
    mut send: impl FnMut(Sample) -> bool,
) -> Result<()> {
    use windows::Media::{Core::MediaSource, Playback::MediaPlayer};
    let mut controls = Controls {
        time: Some(settings.start),
        muted: settings.muted,
        speed: 1.,
        ..Default::default()
    };
    let video = super::kind(path) == Kind::Video;
    let file = storage(path)?;
    if !controls.read(commands, Duration::ZERO) {
        return Ok(());
    }
    let player = MediaPlayer::new()?;
    let playback = (|| -> Result<()> {
        player.CommandManager()?.SetIsEnabled(false)?;
        player.SetIsVideoFrameServerEnabled(video)?;
        player.SetIsLoopingEnabled(settings.looping)?;
        player.SetIsMuted(controls.muted)?;
        player.SetAutoPlay(false)?;
        player.SetSource(&MediaSource::CreateFromStorageFile(&file)?)?;
        let session = player.PlaybackSession()?;
        let opened = Instant::now();
        while session.NaturalDuration()?.Duration <= 0 || video && session.NaturalVideoWidth()? == 0
        {
            ensure!(
                opened.elapsed() < Duration::from_secs(4),
                "Windows could not open this stream"
            );
            if !controls.read(commands, Duration::from_millis(10)) {
                return Ok(());
            }
        }
        let duration = session.NaturalDuration()?.Duration as f64 / 10_000_000.;
        let frames = if video {
            Some(FrameReader::new(
                session.NaturalVideoWidth()?,
                session.NaturalVideoHeight()?,
                settings.resolution,
            )?)
        } else {
            None
        };
        let mut playing = false;
        let mut last_active = Instant::now();
        let mut previous = -1.0;
        let mut muted = player.IsMuted()?;
        let mut speed = 1.0;
        let mut period = Duration::ZERO;
        while controls.read(commands, period) {
            let tick = Instant::now();
            if controls.muted != muted {
                player.SetIsMuted(controls.muted)?;
                muted = controls.muted;
            }
            if let Some(volume) = controls.volume.take() {
                player.SetVolume(volume)?;
            }
            if let Some(time) = controls.time.take() {
                let seek = time.clamp(0., (duration - 0.04).max(0.));
                if seek > 0.0 || playing {
                    session.SetPosition(span(seek))?;
                }
                player.Play()?;
                playing = false;
                last_active = tick;
                previous = -1.;
                speed = session.PlaybackRate()?;
            }
            if speed != controls.speed {
                session.SetPlaybackRate(controls.speed)?;
                speed = controls.speed;
            }
            use windows::Media::Playback::MediaPlaybackState;
            let state = session.PlaybackState()?;
            let position = (session.Position()?.Duration as f64 / 10_000_000.).clamp(0., duration);
            if !settings.looping
                && playing
                && (settings.end > 0. && position >= settings.end
                    || state == MediaPlaybackState::Paused)
            {
                if let Some(from) = controls.loop_from {
                    controls.time = Some(from);
                    period = Duration::ZERO;
                    continue;
                }
                break;
            }
            ensure!(
                last_active.elapsed() < Duration::from_secs(4),
                "Playback stalled"
            );
            if state == MediaPlaybackState::Playing && (position - previous).abs() > 0.0001 {
                playing = true;
                last_active = tick;
                previous = position;
                let frame = frames
                    .as_ref()
                    .map(|reader| reader.capture(&player))
                    .transpose()?;
                if !send(Sample {
                    time: position,
                    duration,
                    generation: controls.generation,
                    frame,
                }) {
                    break;
                }
            }
            period =
                Duration::from_millis(if video { 33 } else { 40 }).saturating_sub(tick.elapsed());
        }
        Ok(())
    })();
    let closed = player.Close();
    if let Err(error) = playback {
        if video && controls.read(commands, Duration::ZERO) {
            // Some workstations lack an audio endpoint or a usable D3D frame server.
            // Keep seek and video preview available using the system frame decoder.
            return silent_preview(&file, settings, commands, controls, send)
                .map_err(|fallback| anyhow::anyhow!("{error}; {fallback}"));
        }
        return Err(error);
    }
    closed?;
    Ok(())
}

#[cfg(feature = "desktop")]
struct FrameReader {
    surface: windows::Media::VideoFrame,
    cpu: windows::Media::VideoFrame,
    buffer: Buffer,
    size: [usize; 2],
}
#[cfg(feature = "desktop")]
impl FrameReader {
    fn new(width: u32, height: u32, resolution: u32) -> Result<Self> {
        use windows::{
            Graphics::{DirectX::DirectXPixelFormat, Imaging::BitmapPixelFormat},
            Media::VideoFrame,
        };
        ensure!(width > 0 && height > 0, "Invalid video dimensions");
        let scale = (resolution as f64 / width.max(height) as f64).min(1.0);
        let even = |n: u32| ((n as f64 * scale).round() as i32 & !1).max(2);
        let (w, h) = (even(width), even(height));
        Ok(Self {
            surface: VideoFrame::CreateAsDirect3D11SurfaceBacked(
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                w,
                h,
            )?,
            cpu: VideoFrame::Create(BitmapPixelFormat::Bgra8, w, h)?,
            buffer: Buffer::Create((w * h * 4) as u32)?,
            size: [w as usize, h as usize],
        })
    }

    fn capture(&self, player: &windows::Media::Playback::MediaPlayer) -> Result<egui::ColorImage> {
        player.CopyFrameToVideoSurface(&self.surface.Direct3DSurface()?)?;
        self.surface.CopyToAsync(&self.cpu)?.join()?;
        self.cpu.SoftwareBitmap()?.CopyToBuffer(&self.buffer)?;
        let mut bytes = vec![0u8; self.size[0] * self.size[1] * 4];
        DataReader::FromBuffer(&self.buffer)?.ReadBytes(&mut bytes)?;
        let pixels = bytes
            .chunks_exact(4)
            .map(|p| egui::Color32::from_rgb(p[2], p[1], p[0]))
            .collect();
        Ok(egui::ColorImage::new(self.size, pixels))
    }
}

#[cfg(feature = "desktop")]
fn silent_preview(
    file: &StorageFile,
    settings: Settings,
    commands: &Receiver<Command>,
    mut controls: Controls,
    mut send: impl FnMut(Sample) -> bool,
) -> Result<()> {
    let clip = MediaClip::CreateFromFileAsync(file)?.join()?;
    let duration = clip.OriginalDuration()?.Duration as f64 / 10_000_000.;
    ensure!(duration.is_finite() && duration > 0.0, "No video duration");
    let frames = FrameSource::new(clip, settings.resolution.min(640))?;
    let mut position = settings.start;
    let mut tick = Instant::now();
    let mut pause = Duration::ZERO;
    while controls.read(commands, pause) {
        let now = Instant::now();
        position = controls
            .time
            .take()
            .map(|t| t.clamp(0., (duration - 0.04).max(0.)))
            .unwrap_or_else(|| position + now.duration_since(tick).as_secs_f64() * controls.speed);
        tick = now;
        if settings.looping {
            position %= duration;
        } else if position >= duration || (settings.end > 0. && position >= settings.end) {
            if let Some(from) = controls.loop_from {
                position = from;
            } else {
                break;
            }
        }
        let image = frames.at(position)?.into_rgb8();
        let frame =
            egui::ColorImage::from_rgb([image.width() as usize, image.height() as usize], &image);
        if !send(Sample {
            time: position,
            duration,
            generation: controls.generation,
            frame: Some(frame),
        }) {
            break;
        }
        pause = Duration::from_millis(66).saturating_sub(tick.elapsed());
    }
    Ok(())
}
