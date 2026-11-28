//! Windows Share sheet for files (the Shelf's Share button): Nearby
//! sharing, Mail, Phone Link and any app that takes files.

use std::sync::Mutex;

use windows::core::*;
use windows::ApplicationModel::DataTransfer::*;
use windows::Foundation::Collections::IIterable;
use windows::Foundation::TypedEventHandler;
use windows::Storage::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::IDataTransferManagerInterop;

/// Files offered to the share sheet the next time it asks.
static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Window the DataRequested handler is registered on (once per window).
static REGISTERED: Mutex<isize> = Mutex::new(0);

/// Storage items for real files and folders (missing ones are skipped).
pub fn storage_items(paths: &[String]) -> Vec<IStorageItem> {
    paths
        .iter()
        .filter_map(|p| {
            // Windows Storage wants backslashes.
            let h = HSTRING::from(p.replace('/', "\\"));
            if std::path::Path::new(p).is_dir() {
                StorageFolder::GetFolderFromPathAsync(&h).ok()?.get().ok()?.cast::<IStorageItem>().ok()
            } else {
                StorageFile::GetFileFromPathAsync(&h).ok()?.get().ok()?.cast::<IStorageItem>().ok()
            }
        })
        .collect()
}

/// Put the files into a share package; returns how many went in.
pub fn fill(data: &DataPackage, paths: &[String]) -> Result<usize> {
    let items = storage_items(paths);
    let props = data.Properties()?;
    let title = if items.len() == 1 { "1 file from WindyLand".to_string() } else { format!("{} files from WindyLand", items.len()) };
    props.SetTitle(&HSTRING::from(title))?;
    let n = items.len();
    let list: IIterable<IStorageItem> = IIterable::try_from(items.into_iter().map(Some).collect::<Vec<_>>())?;
    data.SetStorageItemsReadOnly(&list)?;
    Ok(n)
}

/// Open the Windows Share sheet for these files, anchored to `hwnd`.
pub fn show(hwnd: HWND, paths: Vec<String>) -> Result<()> {
    *PENDING.lock().unwrap() = paths;
    let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    unsafe {
        let mut reg = REGISTERED.lock().unwrap();
        if *reg != hwnd.0 as isize {
            let dtm: DataTransferManager = interop.GetForWindow(hwnd)?;
            dtm.DataRequested(&TypedEventHandler::new(|_, args: &Option<DataRequestedEventArgs>| {
                let Some(args) = args else { return Ok(()) };
                let req = args.Request()?;
                let paths = PENDING.lock().unwrap().clone();
                match fill(&req.Data()?, &paths) {
                    Ok(n) if n > 0 => Ok(()),
                    _ => req.FailWithDisplayText(h!("These files can't be shared (moved or deleted?)")),
                }
            }))?;
            *reg = hwnd.0 as isize;
        }
        interop.ShowShareUIForWindow(hwnd)
    }
}
