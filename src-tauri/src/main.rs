// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if cubite::crash::is_launcher_child() {
        #[cfg(target_os = "linux")]
        if std::env::var_os("NO_AT_BRIDGE").is_none() {
            // Evita un SIGSEGV en libatk-bridge cuando el bus AT-SPI no responde al
            // arrancar WebKitGTK. NO_AT_BRIDGE=0 reactiva la accesibilidad.
            // TODO: detectar si org.a11y.Bus responde y solo desactivarlo si falla.
            unsafe {
                std::env::set_var("NO_AT_BRIDGE", "1");
            }
        }
        cubite::crash::prepare_launcher_child();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("no se pudo crear el runtime del launcher");
        runtime.block_on(async { cubite::run() });
    } else {
        cubite::crash::run_supervisor();
    }
}
