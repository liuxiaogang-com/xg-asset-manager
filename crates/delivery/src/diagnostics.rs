use std::{
    env,
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use uuid::Uuid;

use super::{Failure, VERSION, client, read_json};

const INGEST: &str = "https://argus.xiaoui.cn/v1/ingest";
const PUBLIC_KEY: Option<&str> = option_env!("XG_ASSETS_ARGUS_WRITE_KEY");
static SESSION_KEY: Mutex<Option<String>> = Mutex::new(None);

pub(super) const fn valid(key: &str) -> bool {
    let bytes = key.as_bytes();
    if bytes.len() != 35 || bytes[0] != b'a' || bytes[1] != b'k' || bytes[2] != b'_' {
        return false;
    }
    let mut i = 3;
    while i < bytes.len() {
        if !bytes[i].is_ascii_alphanumeric() {
            return false;
        }
        i += 1;
    }
    true
}

// A query/admin key must never end up in a distributable binary.
const _: () = if let Some(key) = PUBLIC_KEY {
    assert!(
        valid(key),
        "Expected only the project's public ARGUS write key."
    );
};

// Only a validated response from the fixed release endpoint can set this
// process-local fallback. A later release may withdraw it by omitting the field.
pub(super) fn update_session_key(value: Option<String>) {
    if PUBLIC_KEY.is_none() && env::var_os("XG_ASSETS_ARGUS_WRITE_KEY").is_none() {
        *SESSION_KEY.lock().unwrap_or_else(|e| e.into_inner()) = value.filter(|k| valid(k));
    }
}

pub(super) fn key() -> Option<String> {
    env::var("XG_ASSETS_ARGUS_WRITE_KEY")
        .ok()
        .or_else(|| PUBLIC_KEY.map(str::to_owned))
        .or_else(|| {
            SESSION_KEY
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        })
        .filter(|key| valid(key))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Area {
    #[default]
    General,
    Import,
    Catalog,
    Preview,
    Export,
    Sharing,
    Assistant,
    Update,
}

impl Area {
    pub(super) const ALL: [Self; 8] = [
        Self::General,
        Self::Import,
        Self::Catalog,
        Self::Preview,
        Self::Export,
        Self::Sharing,
        Self::Assistant,
        Self::Update,
    ];

    pub(super) fn label(self, english: bool) -> &'static str {
        let (zh, en) = match self {
            Self::General => ("运行情况", "General"),
            Self::Import => ("导入", "Import"),
            Self::Catalog => ("素材库", "Library"),
            Self::Preview => ("预览", "Preview"),
            Self::Export => ("导出", "Export"),
            Self::Sharing => ("网页与共享", "Web & sharing"),
            Self::Assistant => ("AI 整理", "AI assistance"),
            Self::Update => ("更新", "Updates"),
        };
        if english { en } else { zh }
    }
}

static FAILURES: [AtomicU32; Area::ALL.len()] = [const { AtomicU32::new(0) }; Area::ALL.len()];

/// Count only known categories in process memory. Never accepts exception text.
pub fn record_failure(area: Area) {
    FAILURES[area as usize].fetch_add(1, Relaxed);
}

#[cfg(windows)]
fn memory_mib() -> Option<usize> {
    use windows_sys::Win32::System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut info = PROCESS_MEMORY_COUNTERS::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: a valid current-process pseudo handle and a writable struct of the indicated size.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut info, size) };
    (ok != 0).then_some(info.WorkingSetSize / 1_048_576)
}

#[cfg(not(windows))]
fn memory_mib() -> Option<usize> {
    None
}

#[derive(Clone)]
pub(super) struct Report {
    id: String,
    time: u64,
    visitor: String,
    event: String,
    batch: String,
    props: Value,
}

impl Report {
    pub fn capture(area: Area) -> Self {
        let mut props = json!({
            "app": "XG素材管理",
            "version": VERSION,
            "os": env::consts::OS,
            "arch": env::consts::ARCH,
            "category": format!("{area:?}"),
        });
        if let Ok(threads) = std::thread::available_parallelism() {
            props["threads"] = json!(threads.get());
        }
        if let Some(mib) = memory_mib() {
            props["workingSetMiB"] = json!(mib);
        }
        for category in Area::ALL {
            let count = FAILURES[category as usize].load(Relaxed);
            if count > 0 {
                props[format!("failed{category:?}")] = json!(count);
            }
        }
        let uuid = || Uuid::new_v4().to_string();
        Self {
            id: uuid(),
            visitor: uuid(),
            event: uuid(),
            batch: uuid(),
            props,
            time: now(),
        }
    }

    pub fn summary(&self) -> String {
        json!({"session":self.id, "timestamp":self.time, "details":self.props}).to_string()
    }

    pub fn details(&self, english: bool) -> String {
        let os = match env::consts::OS {
            "windows" => "Windows",
            "macos" => "macOS",
            other => other,
        };
        let arch = match env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "ARM64",
            other => other,
        };
        let mut text = format!("{os} {arch}");
        if let Some(count) = self.props["threads"].as_u64() {
            let label = if english { "threads" } else { "线程" };
            text.push_str(&format!("  ·  {count} {label}"));
        }
        if let Some(mib) = self.props["workingSetMiB"].as_u64() {
            let label = if english { "Memory" } else { "内存" };
            text.push_str(&format!("  ·  {label} {mib} MiB"));
        }
        let failures: Vec<_> = Area::ALL
            .into_iter()
            .filter_map(|area| {
                let n = self.props[format!("failed{area:?}")].as_u64()?;
                Some(format!("{} ×{n}", area.label(english)))
            })
            .collect();
        if !failures.is_empty() {
            text.push_str(if english {
                "\nFailures   "
            } else {
                "\n失败记录   "
            });
            text.push_str(&failures.join("   "));
        }
        text
    }

    fn envelope(&self, public_key: &str) -> Value {
        json!({
            "protocol": 1,
            "key": public_key,
            "sdk": {"name":"xg-asset-manager", "version":VERSION},
            "batchId": self.batch,
            "sentAt": now(),
            "lastSeq": 1,
            "configVersion": 0,
            "session": {
                "id": self.id,
                "visitorId": self.visitor,
                "startedAt": self.time,
                "platform": env::consts::OS,
                "app": {"version": VERSION, "channel": if cfg!(debug_assertions) { "develop" } else { "release" }},
                "device": {"os":env::consts::OS, "visitorPersistent":false},
            },
            "events": [{
                "id": self.event, "seq": 1, "t": self.time, "type": "custom",
                "data": {"name":"manual_diagnostics", "props":self.props}
            }]
        })
    }

    pub fn send(&self, key: &str) -> Result<String, Failure> {
        if !valid(key) {
            return Err(Failure::Unconfigured);
        }
        let response = client(10, false)?
            .post(INGEST)
            .header("Content-Type", "text/plain;charset=UTF-8")
            .body(self.envelope(key).to_string())
            .send()
            .map_err(|_| Failure::Unconfirmed)?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(match response.status().as_u16() {
                401 | 403 => Failure::RejectedKey,
                400 | 413 => Failure::Rejected,
                429 => Failure::RateLimit,
                _ => Failure::Unconfirmed,
            });
        }
        let receipt = read_json::<Value>(response).ok_or(Failure::Unconfirmed)?;
        if receipt["protocol"] != 1 || !receipt["rejected"].as_array().is_some_and(Vec::is_empty) {
            return Err(Failure::Rejected);
        }
        if receipt["stored"] != 1 && receipt["duplicates"] != 1 {
            return Err(Failure::Unconfirmed);
        }
        Ok(self.id.clone())
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_report_omits_credentials_and_reuses_event_id_on_retry() {
        let fake = format!("ak_{}", "x".repeat(32));
        assert!(valid(&fake));
        assert!(!valid(&fake.replace("ak_", "qk_")));
        let report = Report::capture(Area::Preview);
        let first = report.envelope(&fake);
        let retry = report.envelope(&fake);
        let new = Report::capture(Area::Import).envelope(&fake);
        assert!(!report.summary().contains(&fake));
        assert_eq!(first["events"][0]["id"], retry["events"][0]["id"]);
        assert_eq!(first["events"][0]["data"]["props"]["category"], "Preview");
        assert_ne!(first["session"]["visitorId"], new["session"]["visitorId"]);
        assert!(first.to_string().len() < 65_536);
    }
}
