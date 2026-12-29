use super::launchers::{create_cubic_instance, create_legacy_instance};
use super::*;
use crate::services::container::ContentStorage;
use std::io::Write;
use std::time::Duration;

struct Fixture {
    temp: tempfile::TempDir,
    manager: InstanceManager,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir(temp.path().join("instances")).unwrap();
        std::fs::create_dir(temp.path().join("staging")).unwrap();
        let manager = InstanceManager::detached(temp.path().join("instances"));
        Self { temp, manager }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.temp.path().join(relative)
    }

    fn entries(&self, relative: &str) -> Vec<String> {
        std::fs::read_dir(self.path(relative))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }
}

const PACK_FILES: [(&str, &str); 3] = [
    ("mods/a.jar", "jar"),
    ("config/sub/b.toml", "x = 1"),
    ("options.txt", "fov:1"),
];

fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (relative, content) in files {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
}

fn write_legacy_pack(root: &Path) {
    write_tree(root, &PACK_FILES);
    std::fs::write(
        root.join("pack_info.json"),
        r#"{"name":"Pack","mcVersion":"1.21"}"#,
    )
    .unwrap();
}

async fn assert_imported(handle: &InstanceHandle) {
    let dir = handle.get_instance_dir().await;
    for (relative, content) in PACK_FILES {
        assert_eq!(
            std::fs::read_to_string(dir.join(relative)).unwrap(),
            content,
            "{relative}"
        );
    }
}

#[tokio::test]
async fn importing_from_a_user_folder_keeps_the_source() {
    let fixture = Fixture::new();
    let source = fixture.path("mi carpeta");
    write_legacy_pack(&source);

    let (handle, _) =
        create_legacy_instance(&fixture.manager, &fixture.path("staging"), &source, "Pack")
            .await
            .unwrap();

    assert_imported(&handle).await;
    for (relative, content) in PACK_FILES {
        assert_eq!(
            std::fs::read_to_string(source.join(relative)).unwrap(),
            content,
            "{relative}"
        );
    }
}

#[tokio::test]
async fn importing_from_the_launcher_extraction_moves_the_files() {
    let fixture = Fixture::new();
    let source = fixture.path("staging/extraction");
    write_legacy_pack(&source);

    let (handle, _) =
        create_legacy_instance(&fixture.manager, &fixture.path("staging"), &source, "Pack")
            .await
            .unwrap();

    assert_imported(&handle).await;
    for (relative, _) in PACK_FILES {
        assert!(!source.join(relative).exists(), "{relative}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let instance = handle.get_instance_dir().await;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode(&instance.join("config/sub")), mode(&instance));
    }
}

/// El manifiesto pide un parche que no está: falla después de haber copiado.
#[tokio::test]
async fn a_failure_midway_leaves_no_container_nor_temporaries() {
    let fixture = Fixture::new();
    let staging = fixture.path("staging/extraction");
    write_tree(&staging, &[("minecraft/config/b.toml", "x = 1")]);
    let manifest = serde_json::json!({
        "format_version": 1, "exported_by": "CubicLauncher", "uuid": "u",
        "name": "Pack", "version_id": "1.21", "mc_version": "1.21",
        "loader": "Vanilla", "loader_version": null,
        "min_memory": 512, "max_memory": 2048, "overrides": null,
        "minecraft_jar": { "replacement": null, "mods": [{
            "file": "00000000-0000-0000-0000-000000000000.jar",
            "name": "missing", "enabled": true,
        }]},
    });
    std::fs::write(staging.join("cubic-manifest.json"), manifest.to_string()).unwrap();
    let token = preview::register_preview(staging.clone(), staging.clone());

    let manager = &fixture.manager;
    let result = consume_preview(&token, |dir| async move {
        create_cubic_instance(manager, &dir, "Pack")
            .await
            .map(|_| ())
    })
    .await;

    assert!(result.is_err());
    assert!(!staging.exists());
    let leftovers: Vec<_> = fixture
        .entries("instances")
        .into_iter()
        .filter(|name| name != ".cubic-pending-instance-deletions")
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    // El nombre tampoco queda reservado en el registro.
    manager
        .create_instance(
            "Pack".into(),
            "1.21".into(),
            None,
            ContentStorage::Exclusive,
        )
        .await
        .unwrap();
}

fn write_zip(path: &Path, entries: &[(&str, &str)]) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, content) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

#[tokio::test]
async fn a_rejected_or_cancelled_analysis_leaves_no_temporaries() {
    let fixture = Fixture::new();
    let archive = fixture.path("pack.zip");

    for entries in [
        // Formato desconocido.
        vec![("readme.txt", "hola")],
        // Formato reconocido pero con metadatos inválidos.
        vec![("pack_info.json", "no es json")],
    ] {
        write_zip(&archive, &entries);
        assert!(
            detect_in(fixture.path("staging"), &archive, |_| {})
                .await
                .is_err()
        );
        assert!(fixture.entries("staging").is_empty());
    }

    write_zip(
        &archive,
        &[("Pack/pack_info.json", r#"{"name":"P","mcVersion":"1.21"}"#)],
    );
    let plan = detect_in(fixture.path("staging"), &archive, |_| {})
        .await
        .unwrap();
    assert_eq!(fixture.entries("staging").len(), 1);
    // También cuando el ZIP trae una única carpeta raíz.
    assert!(cancel_preview(&plan.preview_token).await);
    assert!(fixture.entries("staging").is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn stale_cleanup_only_touches_its_own_folders() {
    let fixture = Fixture::new();
    let staging = fixture.path("staging");
    write_tree(
        &staging,
        &[("cubic_instance_import_old/a", "a"), ("ajena/a", "a")],
    );
    write_tree(&fixture.path("usuario"), &[("mundo/level.dat", "d")]);
    std::os::unix::fs::symlink(
        fixture.path("usuario"),
        staging.join("cubic_instance_import_link"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        fixture.path("usuario"),
        staging.join("cubic_instance_import_old/enlace"),
    )
    .unwrap();

    extractor::remove_stale(&staging, Duration::from_secs(3600));
    assert!(staging.join("cubic_instance_import_old").exists());

    extractor::remove_stale(&staging, Duration::ZERO);
    assert!(!staging.join("cubic_instance_import_old").exists());
    assert!(staging.join("ajena/a").exists());
    assert!(staging.join("cubic_instance_import_link").exists());
    assert!(fixture.path("usuario/mundo/level.dat").exists());
}
