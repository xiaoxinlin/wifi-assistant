//! The Windows file dialogs (`IFileOpenDialog`), owned by the main window.
//!
//! The dialogs want a single-threaded COM apartment on the calling thread,
//! which the bridge's worker threads do not have: each call sets one up for
//! its own duration.

use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, S_FALSE, S_OK};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileDialog, IFileOpenDialog, IShellItem, FOS_ALLOWMULTISELECT,
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    SIGDN_FILESYSPATH,
};

use crate::tray::main_window;

/// What `IFileDialog::Show` returns when the dialog is closed without a pick.
fn cancelled() -> windows::core::HRESULT {
    // `HRESULT_FROM_WIN32`: severity 1, facility 7 (Win32), the code.
    windows::core::HRESULT((0x8007_0000 | ERROR_CANCELLED.0) as i32)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Runs `body` on this thread with COM set up as a single-threaded apartment.
fn with_com<T>(body: impl FnOnce() -> T) -> Result<T, String> {
    // SAFETY: nothing COM-made is kept past the `CoUninitialize` below.
    unsafe {
        // `S_FALSE` means the thread already had an apartment: it still has
        // to be released once for this call.
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if hr != S_OK && hr != S_FALSE {
            return Err(format!("无法初始化 COM（{hr}）"));
        }
        let out = body();
        CoUninitialize();
        Ok(out)
    }
}

/// Shows the open dialog. `filter` narrows the list to files of a kind, as
/// (label, pattern) pairs; empty lists everything.
fn open(filter: &[(&str, &str)], folders: bool) -> Result<Vec<String>, String> {
    with_com(|| unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("无法创建文件对话框：{e}"))?;
        let base: IFileDialog = dialog
            .cast()
            .map_err(|e| format!("无法创建文件对话框：{e}"))?;
        let options = if folders {
            FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR | FOS_PICKFOLDERS
        } else {
            FOS_FORCEFILESYSTEM
                | FOS_PATHMUSTEXIST
                | FOS_NOCHANGEDIR
                | FOS_FILEMUSTEXIST
                | FOS_ALLOWMULTISELECT
        };
        base.SetOptions(options)
            .map_err(|e| format!("无法设置文件对话框：{e}"))?;
        let title = if folders {
            "选择接收文件夹"
        } else {
            "选择文件"
        };
        base.SetTitle(PCWSTR(wide(title).as_ptr()))
            .map_err(|e| format!("无法设置文件对话框：{e}"))?;
        // The strings must outlive the dialog: keep them alongside the specs.
        let names: Vec<Vec<u16>> = filter.iter().map(|(label, _)| wide(label)).collect();
        let patterns: Vec<Vec<u16>> = filter.iter().map(|(_, spec)| wide(spec)).collect();
        let specs: Vec<COMDLG_FILTERSPEC> = names
            .iter()
            .zip(patterns.iter())
            .map(|(name, spec)| COMDLG_FILTERSPEC {
                pszName: PCWSTR(name.as_ptr()),
                pszSpec: PCWSTR(spec.as_ptr()),
            })
            .collect();
        if !specs.is_empty() {
            base.SetFileTypes(&specs)
                .map_err(|e| format!("无法设置文件对话框：{e}"))?;
        }
        if let Err(e) = base.Show(main_window()) {
            if e.code() == cancelled() {
                return Ok(Vec::new());
            }
            return Err(format!("文件对话框出错了：{e}"));
        }
        let items = dialog
            .GetResults()
            .map_err(|e| format!("读不到选择的文件：{e}"))?;
        let mut picked = Vec::new();
        for i in 0..items.GetCount().unwrap_or(0) {
            let Ok(item) = items.GetItemAt(i) else {
                continue;
            };
            if let Some(path) = path_of(&item) {
                picked.push(path);
            }
        }
        Ok(picked)
    })?
}

/// The file-system path of a shell item (`SIGDN_FILESYSPATH`).
fn path_of(item: &IShellItem) -> Option<String> {
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = name.to_string().unwrap_or_default();
        CoTaskMemFree(Some(name.0.cast()));
        (!text.is_empty()).then_some(text)
    }
}

/// Lets the user pick one existing file. `None` when the dialog was closed.
pub fn file(filter: &[(&str, &str)]) -> Result<Option<String>, String> {
    Ok(open(filter, false)?.into_iter().next())
}

/// Lets the user pick one or more existing files.
pub fn files(filter: &[(&str, &str)]) -> Result<Vec<String>, String> {
    open(filter, false)
}

/// Lets the user pick a folder. `None` when the dialog was closed.
pub fn folder() -> Result<Option<String>, String> {
    Ok(open(&[], true)?.into_iter().next())
}
