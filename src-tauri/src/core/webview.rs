use tauri::utils::config::{Config, WindowConfig};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

// En macOS cada generate_context! define _EMBED_INFO_PLIST; dos expansiones en
// el mismo crate rompen el enlace.
pub(crate) fn generate_context() -> tauri::Context<tauri::Wry> {
    tauri::generate_context!()
}

pub(crate) fn secondary_window_config(
    config: &Config,
    label: &str,
    url: WebviewUrl,
) -> Result<WindowConfig, String> {
    let main = config
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .ok_or_else(|| "Missing main window configuration".to_string())?;

    // WebView2 rejects different environment options in the same data directory.
    // Inherit those options, not main's size, visibility or other window settings.
    Ok(WindowConfig {
        label: label.to_string(),
        url,
        additional_browser_args: main.additional_browser_args.clone(),
        browser_extensions_enabled: main.browser_extensions_enabled,
        scroll_bar_style: main.scroll_bar_style.clone(),
        ..Default::default()
    })
}

/// Secondary windows need the same explicit icon as main: from_config does not
/// propagate it, so their title/taskbar entry falls back to a generic image.
pub(crate) fn apply_default_icon<'a, R: tauri::Runtime, M: Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
    app: &'a AppHandle<R>,
) -> tauri::Result<WebviewWindowBuilder<'a, R, M>> {
    match app.default_window_icon() {
        Some(icon) => builder.icon(icon.clone()),
        None => Ok(builder),
    }
}

#[cfg(test)]
#[path = "../tests/core/webview.rs"]
mod tests;
