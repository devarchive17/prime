// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;

/// Escribe a stdout y al log en disco: en el release de Windows no hay
/// consola (windows_subsystem), así que sin archivo un panic no deja huella.
#[derive(Clone)]
struct TeeWriter(Arc<File>);

impl Write for TeeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _ = io::stdout().write_all(buf);
        (&*self.0).write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stdout().flush()
    }
}

fn open_log() -> Option<Arc<File>> {
    let base = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(".cubic").join("logs");
    std::fs::create_dir_all(&dir).ok()?;
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("launcher.log"))
        .ok()
        .map(Arc::new)
}

#[tokio::main]
async fn main() {
    match open_log() {
        Some(file) => {
            let _ = tracing_subscriber::fmt()
                .with_ansi(false)
                .with_writer(move || TeeWriter(file.clone()))
                .try_init();
        }
        None => tracing_subscriber::fmt().with_ansi(false).init(),
    }
    cubite::run()
}
