use crate::core::errors::CoreError;

pub(crate) fn open_target(target: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::{HSTRING, PCWSTR, w};

        // Sin `cmd /C start`: cmd interpreta `&` y ejecutaría el resto de la URL.
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(target),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW señala error con valores de 32 o menos.
        if result.0 as usize <= 32 {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(target)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = target;
        return Err("Abrir rutas no está soportado en esta plataforma".into());
    }
    Ok(())
}

#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(
            CoreError::Other("URL debe comenzar con http:// o https://".to_string()).to_string(),
        );
    }
    open_target(&url)
}

#[cfg(test)]
#[path = "../tests/commands/others.rs"]
mod tests;
