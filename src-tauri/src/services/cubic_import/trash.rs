//! Envío a la papelera del sistema. Si no es posible devuelve un error: aquí
//! nunca se borra nada de forma permanente.

use std::path::Path;

#[cfg(target_os = "linux")]
pub(super) fn move_to_trash(path: &Path) -> Result<(), String> {
    let base = directories::BaseDirs::new().ok_or("No se encontró la carpeta personal")?;
    trash_into(&base.data_dir().join("Trash"), path)
}

/// Papelera de freedesktop.org. Se mueve con `rename`, así que falla (y la
/// carpeta se conserva) cuando está en otro disco.
#[cfg(target_os = "linux")]
pub(super) fn trash_into(trash: &Path, path: &Path) -> Result<(), String> {
    use std::fs;
    use std::io::{ErrorKind, Write};

    let fail = |e: std::io::Error| e.to_string();
    let path = fs::canonicalize(path).map_err(fail)?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Nombre de carpeta no válido")?;
    let encoded = path
        .to_str()
        .ok_or("Ruta no válida")?
        .split('/')
        .map(|part| urlencoding::encode(part).into_owned())
        .collect::<Vec<_>>()
        .join("/");
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    let info = format!(
        "[Trash Info]\nPath={encoded}\nDeletionDate={:04}-{:02}-{:02}T{:02}:{:02}:{:02}\n",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    );
    let (files, infos) = (trash.join("files"), trash.join("info"));
    fs::create_dir_all(&files).map_err(fail)?;
    fs::create_dir_all(&infos).map_err(fail)?;

    // Crear el `.trashinfo` en exclusiva reserva el nombre, como pide el estándar.
    for attempt in 1..1000 {
        let candidate = if attempt == 1 {
            name.to_string()
        } else {
            format!("{name}.{attempt}")
        };
        let info_path = infos.join(format!("{candidate}.trashinfo"));
        let mut file = match fs::File::create_new(&info_path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(fail(e)),
        };
        let destination = files.join(&candidate);
        let result = file
            .write_all(info.as_bytes())
            .and_then(|()| match fs::symlink_metadata(&destination) {
                Ok(_) => Err(ErrorKind::AlreadyExists.into()),
                Err(_) => fs::rename(&path, &destination),
            });
        return result.map_err(|e| {
            let _ = fs::remove_file(&info_path);
            fail(e)
        });
    }
    Err("La papelera está llena de copias con el mismo nombre".into())
}

#[cfg(target_os = "macos")]
pub(super) fn move_to_trash(path: &Path) -> Result<(), String> {
    // Finder borra al momento lo que está en volúmenes sin papelera, como los
    // de red: solo se le pide mover carpetas del disco del usuario.
    let base = directories::BaseDirs::new().ok_or("No se encontró la carpeta personal")?;
    if !path.starts_with(base.home_dir()) {
        return Err("La carpeta está fuera de la carpeta personal".into());
    }
    let output = std::process::Command::new("osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "tell application \"Finder\" to delete (POSIX file (item 1 of argv) as alias)",
            "-e",
            "end run",
        ])
        .arg(path)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn move_to_trash(path: &Path) -> Result<(), String> {
    windows_trash::delete(path).map_err(|e| e.to_string())
}

#[cfg(windows)]
mod windows_trash {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows::Win32::Foundation::E_ABORT;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
        IBindCtx,
    };
    use windows::Win32::UI::Shell::{
        FOF_ALLOWUNDO, FOF_NO_UI, FOFX_EARLYFAILURE, FileOperation, IFileOperation,
        IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
        SHCreateItemFromParsingName, TSF_DELETE_RECYCLE_IF_POSSIBLE,
    };
    use windows::core::{Error, HRESULT, PCWSTR, Ref, Result, implement};

    pub fn delete(path: &Path) -> Result<()> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let result = (|| {
                let operation: IFileOperation =
                    CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
                operation.SetOperationFlags(FOF_ALLOWUNDO | FOF_NO_UI | FOFX_EARLYFAILURE)?;
                let item: IShellItem =
                    SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None::<&IBindCtx>)?;
                let sink: IFileOperationProgressSink = RecycleOnly.into();
                operation.DeleteItem(&item, &sink)?;
                operation.PerformOperations()?;
                if operation.GetAnyOperationsAborted()?.as_bool() {
                    return Err(Error::from_hresult(E_ABORT));
                }
                Ok(())
            })();
            CoUninitialize();
            result
        }
    }

    /// Windows borra para siempre lo que no cabe en la papelera. Avisa antes de
    /// cada elemento, y sin la marca de reciclaje se aborta.
    #[implement(IFileOperationProgressSink)]
    struct RecycleOnly;

    #[allow(non_snake_case)]
    impl IFileOperationProgressSink_Impl for RecycleOnly_Impl {
        fn StartOperations(&self) -> Result<()> {
            Ok(())
        }
        fn FinishOperations(&self, _: HRESULT) -> Result<()> {
            Ok(())
        }
        fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostRenameItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> Result<()> {
            Ok(())
        }
        fn PostMoveItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
        ) -> Result<()> {
            Ok(())
        }
        fn PostCopyItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
                return Err(Error::from_hresult(E_ABORT));
            }
            Ok(())
        }
        fn PostDeleteItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostNewItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: &PCWSTR,
            _: u32,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> Result<()> {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> Result<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> Result<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> Result<()> {
            Ok(())
        }
    }
}
