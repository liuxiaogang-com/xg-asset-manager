use super::*;
use std::{
    ffi::{OsStr, OsString},
    os::windows::ffi::{OsStrExt, OsStringExt},
    ptr,
};
use windows::{
    Win32::{
        Foundation::{
            DV_E_FORMATETC, DV_E_TYMED, ERROR_SUCCESS, GetLastError, HANDLE, LPARAM, SetLastError,
            WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM,
        },
        Storage::FileSystem::{
            FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
            FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FindCloseChangeNotification,
            FindFirstChangeNotificationW, FindNextChangeNotification,
        },
        System::{
            Com::{
                CoTaskMemFree, DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0,
                TYMED_HGLOBAL,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::{
                CF_HDROP, DROPEFFECT_COPY, OleFlushClipboard, OleGetClipboard, OleInitialize,
                OleSetClipboard, OleUninitialize, ReleaseStgMedium,
            },
            Threading::WaitForSingleObject,
        },
        UI::{
            Input::KeyboardAndMouse::{GetCapture, GetKeyState, ReleaseCapture, VK_LBUTTON},
            Shell::{
                DROPFILES, DragQueryFileW, HDROP, SHCreateDataObject, SHDoDragDrop,
                SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW,
            },
            WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL, WM_LBUTTONUP},
        },
    },
    core::{Error, PCWSTR, w},
};

/// Coalesced change notifications for one library and its descendants.
pub struct Watch(HANDLE);

// The handle belongs to the process and has no thread affinity. Polling and
// closing both require exclusive access to the owner.
unsafe impl Send for Watch {}
unsafe impl Sync for Watch {}

impl Watch {
    pub fn start(path: &Path) -> Result<Self> {
        let path = wide(std::fs::canonicalize(path)?.as_os_str());
        let filter = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_LAST_WRITE
            | FILE_NOTIFY_CHANGE_SIZE;
        let handle = unsafe { FindFirstChangeNotificationW(PCWSTR(path.as_ptr()), true, filter)? };
        Ok(Self(handle))
    }

    /// Immediately rearm after a signal so edits during a rescan trigger a follow-up.
    pub fn changed(&mut self) -> Result<bool> {
        match unsafe { WaitForSingleObject(self.0, 0) } {
            WAIT_TIMEOUT => Ok(false),
            WAIT_OBJECT_0 => {
                unsafe { FindNextChangeNotification(self.0)? };
                Ok(true)
            }
            WAIT_FAILED => Err(Error::from_thread().into()),
            status => anyhow::bail!("Unexpected directory notification status {}", status.0),
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Err(error) = unsafe { FindCloseChangeNotification(self.0) } {
            eprintln!("Could not close directory notification: {error}");
        }
    }
}

struct Ole;

impl Ole {
    fn init() -> Result<Self> {
        // winit may already have initialized OLE. A successful call still adds one reference.
        unsafe { OleInitialize(None)? };
        Ok(Self)
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        unsafe { OleUninitialize() };
    }
}

fn file_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

fn file_data(paths: &[PathBuf]) -> Result<IDataObject> {
    // A single list of fully qualified UTF-16 names also covers files from different libraries.
    let mut names = Vec::new();
    for path in paths {
        names.extend(path.as_os_str().encode_wide());
        names.push(0);
    }
    names.push(0);
    let header = DROPFILES {
        pFiles: size_of::<DROPFILES>() as u32,
        fWide: true.into(),
        ..Default::default()
    };
    let bytes = size_of::<DROPFILES>() + size_of_val(names.as_slice());
    unsafe {
        let data: IDataObject = SHCreateDataObject(None, None, None)?;
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes)?;
        let mut medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: handle },
            ..Default::default()
        };
        let buffer = GlobalLock(handle).cast::<DROPFILES>();
        if buffer.is_null() {
            let err = Error::from_thread();
            ReleaseStgMedium(&mut medium);
            return Err(err.into());
        }
        // The HGLOBAL allocation is aligned, and DROPFILES occupies 20 bytes.
        buffer.write(header);
        ptr::copy_nonoverlapping(names.as_ptr(), buffer.add(1).cast::<u16>(), names.len());
        // Releasing the last lock returns FALSE with ERROR_SUCCESS.
        SetLastError(ERROR_SUCCESS);
        if let Err(err) = GlobalUnlock(handle)
            && GetLastError() != ERROR_SUCCESS
        {
            ReleaseStgMedium(&mut medium);
            return Err(err.into());
        }
        // On success the shell owns the medium and frees it with the last IDataObject reference.
        if let Err(err) = data.SetData(&file_format(), &medium, true) {
            ReleaseStgMedium(&mut medium);
            return Err(err.into());
        }
        Ok(data)
    }
}

pub(super) fn copy_files(paths: &[PathBuf]) -> Result<()> {
    let _ole = Ole::init()?;
    let data = file_data(paths)?;
    unsafe {
        OleSetClipboard(&data)?;
        OleFlushClipboard()?;
    }
    Ok(())
}

fn file_paths(data: &IDataObject) -> Result<Vec<PathBuf>> {
    struct Medium(STGMEDIUM);
    impl Drop for Medium {
        fn drop(&mut self) {
            unsafe { ReleaseStgMedium(&mut self.0) };
        }
    }

    unsafe {
        let format = file_format();
        let available = data.QueryGetData(&format);
        if matches!(available, DV_E_FORMATETC | DV_E_TYMED) {
            return Ok(Vec::new());
        }
        available.ok()?;
        let medium = Medium(data.GetData(&format)?);
        ensure!(
            medium.0.tymed == format.tymed,
            "Invalid file transfer format"
        );
        let handle = HDROP(medium.0.u.hGlobal.0);
        ensure!(!handle.is_invalid(), "Invalid file transfer handle");
        let count = DragQueryFileW(handle, u32::MAX, None);
        let mut paths = Vec::new();
        let mut name = Vec::new();
        for index in 0..count {
            let len = DragQueryFileW(handle, index, None);
            ensure!((1..=32767).contains(&len), "Invalid file name length");
            name.resize(len as usize + 1, 0);
            let n = DragQueryFileW(handle, index, Some(&mut name));
            ensure!(n == len, "Incomplete clipboard file name");
            let path = PathBuf::from(OsString::from_wide(&name[..n as usize]));
            ensure!(path.is_absolute(), "Expected an absolute file path");
            paths.push(path);
        }
        Ok(paths)
    }
}

pub(super) fn pasted_files() -> Result<Vec<PathBuf>> {
    let _ole = Ole::init()?;
    let data = unsafe { OleGetClipboard()? };
    file_paths(&data)
}

pub(super) fn drag_files(paths: &[PathBuf]) -> Result<()> {
    let _ole = Ole::init()?;
    let data = file_data(paths)?;
    unsafe {
        if GetKeyState(VK_LBUTTON.0.into()) >= 0 {
            return Ok(());
        }
        let owner = GetCapture();
        if !owner.is_invalid() {
            ReleaseCapture()?;
        }
        let result = SHDoDragDrop(None, &data, None, DROPEFFECT_COPY);
        // OLE consumes the button-up message. End winit's pointer gesture as well.
        if !owner.is_invalid() {
            PostMessageW(Some(owner), WM_LBUTTONUP, WPARAM(0), LPARAM(0))?;
        }
        result?;
    }
    Ok(())
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

pub(super) fn reveal(path: &Path) -> Result<()> {
    let _ole = Ole::init()?;
    let name = wide(path.as_os_str());
    let mut item = ptr::null_mut();
    unsafe {
        SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut item, 0, None)?;
        let result = SHOpenFolderAndSelectItems(item, None, 0);
        CoTaskMemFree(Some(item.cast()));
        result?;
    }
    Ok(())
}

pub(super) fn launch(value: &OsStr) -> Result<()> {
    let _ole = Ole::init()?;
    let name = wide(value);
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(name.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    ensure!(
        code > 32,
        "Windows could not open the item (ShellExecute {code})"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watch_rearms_for_changes_in_subdirectories() -> Result<()> {
        use std::{fs, time::SystemTime};

        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_nanos();
        let root = std::env::temp_dir().join(format!("xg-asset-manager-watch-{nonce}"));
        fs::create_dir(&root)?;
        let nested = root.join("片段");
        fs::create_dir(&nested)?;
        let mut watch = Watch::start(&root)?;
        assert!(!watch.changed()?);
        let file = nested.join("sample.bin");
        let mut expect_change = || -> Result<()> {
            assert_eq!(
                unsafe { WaitForSingleObject(watch.0, 2_000) },
                WAIT_OBJECT_0
            );
            assert!(watch.changed()?);
            Ok(())
        };
        fs::write(&file, b"1")?;
        expect_change()?;
        fs::write(&file, b"12")?;
        expect_change()?;
        fs::remove_file(&file)?;
        expect_change()?;
        fs::remove_dir(nested)?;
        expect_change()?;
        drop(watch);
        fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn windows_reads_cross_library_unicode_drop() -> Result<()> {
        let _ole = Ole::init()?;
        let paths = [
            PathBuf::from(r"C:\片段\黄昏 🎬.mov"),
            PathBuf::from(r"D:\art\A&B.png"),
        ];
        let data = file_data(&paths)?;
        assert_eq!(file_paths(&data)?, paths);
        unsafe {
            data.QueryGetData(&file_format()).ok()?;
            let mut medium = data.GetData(&file_format())?;
            let handle = HDROP(medium.u.hGlobal.0);
            assert_eq!(DragQueryFileW(handle, u32::MAX, None), 2);
            for (index, path) in paths.iter().enumerate() {
                let mut name = [0; 128];
                let n = DragQueryFileW(handle, index as u32, Some(&mut name));
                assert_eq!(
                    std::ffi::OsString::from_wide(&name[..n as usize]),
                    path.as_os_str()
                );
            }
            ReleaseStgMedium(&mut medium);
        }
        Ok(())
    }
}
