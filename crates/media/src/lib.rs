//! Blocking media operations. Decode on the catalog workers, never inside a paint call.
use anyhow::{Context, Result, ensure};
use image::{DynamicImage, RgbImage, codecs::jpeg::JpegEncoder};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::Path};

mod art;
mod ffmpeg;
#[cfg(windows)]
#[path = "windows.rs"]
mod native;
#[cfg(feature = "desktop")]
mod player;
#[cfg(feature = "desktop")]
pub use player::HoverPlayer;
#[cfg(feature = "desktop")]
mod timeline;
#[cfg(feature = "desktop")]
pub use timeline::Timeline;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub duration: f64,
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Video,
    Audio,
    Raster,
    Design,
    Font,
    Svg,
    Other,
}

fn kind(path: &Path) -> Kind {
    match extension(path).as_str() {
        "mp4" | "mkv" | "m4v" | "mov" | "avi" | "wmv" | "flv" | "webm" | "mts" | "m2ts" | "mpg"
        | "mpeg" | "mxf" | "ts" | "3gp" | "ogv" | "vob" | "rmvb" | "r3d" | "braw" => Kind::Video,
        "wav" | "mp3" | "flac" | "ogg" | "oga" | "m4a" | "aac" | "wma" | "aif" | "aiff"
        | "opus" | "amr" | "ape" | "ac3" | "mid" | "midi" => Kind::Audio,
        "jpg" | "jpeg" | "jpe" | "png" | "gif" | "bmp" | "tif" | "tiff" | "webp" | "ico"
        | "hdr" | "tga" | "qoi" => Kind::Raster,
        "svg" => Kind::Svg,
        "ttf" | "otf" | "ttc" => Kind::Font,
        "avif" | "heic" | "heif" | "psd" | "psb" | "dng" | "cr2" | "cr3" | "nef" | "arw"
        | "raf" | "orf" | "rw2" | "exr" | "jxl" => Kind::Design,
        _ => Kind::Other,
    }
}

/// FFmpeg is optional. Windows can use installed system codecs without it.
pub fn available() -> bool {
    ffmpeg::tool("ffmpeg").is_some() && ffmpeg::tool("ffprobe").is_some()
}

pub fn info(path: &Path) -> Result<Info> {
    let kind = kind(path);
    match kind {
        Kind::Raster | Kind::Svg => art::info(path, kind),
        Kind::Design | Kind::Video | Kind::Audio => {
            #[cfg(windows)]
            if let Ok(meta) = native::info(path, kind)
                && (meta.duration > 0.0 || kind == Kind::Design && meta.width > 0)
                && (kind == Kind::Audio || meta.width > 0 && meta.height > 0)
            {
                return Ok(meta);
            }
            ffmpeg::probe(path)
        }
        _ => Ok(Info::default()),
    }
}

fn preview(path: &Path, max: u32) -> Result<DynamicImage> {
    let kind = kind(path);
    match kind {
        Kind::Raster => art::raster(path),
        Kind::Svg => art::vector(path, max),
        Kind::Font => art::sample(path, max),
        Kind::Audio => {
            if let Ok(wave) = ffmpeg::wave(path, max) {
                return Ok(wave);
            }
            shell_thumbnail(path, max)
        }
        Kind::Video | Kind::Design => {
            shell_thumbnail(path, max).or_else(|_| ffmpeg::still(path, None, max))
        }
        Kind::Other
            if matches!(
                extension(path).as_str(),
                "pdf" | "ai" | "indd" | "sketch" | "eps" | "woff" | "woff2"
            ) =>
        {
            shell_thumbnail(path, max)
        }
        Kind::Other => anyhow::bail!("No preview for this format"),
    }
}

fn shell_thumbnail(path: &Path, max: u32) -> Result<DynamicImage> {
    #[cfg(windows)]
    {
        native::thumbnail(path, max)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, max);
        anyhow::bail!("No system thumbnail for this format");
    }
}

fn parent(path: &Path) -> Result<&Path> {
    let parent = path.parent().context("Missing output directory")?;
    let dir = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    fs::create_dir_all(dir)?;
    Ok(dir)
}

fn jpeg(image: &RgbImage, output: &Path, cache: bool) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(parent(output)?)?;
    JpegEncoder::new_with_quality(&mut temp, if cache { 87 } else { 96 }).encode_image(image)?;
    temp.flush()?;
    if cache {
        temp.persist(output)?;
    } else {
        temp.persist_noclobber(output)?;
    }
    Ok(())
}

/// Atomically replaces only the generated thumbnail. The original remains untouched.
pub fn thumbnail(path: &Path, output: &Path, max: u32) -> Result<String> {
    ensure!((1..=4096).contains(&max), "Invalid thumbnail size");
    ensure!(
        !output.exists() || fs::canonicalize(output)? != fs::canonicalize(path)?,
        "Identical paths"
    );
    let mut img = preview(path, max)?;
    if img.width().max(img.height()) > max {
        img = img.thumbnail(max, max);
    }
    let (rgb, color) = art::finish(img);
    jpeg(&rgb, output, true)?;
    Ok(color)
}

fn still(path: &Path, seconds: f64, max: u32) -> Result<DynamicImage> {
    ensure!(seconds.is_finite() && seconds >= 0.0, "Invalid frame time");
    #[cfg(windows)]
    if let Ok(image) = native::frame(path, seconds, max) {
        return Ok(image);
    }
    ffmpeg::still(path, Some(seconds), max)
}

/// Exports a JPEG without overwriting any existing file.
pub fn frame(path: &Path, seconds: f64, output: &Path) -> Result<()> {
    ensure!(!output.try_exists()?, "Destination already exists");
    jpeg(&still(path, seconds, 0)?.to_rgb8(), output, false)
}

/// Writes only complete exports. The extension selects the encoder and container.
pub fn clip(path: &Path, start: f64, end: f64, output: &Path) -> Result<()> {
    ensure!(
        start.is_finite() && end.is_finite() && start >= 0.0 && end > start,
        "Invalid in/out points"
    );
    ensure!(!output.try_exists()?, "Destination already exists");
    let ext = extension(output);
    ensure!(
        matches!(ext.as_str(), "mp4" | "wav"),
        "Expected .mp4 or .wav output"
    );
    let temp = tempfile::Builder::new()
        .suffix(&format!(".{ext}"))
        .tempfile_in(parent(output)?)?
        .into_temp_path();
    let audio = ext == "wav";
    let result = ffmpeg::clip(path, start, end, &temp, audio);
    #[cfg(windows)]
    let result = result.or_else(|err| {
        native::clip(path, start, end, &temp, audio)
            .with_context(|| format!("FFmpeg: {err}. Windows transcoder failed"))
    });
    result?;
    ensure!(fs::metadata(&temp)?.len() > 44, "Empty output");
    temp.persist_noclobber(output)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_preserves_proportions_color_and_sources() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let original = dir.path().join("透明素材.svg");
        let cache = dir.path().join("nested/preview.jpg");
        let data = r##"<svg width="300" height="150" xmlns="http://www.w3.org/2000/svg"><rect width="150" height="150" fill="#43a988"/></svg>"##;
        fs::write(&original, data)?;
        assert_eq!(info(&original)?.width, 300);
        assert_eq!(thumbnail(&original, &cache, 96)?, "#43a988");
        assert_eq!(image::image_dimensions(&cache)?, (96, 48));
        assert!(thumbnail(&original, &original, 32).is_err());
        assert_eq!(fs::read_to_string(original)?, data);
        Ok(())
    }

    pub(crate) fn test_film(movie: &Path) -> Result<()> {
        let mut command =
            std::process::Command::new(ffmpeg::tool("ffmpeg").context("test requires ffmpeg")?);
        let status = command
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=25",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=channel_layout=stereo:sample_rate=48000",
                "-t",
                "2",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
            ])
            .arg(movie)
            .status()?;
        ensure!(status.success(), "Test film generation failed");
        Ok(())
    }

    #[test]
    fn post_production_round_trip() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let movie = dir.path().join("测试 video.mp4");
        let photo = dir.path().join("still.jpg");
        let cut = dir.path().join("clip.mp4");
        let sound = dir.path().join("audio.wav");
        test_film(&movie)?;
        let meta = info(&movie)?;
        assert_eq!((meta.width, meta.height), (320, 180));
        assert!((meta.duration - 2.0).abs() < 0.05);
        thumbnail(&movie, &dir.path().join("movie.jpg"), 128)?;
        frame(&movie, 0.75, &photo)?;
        assert_eq!(image::image_dimensions(&photo)?, (320, 180));
        assert!(clip(&movie, 1.0, 0.5, &cut).is_err());
        clip(&movie, 0.25, 1.25, &cut)?;
        assert!((ffmpeg::probe(&cut)?.duration - 1.).abs() < 0.1);
        clip(&movie, 0.25, 1.25, &sound)?;
        assert!((ffmpeg::probe(&sound)?.duration - 1.).abs() < 0.05);
        thumbnail(&sound, &dir.path().join("wave.jpg"), 128)?;
        assert!(frame(&movie, 0.35, &photo).is_err());
        assert!(clip(&movie, 0., 0.5, &movie).is_err());
        #[cfg(windows)]
        {
            let one = native::frame(&movie, 0.3, 160).context("Windows frame")?;
            assert_eq!((one.width(), one.height()), (160, 90));
            for (file, audio) in [("sys.mp4", false), ("sys.wav", true)] {
                let out = dir.path().join(file);
                fs::File::create(&out)?;
                native::clip(&movie, 0.25, 1.25, &out, audio)
                    .with_context(|| format!("Windows {file}"))?;
                let seconds = ffmpeg::probe(&out)?.duration;
                assert!((seconds - 1.).abs() < 0.1, "{file} = {seconds}s");
            }
            #[cfg(feature = "desktop")]
            {
                let mut frames = 0;
                let (_request, commands) = std::sync::mpsc::channel();
                let settings = player::Settings {
                    start: 0.15,
                    end: 1.25,
                    looping: false,
                    muted: false,
                    resolution: 768,
                };
                native::play(
                    &movie,
                    settings,
                    &commands,
                    |player::Sample { frame, .. }| {
                        if frame.is_some_and(|f| f.pixels.iter().any(|p| p.r() > 120)) {
                            frames += 1;
                        }
                        true
                    },
                )
                .context("Windows player")?;
                assert!(frames > 1, "Expected usable decoded playback frames");
            }
        }
        Ok(())
    }

    #[cfg(all(windows, feature = "desktop"))]
    #[test]
    fn hover_plays_seeks_loops_and_releases_on_leave() -> Result<()> {
        use std::time::{Duration, Instant};
        let dir = tempfile::tempdir()?;
        let movie = dir.path().join("video.mp4");
        let audio = dir.path().join("audio.wav");
        test_film(&movie)?;
        clip(&movie, 0., 1.8, &audio)?;
        let context = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(360., 355.),
            )),
            focused: true,
            ..Default::default()
        };
        let mut hover = HoverPlayer::default();
        let mut tick = |path: &Path, seek: Option<f64>, muted: bool| {
            let mut result = (false, 0.);
            let _ = context.run(input(), |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let (frame, time) = hover.update(ui, path, 0., seek, muted);
                        assert!(hover.error().is_none(), "{:?}", hover.error());
                        result = (frame.is_some(), time);
                    });
            });
            result
        };
        let wait = |condition: &mut dyn FnMut() -> bool| {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(6) {
                if condition() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            false
        };
        assert!(wait(&mut || {
            let (frame, time) = tick(&movie, None, true);
            frame && time > 0.12
        }));
        for t in [0.5, 1.65, 0.1, 1.3] {
            tick(&movie, Some(t), true);
        }
        assert!(
            wait(&mut || tick(&movie, None, false).1 > 1.4),
            "Did not resume after scrub"
        );
        assert!(
            wait(&mut || tick(&movie, None, false).1 < 0.4),
            "Did not loop"
        );
        tick(&movie, Some(1.1), true);
        assert!(wait(&mut || tick(&movie, None, true).1 > 1.15));
        tick(&movie, Some(0.15), true);
        assert!(
            wait(&mut || (0.2..0.7).contains(&tick(&movie, None, true).1)),
            "Did not seek backwards"
        );
        assert!(wait(&mut || {
            let (frame, time) = tick(&audio, None, false);
            !frame && time > 0.15
        }));
        hover.stop();
        assert_eq!(hover.duration(), 0.0);
        let mut timeline = Timeline::default();
        timeline.open();
        let _ = context.run(input(), |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    timeline.show(ui, &movie, 2., true);
                    assert!(
                        ui.min_rect().width() <= 360. && ui.min_rect().height() <= 355.,
                        "{:?}",
                        ui.min_rect()
                    );
                });
        });
        timeline.stop();
        assert!(!native::waveform(&audio, 1.8)?.is_empty());
        Ok(())
    }
}
