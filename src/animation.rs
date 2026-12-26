use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use image::{AnimationDecoder, ImageDecoder, RgbaImage, codecs::gif::GifDecoder, imageops};
use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    sync::{
        Arc, Weak,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

type Frames = Vec<(u64, Arc<ColorImage>)>;

// Dropping the owning tab or moving to the next asset cancels pending work.
fn decode(path: &Path, owner: Weak<()>) -> Option<Frames> {
    let file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > 48 * 1024 * 1024 {
        return None;
    }
    let mut decoder = GifDecoder::new(BufReader::new(file)).ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(48 * 1024 * 1024);
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    decoder.set_limits(limits).ok()?;
    let (w, h) = decoder.dimensions();
    let pixels = u64::from(w) * u64::from(h);
    if pixels == 0 || pixels > 4_194_304 {
        return None;
    }

    // image composites each frame against the GIF disposal canvas. Keep complete
    // frames for instant bidirectional scrubbing, shrinking the cache as it grows.
    let mut raw: Vec<(u64, RgbaImage)> = Vec::new();
    let (mut width, mut height) = (w, h);
    let mut end = 0;
    for frame in decoder.into_frames() {
        let count = raw.len() as u64 + 1;
        if owner.strong_count() == 0 || count > 1200 || count * pixels > 240_000_000 {
            return None;
        }
        let frame = frame.ok()?;
        let (ms, denominator) = frame.delay().numer_denom_ms();
        let delay = u64::from(ms.checked_div(denominator)?);
        end += if delay < 20 { 100 } else { delay };
        while count * u64::from(width) * u64::from(height) * 4 > 48 * 1024 * 1024 {
            width = width.div_ceil(2);
            height = height.div_ceil(2);
            for (_, image) in &mut raw {
                if owner.strong_count() == 0 {
                    return None;
                }
                *image = imageops::thumbnail(image, width, height);
            }
        }
        let image = if (width, height) == (w, h) {
            frame.into_buffer()
        } else {
            imageops::thumbnail(frame.buffer(), width, height)
        };
        raw.push((end, image));
    }
    if raw.len() < 2 {
        return None;
    }
    let mut frames = Vec::with_capacity(raw.len());
    for (end, image) in raw {
        if owner.strong_count() == 0 {
            return None;
        }
        let image = ColorImage::from_rgba_unmultiplied([width as _, height as _], &image);
        frames.push((end, Arc::new(image)));
    }
    Some(frames)
}

#[derive(Default)]
pub struct Motion {
    path: PathBuf,
    owner: Arc<()>,
    start: Option<Instant>,
    pending: Option<Receiver<Option<Frames>>>,
    frames: Frames,
    texture: Option<TextureHandle>,
    displayed: Option<usize>,
    last_fraction: Option<f32>,
    offset: u64,
}

impl Motion {
    pub fn stop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            *self = Self::default();
        }
    }

    pub fn update(
        &mut self,
        ui: &egui::Ui,
        path: &Path,
        fraction: Option<f32>,
    ) -> (Option<TextureHandle>, f32) {
        let now = Instant::now();
        if path != self.path {
            self.stop();
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("gif"))
            {
                return (None, 0.);
            }
            self.path = path.to_owned();
            // Avoid starting a decoder for every cell on the way across a grid.
            self.start = Some(now + Duration::from_millis(70));
        }
        let fraction = fraction.filter(|f| f.is_finite()).map(|f| f.clamp(0., 1.));
        let moved = fraction != self.last_fraction;
        self.last_fraction = fraction;
        if self.frames.is_empty() && self.pending.is_none() {
            let Some(at) = self.start else {
                return (None, 0.);
            };
            if at > now {
                ui.ctx().request_repaint_after(at - now);
                return (None, 0.);
            }
            self.start = None;
            let source = self.path.clone();
            let owner = Arc::downgrade(&self.owner);
            let (tx, rx) = mpsc::sync_channel(1);
            let ctx = ui.ctx().clone();
            let viewport = ctx.viewport_id();
            if std::thread::Builder::new()
                .name("gif-preview".into())
                .spawn(move || {
                    if tx.send(decode(&source, owner)).is_ok() {
                        ctx.request_repaint_of(viewport);
                    }
                })
                .is_err()
            {
                return (None, 0.);
            }
            self.pending = Some(rx);
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Some(frames)) => {
                    self.frames = frames;
                    self.start = Some(now);
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => return (None, 0.),
                _ => {
                    self.pending = None;
                    return (None, 0.);
                }
            }
        }
        let Some(&(total, _)) = self.frames.last() else {
            return (None, 0.);
        };
        if moved && let Some(f) = fraction {
            self.offset = (f64::from(f) * (total - 1) as f64).round() as u64;
            self.start = Some(now);
        }
        let elapsed = now
            .saturating_duration_since(self.start.unwrap_or(now))
            .as_millis() as u64;
        let cursor = (elapsed + self.offset) % total;
        let index = self.frames.partition_point(|(end, _)| *end <= cursor);
        let (end, image) = &self.frames[index];
        if self.displayed != Some(index) {
            if let Some(texture) = &mut self.texture {
                texture.set(image.clone(), TextureOptions::LINEAR);
            } else {
                self.texture = Some(ui.ctx().load_texture(
                    "gif-preview",
                    image.clone(),
                    TextureOptions::LINEAR,
                ));
            }
            self.displayed = Some(index);
        }
        ui.ctx()
            .request_repaint_after(Duration::from_millis(*end - cursor));
        (self.texture.clone(), cursor as f32 / total as f32)
    }
}
