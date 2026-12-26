use super::{AiConfig, Suggestion, make_client, request, rules, tr};
use anyhow::{Result, ensure};
use catalog::{Asset, Catalog, Patch};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, sync_channel},
    },
    thread,
};

#[derive(Default)]
pub(super) struct Row {
    pub id: i64,
    pub name: String,
    pub revision: i64,
    pub suggestion: Suggestion,
    pub skipped: Option<String>,
    pub error: Option<String>,
    pub selected: bool,
    pub applied: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Fields {
    pub tags: bool,
    pub notes: bool,
    pub folders: bool,
}

impl Row {
    fn review(asset: Asset, mut suggestion: Suggestion) -> Self {
        suggestion.tags.retain(|t| {
            !asset
                .tags
                .iter()
                .any(|existing| existing.to_lowercase() == t.to_lowercase())
        });
        suggestion
            .tags
            .truncate(256usize.saturating_sub(asset.tags.len()));
        if !asset.note.is_empty() {
            suggestion.note.clear();
        }
        if !asset.folder.is_empty() {
            suggestion.folder.clear();
        }
        Row {
            id: asset.id,
            name: asset.name,
            revision: asset.revision,
            suggestion,
            ..Row::default()
        }
    }

    pub fn ready(&self, fields: Fields) -> bool {
        self.error.is_none()
            && !self.applied
            && ((fields.tags && !self.suggestion.tags.is_empty())
                || (fields.notes && !self.suggestion.note.is_empty())
                || (fields.folders && !self.suggestion.folder.is_empty()))
    }

    pub fn patch(&self, fields: Fields) -> Patch {
        let s = &self.suggestion;
        Patch {
            expected_revision: Some(self.revision),
            add_tags: if fields.tags {
                s.tags.clone()
            } else {
                Vec::new()
            },
            note: (fields.notes && !s.note.is_empty()).then(|| s.note.clone()),
            folder: (fields.folders && !s.folder.is_empty()).then(|| s.folder.clone()),
            ..Patch::default()
        }
    }
}

pub(super) struct Analysis {
    pub ids: Vec<i64>,
    pub config: Option<AiConfig>,
    pub vision: bool,
    #[cfg(windows)]
    pub ocr: Option<String>,
}

impl Analysis {
    fn one(
        &self,
        catalog: &Catalog,
        client: Option<&reqwest::blocking::Client>,
        #[cfg(windows)] reader: Option<&crate::ocr::Reader>,
        id: i64,
        cancel: &AtomicBool,
        en: bool,
    ) -> Row {
        let mut name = format!("#{id}");
        let result = (|| -> Result<Row> {
            let asset = catalog.get(id).map_err(|_| {
                anyhow::anyhow!(
                    "{}",
                    tr(
                        en,
                        "素材不可用，请重新选择。",
                        "Asset unavailable. Select again."
                    )
                )
            })?;
            name.clone_from(&asset.name);
            ensure!(
                !asset.trashed,
                "{}",
                tr(
                    en,
                    "请先从回收站恢复素材。",
                    "Restore this asset from Trash first."
                )
            );
            #[cfg(windows)]
            if let Some(reader) = reader {
                let skip = |reason: &str| Row {
                    id,
                    name: asset.name.clone(),
                    skipped: Some(reason.to_owned()),
                    ..Row::default()
                };
                if asset.kind != "image" {
                    return Ok(skip(tr(en, "已跳过非图片素材", "Skipped non-image asset")));
                }
                if !asset.note.is_empty() {
                    return Ok(skip(tr(en, "已保留原备注", "Existing note kept")));
                }
                let note = reader.read(&asset.path).map_err(|_| {
                    anyhow::anyhow!(
                        "{}",
                        tr(
                            en,
                            "无法识别。请检查原图及 Windows 图像解码支持。",
                            "Cannot read image. Check the original file and Windows image codecs."
                        )
                    )
                })?;
                if note.is_empty() {
                    return Ok(skip(tr(en, "未识别到文字", "No text detected")));
                }
                ensure!(
                    note.chars().count() <= 65_536,
                    "{}",
                    tr(
                        en,
                        "识别结果超过备注长度限制。",
                        "Text exceeds the note length limit."
                    )
                );
                return Ok(Row::review(
                    asset,
                    Suggestion {
                        note,
                        ..Default::default()
                    },
                ));
            }
            let suggestion = if let (Some(config), Some(client)) = (&self.config, client) {
                let path = if self.vision && matches!(asset.kind.as_str(), "image" | "video") {
                    Some(catalog.thumbnail(id).map_err(|_| {
                        anyhow::anyhow!(
                            "{}",
                            tr(
                                en,
                                "缩略图生成失败，请关闭视觉分析重试。",
                                "Thumbnail failed. Retry without vision."
                            )
                        )
                    })?)
                } else {
                    None
                };
                ensure!(
                    !cancel.load(Ordering::Acquire),
                    "{}",
                    tr(en, "已取消", "Cancelled")
                );
                request(client, config, &asset, path.as_deref(), en)?
            } else {
                rules(&asset, en)
            };
            Ok(Row::review(asset, suggestion))
        })();
        result.unwrap_or_else(|err| Row {
            id,
            name,
            error: Some(err.to_string()),
            ..Row::default()
        })
    }
}

enum Update {
    Suggested(Row),
    Applied(usize, Option<String>),
    Finished(Option<String>),
}

pub(super) struct Job {
    receiver: Receiver<Update>,
    stop: Arc<AtomicBool>,
    pub applying: bool,
    pub total: usize,
    pub done: usize,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Job {
    fn run(
        applying: bool,
        total: usize,
        task: impl FnOnce(&AtomicBool, &dyn Fn(Update) -> bool) -> Result<()> + Send + 'static,
    ) -> std::io::Result<Self> {
        let (send, receiver) = sync_channel(128);
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        thread::Builder::new()
            .name("asset-assistant".into())
            .spawn(move || {
                let result = task(&cancel, &|event| send.send(event).is_ok());
                // A disconnected receiver means the panel was destroyed.
                let _ = send.send(Update::Finished(result.err().map(|e| e.to_string())));
            })?;
        Ok(Self {
            receiver,
            stop,
            applying,
            total,
            done: 0,
        })
    }

    pub fn analyze(catalog: Catalog, args: Analysis, en: bool) -> std::io::Result<Self> {
        Self::run(false, args.ids.len(), move |cancel, send| {
            #[cfg(windows)]
            let reader = args
                .ocr
                .as_deref()
                .map(crate::ocr::Reader::new)
                .transpose()
                .map_err(|_| {
                    anyhow::anyhow!(
                        "{}",
                        tr(
                            en,
                            "本机 OCR 不可用，请检查 Windows 识别语言包后重启。",
                            "Local OCR unavailable. Check Windows OCR language packs and restart."
                        )
                    )
                })?;
            let client = args.config.as_ref().map(|_| make_client(en)).transpose()?;
            for &id in &args.ids {
                if cancel.load(Ordering::Acquire) {
                    break;
                }
                let row = args.one(
                    &catalog,
                    client.as_ref(),
                    #[cfg(windows)]
                    reader.as_ref(),
                    id,
                    cancel,
                    en,
                );
                if !send(Update::Suggested(row)) {
                    break;
                }
            }
            Ok(())
        })
    }

    pub fn apply(
        catalog: Catalog,
        changes: Vec<(usize, i64, Patch)>,
        en: bool,
    ) -> std::io::Result<Self> {
        Self::run(true, changes.len(), move |cancel, send| {
            for (index, id, patch) in changes {
                if cancel.load(Ordering::Acquire) {
                    break;
                }
                let error = catalog.patch(&[id], &patch).err().map(|_| {
                    tr(
                        en,
                        "未写入。素材可能已更改，请重新生成建议。",
                        "Not saved. The asset may have changed. Regenerate suggestions.",
                    )
                    .to_owned()
                });
                if !send(Update::Applied(index, error)) {
                    break;
                }
            }
            Ok(())
        })
    }

    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn cancelling(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    pub fn poll(&mut self, rows: &mut Vec<Row>, en: bool) -> Option<Result<()>> {
        for _ in 0..256 {
            match self.receiver.try_recv() {
                Ok(Update::Suggested(row)) => rows.push(row),
                Ok(Update::Applied(index, err)) => {
                    let row = &mut rows[index];
                    row.applied = err.is_none();
                    row.selected = false;
                    row.error = err;
                }
                Ok(Update::Finished(err)) => {
                    return Some(match err {
                        Some(message) => Err(anyhow::anyhow!(message)),
                        None => Ok(()),
                    });
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    return Some(Err(anyhow::anyhow!(
                        "{}",
                        tr(
                            en,
                            "整理任务中断，请重新生成。",
                            "Task interrupted. Regenerate suggestions."
                        )
                    )));
                }
            }
            self.done += 1;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn finish(mut job: Job, rows: &mut Vec<Row>) -> Result<()> {
        let start = Instant::now();
        loop {
            if let Some(result) = job.poll(rows, true) {
                return result;
            }
            ensure!(start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[cfg(windows)]
    #[test]
    fn ocr_chinese_text_becomes_searchable_only_after_review() -> Result<()> {
        let root = tempfile::tempdir()?;
        let assets = root.path().join("assets");
        std::fs::create_dir(&assets)?;
        let source = assets.join("test.svg");
        std::fs::write(
            &source,
            r#"<svg width="740" height="200" xmlns="http://www.w3.org/2000/svg"><rect width="740" height="200" fill="white"/><text x="72" y="146" font-family="Microsoft YaHei" font-size="126" fill="black">素材管理</text></svg>"#,
        )?;
        let db = Catalog::open(&root.path().join("db"))?;
        let lib = db.add_library("test", &assets)?;
        db.import(lib.id, &[source], false, |_| true)?;
        let origin = db.query(&Default::default())?.items.pop().unwrap();
        let path = assets.join("test.jpg");
        std::fs::copy(db.thumbnail(origin.id)?, &path)?;
        db.import(lib.id, &[path], false, |_| true)?;
        let id = db
            .query(&catalog::Query {
                ext: "jpg".into(),
                ..Default::default()
            })?
            .items[0]
            .id;
        let query = catalog::Query {
            text: "素材管理".into(),
            ..Default::default()
        };
        let analyze = || {
            Job::analyze(
                db.clone(),
                Analysis {
                    ids: vec![id],
                    config: None,
                    vision: false,
                    ocr: Some("zh-Hans-CN".into()),
                },
                false,
            )
        };
        let mut rows = Vec::new();
        finish(analyze()?, &mut rows)?;
        let fields = Fields {
            notes: true,
            tags: false,
            folders: false,
        };
        assert_eq!(db.query(&query)?.total, 0);
        assert!(rows[0].ready(fields));
        assert!(!rows[0].selected);
        assert_eq!(rows[0].suggestion.note, "素材管理");
        println!("Synthetic OCR: {}", rows[0].suggestion.note);
        let change = rows[0].patch(fields);
        finish(
            Job::apply(db.clone(), vec![(0, id, change)], false)?,
            &mut rows,
        )?;
        assert_eq!(db.query(&query)?.items[0].id, id);
        rows.clear();
        finish(analyze()?, &mut rows)?;
        assert!(rows[0].skipped.is_some());
        assert!(!rows[0].ready(fields));
        Ok(())
    }

    #[test]
    fn review_never_overwrites_existing_fields_or_newer_edits() -> Result<()> {
        let root = tempfile::tempdir()?;
        let assets = root.path().join("assets");
        std::fs::create_dir(&assets)?;
        let sources = [assets.join("A.txt"), assets.join("B.txt")];
        for path in &sources {
            std::fs::write(path, "original")?;
        }
        let db = Catalog::open(&root.path().join("db"))?;
        let lib = db.add_library("test", &assets)?;
        db.import(lib.id, &sources, false, |_| true)?;
        let ids: Vec<_> = db
            .query(&Default::default())?
            .items
            .iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(ids.len(), 2);
        db.patch(
            &ids,
            &Patch {
                add_tags: vec!["txt".into()],
                folder: Some("keep".into()),
                note: Some("keep".into()),
                ..Default::default()
            },
        )?;
        let mut rows = Vec::new();
        finish(
            Job::analyze(
                db.clone(),
                Analysis {
                    ids: ids.clone(),
                    config: None,
                    vision: false,
                    #[cfg(windows)]
                    ocr: None,
                },
                true,
            )?,
            &mut rows,
        )?;
        assert_eq!(rows.len(), 2);
        assert!(!rows[0].selected);
        assert_eq!(db.get(ids[0])?.tags, ["txt"]);
        db.patch(
            &[ids[1]],
            &Patch {
                note: Some("newer".into()),
                ..Default::default()
            },
        )?;
        let fields = Fields {
            tags: true,
            notes: true,
            folders: true,
        };
        let changes = rows
            .iter()
            .enumerate()
            .map(|(i, r)| (i, r.id, r.patch(fields)))
            .collect();
        finish(Job::apply(db.clone(), changes, true)?, &mut rows)?;
        assert!(rows[0].applied);
        assert!(rows[1].error.is_some());
        let item = db.get(ids[0])?;
        assert_eq!(item.folder, "keep");
        assert_eq!(item.note, "keep");
        assert_eq!(item.tags, ["txt", "Documents"]);
        assert_eq!(db.get(ids[1])?.tags, ["txt"]);
        assert_eq!(db.get(ids[1])?.note, "newer");
        for path in &sources {
            assert_eq!(std::fs::read_to_string(path)?, "original");
        }
        Ok(())
    }
}
