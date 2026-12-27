use std::path::Path;

/// Clave local ignorada por git; en CI llega por la variable de entorno.
const CURSEFORGE_KEY_FILE: &str = "../clave api key forge.txt";

fn embed_curseforge_key() {
    println!("cargo:rerun-if-env-changed=CURSEFORGE_API_KEY");
    if std::env::var_os("CURSEFORGE_API_KEY").is_some() || !Path::new(CURSEFORGE_KEY_FILE).exists()
    {
        return;
    }
    println!("cargo:rerun-if-changed={CURSEFORGE_KEY_FILE}");
    let key = std::fs::read_to_string(CURSEFORGE_KEY_FILE)
        .expect("no se pudo leer la clave de CurseForge");
    println!("cargo:rustc-env=CURSEFORGE_API_KEY={}", key.trim());
}

fn main() {
    embed_curseforge_key();
    // El manifest por defecto de tauri-build trae el dependency de Common
    // Controls; se replica y se suma longPathAware para que en Windows las
    // rutas largas del journal de modpack no fallen en MAX_PATH (260).
    let windows = tauri_build::WindowsAttributes::new().app_manifest(
        r##"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"
      />
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>"##,
    );
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("tauri-build falló");
}
