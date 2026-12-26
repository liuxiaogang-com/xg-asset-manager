use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
};

use reqwest::Url;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{Failure, VERSION, client, diagnostics, read_json};

#[cfg(target_os = "macos")]
const MANIFEST: &str = "https://go.xiaoui.cn/xg-assets-mac";
#[cfg(not(target_os = "macos"))]
const MANIFEST: &str = "https://go.xiaoui.cn/xg-assets-win";
const PLATFORM: &str = if cfg!(target_os = "macos") {
    "macos"
} else {
    "win64"
};
pub(super) const SUPPORTED: bool = cfg!(any(
    all(windows, target_arch = "x86_64"),
    target_os = "macos"
));
const MAX_ZIP: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize)]
pub(super) struct Release {
    pub version: Version,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub notes_en: String,
    #[serde(default)]
    argus_write_key: Option<String>,
    // Ignore legacy portable downloads, even if they appear in a mixed manifest.
    #[serde(default, rename = "setup_url")]
    url: String,
    #[serde(default, rename = "setup_sha256")]
    sha256: String,
}

impl Release {
    pub fn newer(&self) -> bool {
        Version::parse(VERSION).is_ok_and(|current| self.version > current)
    }

    pub fn downloadable(&self) -> bool {
        !self.url.is_empty() && Version::parse(VERSION).is_ok_and(|current| self.version >= current)
    }

    fn validate(mut self) -> Result<Self, Failure> {
        if self
            .argus_write_key
            .as_deref()
            .is_some_and(|key| !diagnostics::valid(key))
        {
            return Err(Failure::Manifest);
        }
        if !self.version.build.is_empty() || !self.version.pre.is_empty() {
            return Err(Failure::Manifest);
        }
        if self.url.is_empty() && self.sha256.is_empty() {
            return Ok(self);
        }
        let url = Url::parse(&self.url).map_err(|_| Failure::Manifest)?;
        if url.scheme() != "https"
            || url.host_str() != Some("go.xiaoui.cn")
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path().len() < 2
            || self.sha256.len() != 64
            || !self.sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(Failure::Manifest);
        }
        self.sha256.make_ascii_lowercase();
        Ok(self)
    }
}

pub(super) fn check() -> Result<Release, Failure> {
    let response = client(15, false)?
        .get(MANIFEST)
        .header("Cache-Control", "no-cache")
        .send()
        .map_err(|_| Failure::Network)?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(Failure::Unavailable);
    }
    let mut release = read_json::<Release>(response)
        .ok_or(Failure::Manifest)?
        .validate()?;
    diagnostics::update_session_key(release.argus_write_key.take());
    Ok(release)
}

#[derive(Default)]
pub(super) struct Progress {
    pub cancel: AtomicBool,
    pub received: AtomicU64,
    pub total: AtomicU64,
}

pub(super) fn download(
    release: &Release,
    dir: &Path,
    progress: &Progress,
) -> Result<PathBuf, Failure> {
    if !release.downloadable() {
        return Err(Failure::Manifest);
    }
    let response = client(300, true)?
        .get(&release.url)
        .send()
        .map_err(|_| Failure::Network)?;
    if !response.status().is_success() {
        return Err(Failure::Unavailable);
    }
    if let Some(total) = response.content_length() {
        if total > MAX_ZIP {
            return Err(Failure::TooLarge);
        }
        progress.total.store(total, Relaxed);
    }
    let updates = dir.join("updates");
    fs::create_dir_all(&updates).map_err(|_| Failure::Storage)?;
    let suffix = Uuid::new_v4().simple().to_string();
    let temp = updates.join(format!("{suffix}.part"));
    let output = updates.join(format!(
        "xg-asset-manager-{}-{PLATFORM}-setup-{}.zip",
        release.version,
        &suffix[..8]
    ));
    let file = File::create_new(&temp).map_err(|_| Failure::Storage)?;
    let result =
        verify(response, file, &release.sha256, progress).and_then(|_| publish(&temp, &output));
    if let Err(reason) = result {
        match fs::remove_file(temp) {
            Ok(()) => return Err(reason),
            Err(_) => return Err(Failure::Cleanup),
        }
    }
    Ok(output)
}

// Keep Windows' Internet security zone on downloaded archives. Non-NTFS media
// may lack named streams, so fail closed if the zone cannot be recorded.
fn publish(temp: &Path, output: &Path) -> Result<(), Failure> {
    #[cfg(windows)]
    {
        let mut zone = temp.as_os_str().to_owned();
        zone.push(":Zone.Identifier");
        fs::write(zone, "[ZoneTransfer]\r\nZoneId=3\r\n").map_err(|_| Failure::Storage)?;
    }
    fs::rename(temp, output).map_err(|_| Failure::Storage)
}

fn verify(
    mut input: impl Read,
    mut file: File,
    digest: &str,
    progress: &Progress,
) -> Result<(), Failure> {
    let mut buffer = [0u8; 64 * 1024];
    let mut sha = Sha256::new();
    let mut count = 0u64;
    let mut prefix = [0; 4];
    loop {
        if progress.cancel.load(Relaxed) {
            return Err(Failure::Cancelled);
        }
        let n = input.read(&mut buffer).map_err(|_| Failure::Network)?;
        if n == 0 {
            break;
        }
        if count < 4 {
            let start = count as usize;
            let len = n.min(4 - start);
            prefix[start..start + len].copy_from_slice(&buffer[..len]);
        }
        count += n as u64;
        if count > MAX_ZIP {
            return Err(Failure::TooLarge);
        }
        sha.update(&buffer[..n]);
        file.write_all(&buffer[..n]).map_err(|_| Failure::Storage)?;
        progress.received.store(count, Relaxed);
    }
    if progress.cancel.load(Relaxed) {
        return Err(Failure::Cancelled);
    }
    if prefix != *b"PK\x03\x04" || format!("{:x}", sha.finalize()) != digest {
        return Err(Failure::Integrity);
    }
    file.sync_all().map_err(|_| Failure::Storage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_installer_is_offered_from_a_mixed_feed() {
        let mut data = serde_json::json!({
            "version": VERSION,
            "url": "https://go.xiaoui.cn/portable",
            "sha256": "a".repeat(64),
        });
        let read = |v| serde_json::from_value::<Release>(v).unwrap().validate();
        assert!(!read(data.clone()).unwrap().downloadable());
        data["setup_url"] = "https://go.xiaoui.cn/installer".into();
        assert!(read(data.clone()).is_err());
        data["setup_sha256"] = "b".repeat(64).into();
        let installer = read(data).unwrap();
        assert!(installer.downloadable());
        assert_eq!(installer.url, "https://go.xiaoui.cn/installer");
        assert_eq!(installer.sha256, "b".repeat(64));
    }

    #[test]
    fn manifest_allows_only_optional_public_identifiers() {
        let release: Release = serde_json::from_str(r#"{"version":"0.1.0"}"#).unwrap();
        assert!(release.validate().is_ok());
        for (prefix, expected) in [("ak_", true), ("qk_", false), ("", false)] {
            let release: Release = serde_json::from_value(serde_json::json!({
                "version":"0.1.0", "argus_write_key":format!("{prefix}{}", "x".repeat(32))
            }))
            .unwrap();
            assert_eq!(release.validate().is_ok(), expected);
        }
    }

    #[test]
    fn only_accepts_trusted_links_and_matching_zip_data() {
        let sample = b"PK\x03\x04archive";
        let sha256 = format!("{:X}", Sha256::digest(sample));
        let mut release = Release {
            version: Version::new(1, 0, 0),
            notes: String::new(),
            notes_en: String::new(),
            argus_write_key: None,
            url: "https://go.xiaoui.cn.example.invalid/file".into(),
            sha256,
        };
        assert!(release.clone().validate().is_err());
        release.url = "https://go.xiaoui.cn/package".into();
        let release = release.validate().unwrap();
        let path = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let progress = Progress::default();
        let stream = |bytes: &[u8]| {
            verify(
                bytes,
                File::create(&path).unwrap(),
                &release.sha256,
                &progress,
            )
        };
        assert!(stream(sample).is_ok());
        assert!(matches!(
            stream(b"PK\x03\x04modified"),
            Err(Failure::Integrity)
        ));
        progress.cancel.store(true, Relaxed);
        assert!(matches!(stream(sample), Err(Failure::Cancelled)));
        fs::remove_file(path).unwrap();
    }
}
