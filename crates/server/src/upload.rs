use super::*;
use axum::{body::Body, extract::Query};
use http_body_util::BodyExt;
use tokio::io::AsyncWriteExt;

const MAX_FILE: u64 = 2 * 1024 * 1024 * 1024;
const TOO_LARGE: ApiError = ApiError(StatusCode::PAYLOAD_TOO_LARGE, "Limit 2 GiB per file");
const UNSUPPORTED: ApiError = ApiError(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Unsupported file type");

#[derive(Deserialize)]
pub(super) struct Target {
    library_id: i64,
    name: String,
}

fn extension(name: &str) -> ApiResult<String> {
    if name.len() > 240
        || name.starts_with(['.', ' '])
        || name.ends_with(['.', ' '])
        || name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        || name.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return Err(INVALID);
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.chars().count() == 4)
    {
        return Err(INVALID);
    }
    let ext = name
        .rsplit_once('.')
        .ok_or(UNSUPPORTED)?
        .1
        .to_ascii_lowercase();
    if matches!(
        ext.as_str(),
        "jpg"
            | "jpeg"
            | "png"
            | "gif"
            | "webp"
            | "bmp"
            | "avif"
            | "mp4"
            | "m4v"
            | "mov"
            | "webm"
            | "mkv"
            | "mp3"
            | "wav"
            | "ogg"
            | "oga"
            | "ogv"
            | "opus"
            | "flac"
            | "m4a"
    ) {
        return Ok(ext);
    }
    Err(UNSUPPORTED)
}

fn signature(ext: &str, data: &[u8]) -> bool {
    match ext {
        "png" => data.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => data.starts_with(b"\xff\xd8\xff"),
        "gif" => data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a"),
        "bmp" => data.starts_with(b"BM"),
        "webp" => data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP"),
        "wav" => data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WAVE"),
        "avif" | "mp4" | "m4v" | "mov" | "m4a" => data.get(4..8) == Some(b"ftyp"),
        "webm" | "mkv" => data.starts_with(b"\x1a\x45\xdf\xa3"),
        "ogg" | "oga" | "ogv" | "opus" => data.starts_with(b"OggS"),
        "mp3" => {
            data.starts_with(b"ID3")
                || (data.len() >= 2 && data[0] == 255 && data[1] & 0xe0 == 0xe0)
        }
        "flac" => data.starts_with(b"fLaC"),
        _ => false,
    }
}

pub(super) async fn receive(
    Extension(client): Extension<Client>,
    Query(target): Query<Target>,
    headers: HeaderMap,
    mut body: Body,
) -> ApiResult<Json<Value>> {
    let id = target.library_id;
    if !client.can_upload() || !client.grant().allows(id) {
        return Err(FORBIDDEN);
    }
    // Browser uploads use POST. Same-origin checks also cover non-JSON form submissions.
    if headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .is_some_and(|n| n > MAX_FILE)
    {
        return Err(TOO_LARGE);
    }
    let ext = extension(&target.name)?;
    let permit = client
        .shared
        .uploads
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError(StatusCode::TOO_MANY_REQUESTS, "Upload slots busy"))?;
    let temp = client
        .clone()
        .work(move |c| {
            if !c
                .shared
                .catalog
                .libraries()
                .map_err(|_| INTERNAL)?
                .iter()
                .any(|lib| lib.id == id)
            {
                return Err(MISSING);
            }
            tempfile::Builder::new()
                .prefix("xg-asset-manager-incoming-")
                .tempdir()
                .map_err(|_| INTERNAL)
        })
        .await?;
    let path = temp.path().join(&target.name);
    let mut file = tokio::fs::File::create_new(&path)
        .await
        .map_err(|_| INTERNAL)?;
    let mut total = 0u64;
    let mut prefix = Vec::with_capacity(16);
    while let Some(frame) = body.frame().await {
        let Ok(data) = frame.map_err(|_| INVALID)?.into_data() else {
            continue;
        };
        total += data.len() as u64;
        if total > MAX_FILE {
            return Err(TOO_LARGE);
        }
        if prefix.len() < 16 {
            prefix.extend_from_slice(&data[..data.len().min(16 - prefix.len())]);
            if prefix.len() == 16 && !signature(&ext, &prefix) {
                return Err(UNSUPPORTED);
            }
        }
        file.write_all(&data).await.map_err(|_| INTERNAL)?;
    }
    if prefix.len() < 16 {
        return Err(UNSUPPORTED);
    }
    file.flush().await.map_err(|_| INTERNAL)?;
    drop(file);
    client
        .work(move |c| {
            let (_temp, _permit) = (temp, permit);
            let result = c
                .shared
                .catalog
                .import(id, &[path], true, |_| true)
                .map_err(|_| INTERNAL)?;
            if result.failed > 0 {
                return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "Import failed"));
            }
            c.record("upload", &[]);
            Ok(Json(
                json!({"revision": c.shared.catalog.revision(), "imported": result.done > 0}),
            ))
        })
        .await
}
