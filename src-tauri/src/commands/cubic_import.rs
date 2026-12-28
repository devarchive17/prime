use crate::services::cubic_import::{self, Detection, Progress, Report, Selection};
use std::path::PathBuf;
use tauri::ipc::Channel;

#[tauri::command]
pub async fn detect_cubic_data(root: Option<PathBuf>) -> Result<Option<Detection>, String> {
    cubic_import::detect(root).await
}

#[tauri::command]
pub async fn import_cubic_data(
    root: Option<PathBuf>,
    selection: Selection,
    trash_original: bool,
    on_progress: Channel<Progress>,
) -> Result<Report, String> {
    cubic_import::import(root, selection, trash_original, on_progress).await
}

#[tauri::command]
pub fn cancel_cubic_import() {
    cubic_import::cancel();
}
