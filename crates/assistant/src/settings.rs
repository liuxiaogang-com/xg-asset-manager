use crate::AiConfig;
use anyhow::Result;
use std::{fs, io::Write, path::Path};

const FILE: &str = "ai.settings";

// Bind the endpoint and key together so changing a plain-text URL cannot redirect a saved key.
#[cfg(windows)]
fn protect(input: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    let source = CRYPT_INTEGER_BLOB {
        cbData: input.len().try_into()?,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut dest = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI reads source synchronously and owns its output until freed with LocalFree.
    // No machine scope is requested. Neither data nor credentials are logged.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &source,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dest,
            )
        } else {
            CryptUnprotectData(
                &source,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dest,
            )
        };
        if ok == 0 || dest.pbData.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let data = std::slice::from_raw_parts_mut(dest.pbData, dest.cbData as usize);
        let result = data.to_vec();
        data.fill(0);
        LocalFree(dest.pbData.cast());
        Ok(result)
    }
}

pub(super) fn save(dir: &Path, config: &AiConfig, remember: bool) -> Result<()> {
    #[cfg(windows)]
    let bytes = {
        let key = if remember { config.key.trim() } else { "" };
        let mut data = serde_json::to_vec(&(config, key))?;
        let protected = protect(&data, true);
        data.fill(0);
        protected?
    };
    #[cfg(not(windows))]
    let bytes = {
        anyhow::ensure!(!remember, "Persistent API keys require Windows DPAPI");
        serde_json::to_vec(config)?
    };
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(&bytes)?;
    temp.as_file_mut().sync_all()?;
    temp.persist(dir.join(FILE))?;
    Ok(())
}

pub(super) fn load(dir: &Path) -> Result<AiConfig> {
    let data = match fs::read(dir.join(FILE)) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(AiConfig::default()),
        Err(e) => return Err(e.into()),
    };
    #[cfg(windows)]
    {
        let mut bytes = protect(&data, false)?;
        let result = serde_json::from_slice::<(AiConfig, String)>(&bytes);
        bytes.fill(0);
        let (mut config, key) = result?;
        config.key = key;
        Ok(config)
    }
    #[cfg(not(windows))]
    Ok(serde_json::from_slice(&data)?)
}
