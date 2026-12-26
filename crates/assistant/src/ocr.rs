use std::{
    path::Path,
    sync::{Once, OnceLock},
};
use windows::{
    Globalization::Language,
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
        ExifOrientationMode, SoftwareBitmap,
    },
    Media::Ocr::OcrEngine,
    Storage::StorageFile,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{HSTRING, Result},
};

// A dedicated worker owns each OCR session and its apartment.
struct Apartment;
impl Apartment {
    fn new() -> Result<Self> {
        // SAFETY: both the capability probe and batch run on newly created worker threads.
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: each successful initialization is balanced after its WinRT objects drop.
        unsafe {
            RoUninitialize();
        }
    }
}

fn probe() -> Result<Vec<String>> {
    let _apartment = Apartment::new()?;
    let mut tags = Vec::new();
    let sample = SoftwareBitmap::Create(BitmapPixelFormat::Bgra8, 64, 64)?;
    for language in OcrEngine::AvailableRecognizerLanguages()? {
        let usable = OcrEngine::TryCreateFromLanguage(&language)
            .and_then(|engine| engine.RecognizeAsync(&sample))
            .and_then(|job| job.join());
        if usable.is_ok() {
            tags.push(language.LanguageTag()?.to_string());
        }
    }
    Ok(tags)
}

// Windows only guarantees this API to packaged apps. Probe actual recognition before offering it.
pub(super) fn languages() -> Option<&'static [String]> {
    static START: Once = Once::new();
    static AVAILABLE: OnceLock<Vec<String>> = OnceLock::new();
    START.call_once(|| {
        if std::thread::Builder::new()
            .name("ocr-probe".into())
            .spawn(|| {
                AVAILABLE.get_or_init(|| probe().unwrap_or_default());
            })
            .is_err()
        {
            AVAILABLE.get_or_init(Vec::new);
        }
    });
    AVAILABLE.get().map(Vec::as_slice)
}

pub(super) struct Reader {
    engine: OcrEngine,
    max: u32,
    _apartment: Apartment,
}

impl Reader {
    pub fn new(tag: &str) -> Result<Self> {
        let apartment = Apartment::new()?;
        let lang = Language::CreateLanguage(&HSTRING::from(tag))?;
        Ok(Self {
            engine: OcrEngine::TryCreateFromLanguage(&lang)?,
            max: OcrEngine::MaxImageDimension()?,
            _apartment: apartment,
        })
    }

    pub fn read(&self, path: &Path) -> Result<String> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
        let stream = file.OpenReadAsync()?.join()?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let (w, h) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
        let transform = BitmapTransform::new()?;
        if w.max(h) > self.max {
            let scale = |n: u32| ((n as u64 * self.max as u64 / w.max(h) as u64) as u32).max(1);
            transform.SetScaledWidth(scale(w))?;
            transform.SetScaledHeight(scale(h))?;
        }
        let bitmap = decoder
            .GetSoftwareBitmapTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Ignore,
                &transform,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?;
        let result = self.engine.RecognizeAsync(&bitmap)?.join()?;
        let mut lines = Vec::new();
        for line in result.Lines()? {
            let text = line.Text()?.to_string();
            let mut prev = None;
            let mut compact = String::new();
            let mut chars = text.chars().peekable();
            while let Some(c) = chars.next() {
                // Some Chinese language packs separate every Han character with a space.
                let han = |c: char| matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}');
                if c == ' ' && prev.is_some_and(han) && chars.peek().copied().is_some_and(han) {
                    continue;
                }
                compact.push(c);
                prev = Some(c);
            }
            if !compact.trim().is_empty() {
                lines.push(compact.trim().to_owned());
            }
        }
        Ok(lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catalog::Catalog;

    #[test]
    fn recognizes_synthetic_text_without_package_identity() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let assets = root.path().join("assets");
        std::fs::create_dir(&assets)?;
        let source = assets.join("test.svg");
        std::fs::write(
            &source,
            r#"<svg width="720" height="160" xmlns="http://www.w3.org/2000/svg"><rect width="720" height="160" fill="white"/><text x="32" y="100" font-family="Arial" font-size="74" fill="black">EAGLE 2026</text></svg>"#,
        )?;
        let catalog = Catalog::open(&root.path().join("db"))?;
        let library = catalog.add_library("OCR", &assets)?;
        catalog.import(library.id, &[source], false, |_| true)?;
        let item = catalog.query(&Default::default())?.items.pop().unwrap();
        let jpeg = catalog.thumbnail(item.id)?;
        let tags = probe()?;
        println!("Available Windows OCR languages: {tags:?}");
        let en = tags
            .iter()
            .find(|x| x.starts_with("en"))
            .expect("Windows English OCR language pack");
        let reader = Reader::new(en)?;
        let text = reader.read(&jpeg)?;
        println!("Synthetic OCR: {text}");
        assert_eq!(text.trim(), "EAGLE 2026");
        Ok(())
    }
}
