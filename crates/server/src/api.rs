use super::*;
use axum::extract::Path as Route;
use catalog::{Asset, Patch, Query};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use tower_http::services::ServeFile;

#[derive(Deserialize)]
pub(super) struct Changes {
    ids: Vec<i64>,
    patch: Patch,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Scope {
    libraries: Vec<i64>,
}

fn web_url(text: &str) -> bool {
    text.starts_with("https://") || text.starts_with("http://")
}

// Explicit wire representation. Never serialize the catalog's filesystem or hash fields.
fn public(a: &Asset) -> Value {
    json!({
        "id":a.id, "library_id":a.library_id, "name":a.name,
        "kind":a.kind, "ext":a.ext, "size":a.size, "modified":a.modified,
        "added":a.added, "width":a.width, "height":a.height, "duration":a.duration,
        "color":a.color, "tags":a.tags, "rating":a.rating, "note":a.note,
        "favorite":a.favorite, "trashed":a.trashed, "folder":a.folder,
        "url":if web_url(&a.url) {a.url.as_str()} else {""}, "revision":a.revision
    })
}

impl Client {
    pub(super) fn describe(&self) -> ApiResult<Value> {
        let libraries: Vec<_> = self
            .shared
            .catalog
            .libraries()
            .map_err(|_| INTERNAL)?
            .into_iter()
            .filter(|lib| self.grant().allows(lib.id))
            .map(|lib| json!({"id":lib.id,"name":lib.name}))
            .collect();
        Ok(
            json!({"libraries":libraries, "role":self.grant().role, "upload":self.can_upload(),
                  "revision":self.shared.catalog.revision()}),
        )
    }

    fn asset(&self, id: i64) -> ApiResult<Asset> {
        let a = self.shared.catalog.get(id).map_err(|_| MISSING)?;
        if !self.grant().allows(a.library_id) {
            return Err(MISSING);
        }
        Ok(a)
    }

    pub(super) fn metadata(&self, id: i64) -> ApiResult<Value> {
        Ok(public(&self.asset(id)?))
    }

    pub(super) fn lookup(&self, mut q: Query) -> ApiResult<Value> {
        self.grant().scope(&mut q.libraries)?;
        if q.libraries.len() > 1000
            || q.text.chars().count() > 512
            || q.min_rating > 5
            || q.offset > i32::MAX as usize
            || q.limit > 500
            || [&q.tag, &q.folder, &q.ext, &q.kind, &q.color, &q.sort]
                .iter()
                .any(|v| v.len() > 4096)
        {
            return Err(INVALID);
        }
        let page = self.shared.catalog.query(&q).map_err(|_| INVALID)?;
        let items: Vec<_> = page.items.iter().map(public).collect();
        Ok(json!({"items":items, "total":page.total}))
    }

    pub(super) fn counts(&self, mut scope: Scope) -> ApiResult<Value> {
        self.grant().scope(&mut scope.libraries)?;
        if scope.libraries.len() > 1000 {
            return Err(INVALID);
        }
        let result = self
            .shared
            .catalog
            .facets(&scope.libraries)
            .map_err(|_| INVALID)?;
        Ok(json!(result))
    }

    pub(super) fn apply(&self, changes: Changes) -> ApiResult<Value> {
        let Changes { ids, patch: p } = changes;
        if !self.grant().can_edit() {
            return Err(FORBIDDEN);
        }
        if ids.is_empty()
            || ids.len() > 200
            || (p.name.is_none()
                && p.tags.is_none()
                && p.add_tags.is_empty()
                && p.remove_tags.is_empty()
                && p.rating.is_none()
                && p.favorite.is_none()
                && p.note.is_none()
                && p.trashed.is_none()
                && p.folder.is_none()
                && p.url.is_none())
            || p.rating.is_some_and(|n| n > 5)
            || p.name.as_deref().is_some_and(|s| {
                s.trim().is_empty() || s.contains(['/', '\\']) || s.chars().count() > 255
            })
            || p.note
                .as_deref()
                .is_some_and(|s| s.chars().count() > 16_384)
            || p.folder.as_deref().is_some_and(|s| s.chars().count() > 512)
            || p.url
                .as_deref()
                .is_some_and(|s| !s.is_empty() && (!web_url(s) || s.chars().count() > 2048))
        {
            return Err(INVALID);
        }
        for tags in [
            p.tags.as_deref().unwrap_or_default(),
            &p.add_tags,
            &p.remove_tags,
        ] {
            if tags.len() > 100 || tags.iter().any(|s| s.chars().count() > 96) {
                return Err(INVALID);
            }
        }
        // All IDs must be in scope *before* the shared transactional update.
        for &id in &ids {
            self.asset(id)?;
        }
        if self.shared.catalog.patch(&ids, &p).is_err() {
            if let Some(expected) = p.expected_revision {
                for &id in &ids {
                    if self.asset(id)?.revision != expected {
                        return Err(ApiError(StatusCode::CONFLICT, "Revision conflict"));
                    }
                }
            }
            return Err(INVALID);
        }
        self.record("edit", &ids);
        Ok(json!({"revision": self.shared.catalog.revision()}))
    }

    fn source(&self, id: i64, thumbnail: bool) -> ApiResult<PathBuf> {
        let a = self.asset(id)?;
        // A library can reference an explicitly imported external file or a managed copy.
        // Reject redirects even when an ancestor directory was replaced after scanning.
        let canonical = dunce::canonicalize(&a.path).map_err(|_| MISSING)?;
        let meta = canonical.metadata().map_err(|_| MISSING)?;
        let modified = meta
            .modified()
            .map_err(|_| MISSING)?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if canonical != a.path || !meta.is_file() || meta.len() != a.size || modified != a.modified
        {
            return Err(MISSING);
        }
        if thumbnail {
            let path = self.shared.catalog.thumbnail(id).map_err(|_| MISSING)?;
            if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
                return Err(MISSING);
            }
            return Ok(path);
        }
        Ok(canonical)
    }

    pub(super) async fn preview(self, id: i64) -> ApiResult<PathBuf> {
        let permit = self
            .shared
            .thumbnails
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| INTERNAL)?;
        self.work(move |c| {
            let _guard = permit;
            c.source(id, true)
        })
        .await
    }
}

pub(super) async fn session(Extension(client): Extension<Client>) -> ApiResult<Json<Value>> {
    client.work(Client::describe).await.map(Json)
}

pub(super) async fn revision(Extension(client): Extension<Client>) -> Json<Value> {
    Json(json!({"revision":client.shared.catalog.revision()}))
}

pub(super) async fn detail(
    Extension(client): Extension<Client>,
    Route(id): Route<i64>,
) -> ApiResult<Json<Value>> {
    client.work(move |c| c.metadata(id)).await.map(Json)
}

pub(super) async fn search(
    Extension(client): Extension<Client>,
    Json(q): Json<Query>,
) -> ApiResult<Json<Value>> {
    client.work(move |c| c.lookup(q)).await.map(Json)
}

pub(super) async fn facets(
    Extension(client): Extension<Client>,
    Json(scope): Json<Scope>,
) -> ApiResult<Json<Value>> {
    client.work(move |c| c.counts(scope)).await.map(Json)
}

pub(super) async fn edit(
    Extension(client): Extension<Client>,
    Json(changes): Json<Changes>,
) -> ApiResult<Json<Value>> {
    client.work(move |c| c.apply(changes)).await.map(Json)
}

fn inline_type(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "ogg" | "opus" | "oga" => "audio/ogg",
        "flac" => "audio/flac",
        "aac" => "audio/aac",
        _ => return None,
    })
}

pub(super) async fn media(
    Extension(client): Extension<Client>,
    Route((id, mode)): Route<(i64, String)>,
    req: Request,
) -> ApiResult<Response> {
    let path = match mode.as_str() {
        "thumb" => client.clone().preview(id).await?,
        "file" | "download" => client.clone().work(move |c| c.source(id, false)).await?,
        _ => return Err(MISSING),
    };
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let kind = match mode.as_str() {
        "thumb" => Some("image/jpeg"),
        "file" => inline_type(&ext),
        _ => None,
    };
    let mut response = ServeFile::new(&path)
        .try_call(req)
        .await
        .map_err(|_| MISSING)?
        .into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox; frame-ancestors 'none'"),
    );
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(kind.unwrap_or("application/octet-stream")),
    );
    if kind.is_none() {
        let name = path.file_name().and_then(|v| v.to_str()).unwrap_or("asset");
        let encoded = utf8_percent_encode(name, NON_ALPHANUMERIC);
        let value = format!("attachment; filename*=UTF-8''{encoded}");
        headers.insert(
            header::CONTENT_DISPOSITION,
            value.parse().map_err(|_| INTERNAL)?,
        );
    }
    if mode != "thumb" && response.status().is_success() {
        client.record(&mode, &[id]);
    }
    Ok(response)
}
