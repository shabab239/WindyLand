//! Microsoft Store (MSIX) copy: the same exe, but when it runs from a Store
//! package a few things work the Store's way instead.
//! - Start with Windows: the package's StartupTask, not the Run key.
//! - Updates: the Store installs them (the GitHub update check is off).
//! - Uninstall: Settings > Apps (no self-uninstaller).
//! - Agent hooks call the `windyland.exe` app alias, since the exe inside
//!   WindowsApps can't be run by its path.
//! - AppData is virtualized (the Store denied unvirtualizedResources): our
//!   data lands in the package's private copy, and anything we start writes
//!   there too. So Hermes (config in %LOCALAPPDATA%\hermes) can't be hooked
//!   from the Store copy; Claude Code and Codex live outside AppData and work.

use windows::core::*;
use windows::Win32::Foundation::*;

/// Matches `<desktop:StartupTask TaskId=...>` in the package manifest.
const STARTUP_TASK: &str = "WindyLandStartup";

/// True when running from an installed MSIX package (the Store copy).
pub fn packaged() -> bool {
    static P: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *P.get_or_init(|| {
        if std::env::var("WINDYLAND_FAKE_PACKAGED").is_ok() {
            return true;
        }
        let mut len = 0u32;
        let r = unsafe { windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName(&mut len, PWSTR::null()) };
        // APPMODEL_ERROR_NO_PACKAGE (15700) when not packaged.
        r == ERROR_INSUFFICIENT_BUFFER || r == ERROR_SUCCESS
    })
}

fn task() -> Option<windows::ApplicationModel::StartupTask> {
    windows::ApplicationModel::StartupTask::GetAsync(&HSTRING::from(STARTUP_TASK)).ok()?.get().ok()
}

pub fn startup_enabled() -> bool {
    use windows::ApplicationModel::StartupTaskState as S;
    task().and_then(|t| t.State().ok()).map_or(false, |s| s == S::Enabled || s == S::EnabledByPolicy)
}

pub fn set_startup(on: bool) {
    if let Some(t) = task() {
        if on {
            let _ = t.RequestEnableAsync().and_then(|op| op.get());
        } else {
            let _ = t.Disable();
        }
    }
}

/// `windyland.exe` through the app execution alias (manifest
/// `uap5:AppExecutionAlias`), for agent hooks to call.
pub fn alias_exe() -> String {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_default();
    format!("{base}\\Microsoft\\WindowsApps\\windyland.exe")
}

/// Where Explorer sees our data folder: the package's private copy of
/// %APPDATA%\WindyLand once it exists, else the real one.
pub fn data_folder_view() -> std::path::PathBuf {
    let real = crate::store::dir();
    if !packaged() {
        return real;
    }
    let mut len = 0u32;
    unsafe {
        let _ = windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName(&mut len, PWSTR::null());
        let mut buf = vec![0u16; len as usize];
        if windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName(&mut len, PWSTR(buf.as_mut_ptr())) != ERROR_SUCCESS {
            return real;
        }
        let pfn = String::from_utf16_lossy(&buf[..len.saturating_sub(1) as usize]);
        let base = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let private = std::path::PathBuf::from(base).join("Packages").join(pfn).join("LocalCache").join("Roaming").join("WindyLand");
        if private.is_dir() {
            private
        } else {
            real
        }
    }
}

/// Open the Store's Downloads and updates page.
pub fn open_store_updates() {
    unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), w!("ms-windows-store://downloadsandupdates"), None, None, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
    }
}
