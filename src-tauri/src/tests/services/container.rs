use super::model::{ContainerContentEntry, ContentKind, LinkKind, SCHEMA_VERSION};
use super::store::{self, ContentOrigin, InstanceScan, LinkMode};
use super::*;
use crate::services::InstanceHandle;
use crate::services::compute_file_sha1;
use crate::services::instance_manager::data::InstanceData;
use std::path::{Path, PathBuf};

const UUID: &str = "11111111-1111-4111-8111-111111111111";

fn entry() -> ContainerContentEntry {
    ContainerContentEntry {
        id: "a".repeat(40),
        file_name: "sodium.jar".into(),
        kind: ContentKind::Mod,
        enabled: true,
        added_at: 1_700_000_000,
        link_kind: Some(LinkKind::Symlink),
        source_container_id: None,
        broken: false,
        pack_locked: false,
    }
}

fn legacy_json() -> String {
    format!(r#"{{"name":"Pack","version":"1.21","last_played":0,"uuid":"{UUID}"}}"#)
}

#[test]
fn legacy_instance_defaults_to_empty_manifest() {
    let data: InstanceData = serde_json::from_str(&legacy_json()).unwrap();
    assert_eq!(data.content_manifest.schema_version, SCHEMA_VERSION);
    assert!(data.content_manifest.entries.is_empty());
    assert_eq!(
        data.content_manifest.content_storage,
        ContentStorage::Global
    );
    assert!(data.game_dir.is_none());
}

#[test]
fn new_manifests_are_exclusive_and_old_manifests_load_global() {
    assert_eq!(
        InstanceData::new("New".into(), "1.21".into(), None)
            .content_manifest
            .content_storage,
        ContentStorage::Exclusive
    );
    let old: ContainerManifest =
        serde_json::from_str(r#"{"schema_version":1,"entries":[]}"#).unwrap();
    assert_eq!(old.content_storage, ContentStorage::Global);
}

#[test]
fn card_counts_skip_dirs_and_created_at_falls_back_to_instance_file() {
    use crate::services::instance_manager::handle::{count_entries, created_at_of};

    let temp = tempfile::tempdir().unwrap();
    let mods = temp.path().join("mods");
    std::fs::create_dir_all(mods.join("subdir")).unwrap();
    std::fs::write(mods.join("a.jar"), b"a").unwrap();
    std::fs::write(mods.join("b.jar"), b"b").unwrap();
    std::fs::write(mods.join(".mod_cache.crep"), b"cache").unwrap();
    let saves = temp.path().join("saves");
    std::fs::create_dir_all(saves.join("world1")).unwrap();
    std::fs::create_dir_all(saves.join("world2")).unwrap();
    std::fs::write(saves.join("file.txt"), b"x").unwrap();

    assert_eq!(count_entries(&mods, false), 2);
    assert_eq!(count_entries(&saves, true), 2);

    let mut locked = entry();
    locked.pack_locked = true;
    let json = serde_json::to_value(&locked).unwrap();
    assert_eq!(json["packLocked"], true);
    assert_eq!(count_entries(&temp.path().join("missing"), false), 0);

    let instance_dir = temp.path().join("inst");
    std::fs::create_dir_all(&instance_dir).unwrap();
    std::fs::write(instance_dir.join("instance.cub"), b"{}").unwrap();
    assert!(created_at_of(0, &instance_dir) > 0);
    assert_eq!(created_at_of(42, &instance_dir), 42);
    assert_eq!(created_at_of(0, &temp.path().join("empty")), 0);
}

#[test]
fn manifest_roundtrips_inside_instance_cub() {
    let mut data = InstanceData::new("Pack".into(), "1.21".into(), None);
    data.content_manifest.entries.push(entry());

    let json = serde_json::to_string(&data).unwrap();
    let back: InstanceData = serde_json::from_str(&json).unwrap();
    assert_eq!(back.content_manifest, data.content_manifest);
}

#[test]
fn manifest_normalizes_ids_and_rejects_bad_ones() {
    let mut content = entry();
    content.id = "A".repeat(40);
    let mut manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Global,
        shared_with_others: false,
        entries: vec![content],
    };
    manifest.validate().unwrap();
    assert_eq!(manifest.entries[0].id, "a".repeat(40));

    for bad in ["abc".to_string(), "z".repeat(40)] {
        manifest.entries[0].id = bad.clone();
        assert!(manifest.validate().is_err(), "id {bad:?}");
    }
}

#[test]
fn manifest_rejects_escaping_file_names() {
    let mut content = entry();
    assert!(content.validate().is_ok());

    for bad in [
        "../evil.jar",
        "/abs/evil.jar",
        "",
        "mods/evil.jar",
        "evil.jar\0",
    ] {
        content.file_name = bad.into();
        assert!(content.validate().is_err(), "file_name {bad:?}");
    }
}

#[test]
fn game_dir_requires_absolute_non_root_path() {
    assert!(validate_game_dir(&std::env::temp_dir().join("papi-game")).is_ok());
    assert!(validate_game_dir(Path::new("relative/game")).is_err());
    assert!(validate_game_dir(&std::env::temp_dir().join("..").join("other")).is_err());
}

#[cfg(unix)]
#[test]
fn game_dir_rejects_filesystem_root() {
    assert!(validate_game_dir(Path::new("/")).is_err());
}

#[tokio::test]
async fn manifest_and_game_dir_persist_atomically() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("Pack");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("instance.cub"), legacy_json()).unwrap();

    let mut data = InstanceData::load_from(root.path(), "Pack").await.unwrap();
    let game_dir = root.path().join("game");
    data.game_dir = Some(game_dir.clone());
    data.content_manifest.entries.push(entry());
    data.dirty = true;
    data.save().await.unwrap();

    let loaded = InstanceData::load_from(root.path(), "Pack").await.unwrap();
    assert_eq!(loaded.game_dir.as_deref(), Some(game_dir.as_path()));
    assert_eq!(loaded.content_manifest, data.content_manifest);
}

#[tokio::test]
async fn invalid_game_dir_on_disk_is_dropped() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("Pack");
    std::fs::create_dir(&folder).unwrap();
    let poisoned = format!(
        r#"{{"name":"Pack","version":"1.21","last_played":0,"uuid":"{UUID}","game_dir":"relative/game"}}"#
    );
    std::fs::write(folder.join("instance.cub"), poisoned).unwrap();

    let data = InstanceData::load_from(root.path(), "Pack").await.unwrap();
    assert!(data.game_dir.is_none());
    assert_eq!(data.get_game_dir(), folder);
}

#[tokio::test]
async fn save_refuses_an_invalid_game_dir() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("Pack");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("instance.cub"), legacy_json()).unwrap();

    let mut data = InstanceData::load_from(root.path(), "Pack").await.unwrap();
    data.game_dir = Some(PathBuf::from("relative/game"));
    data.dirty = true;
    assert!(data.save().await.is_err());
}

#[tokio::test]
async fn summary_reports_game_dir_and_content_count() {
    let mut data = InstanceData::new("Pack".into(), "1.21".into(), None);
    data.content_manifest.entries.push(entry());
    let handle = InstanceHandle::new(data);

    let summary = ContainerSummary::from_handle(&handle).await;
    assert_eq!(&*summary.name, "Pack");
    assert_eq!(&*summary.version_id, "1.21");
    assert_eq!(summary.game_dir, handle.get_instance_dir().await);
    assert_eq!(summary.content_count, 1);
}

#[test]
fn link_or_copy_uses_links_and_falls_back_to_atomic_copy() {
    let temp = tempfile::tempdir().unwrap();
    let blob = temp.path().join("blob.jar");
    std::fs::write(&blob, b"content").unwrap();

    let linked = temp.path().join("linked.jar");
    let kind = store::link_or_copy(&blob, &linked).unwrap();
    assert_eq!(std::fs::read(&linked).unwrap(), b"content");
    #[cfg(unix)]
    {
        assert_eq!(kind, LinkKind::Symlink);
        assert_eq!(std::fs::read_link(&linked).unwrap(), blob);
    }
    #[cfg(windows)]
    {
        assert_ne!(kind, LinkKind::Symlink, "Windows no crea symlinks");
        assert!(matches!(kind, LinkKind::Hardlink | LinkKind::Copy));
    }

    // Sin estrategia de enlace disponible (otro volumen o FS sin hardlinks)
    // cae a una copia atómica.
    let copy_target = temp.path().join("copia con espacios ñ.jar");
    let kind = store::link_or_copy_with(&blob, &copy_target, |_, _| None).unwrap();
    assert_eq!(kind, LinkKind::Copy);
    assert_eq!(std::fs::read(&copy_target).unwrap(), b"content");

    // Publicar sobre un destino existente falla sin sobrescribirlo.
    let existing = temp.path().join("existing.jar");
    std::fs::write(&existing, b"keep").unwrap();
    assert!(store::copy_atomic(&blob, &existing).is_err());
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep");
}

#[test]
fn content_paths_with_spaces_and_accents_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("store con espacios ñ");
    let game_dir = temp.path().join("Instancia Ñandú");
    let source = temp.path().join("mod ñandú.jar");
    std::fs::write(&source, b"mod-bytes").unwrap();

    let entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "Sodio Ñandú ++.jar".into(),
        LinkMode::Native,
    )
    .unwrap();
    let target = game_dir.join("mods").join("Sodio Ñandú ++.jar");
    assert_eq!(std::fs::read(&target).unwrap(), b"mod-bytes");

    let warnings = store::deploy(&game_dir, "1.21", &root, std::slice::from_ref(&entry)).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(std::fs::read(&target).unwrap(), b"mod-bytes");

    store::remove_entry(&game_dir, "1.21", &root, &entry).unwrap();
    assert!(!target.exists());
    let blob = store::blob_path(&root, ContentKind::Mod, &entry.id, &entry.file_name).unwrap();
    assert!(blob.is_file(), "el blob del store no se borra");
}

#[cfg(windows)]
#[test]
fn remove_entry_unlinks_a_world_junction_without_touching_the_blob() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game con espacios ñ");
    let source = make_world(&temp.path().join("origen ñ"));
    let entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::World,
        "Mi mundo ñ".into(),
        LinkMode::Native,
    )
    .unwrap();
    let copy = game_dir.join("saves").join("Mi mundo ñ");
    let blob = root.join("world").join(&entry.id);
    std::fs::remove_dir_all(&copy).unwrap();
    let created = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&copy)
        .arg(&blob)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !created {
        eprintln!("skipping Windows junction test: mklink /J unavailable");
        return;
    }

    store::remove_entry(&game_dir, "1.21", &root, &entry).unwrap();

    assert!(std::fs::symlink_metadata(&copy).is_err());
    assert_eq!(std::fs::read(blob.join("data.txt")).unwrap(), b"original");
    assert!(blob.join("level.dat").is_file());
}

#[test]
fn hardlink_remove_only_unlinks_the_shared_inode() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"mod-bytes").unwrap();
    let id = compute_file_sha1(&source).unwrap();

    let blob = root.join("mods").join(format!("{id}.jar"));
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, b"mod-bytes").unwrap();
    let target = game_dir.join("mods").join("sodium.jar");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::hard_link(&blob, &target).unwrap();
    let entry = ContainerContentEntry {
        id,
        file_name: "sodium.jar".into(),
        kind: ContentKind::Mod,
        enabled: true,
        added_at: 1,
        link_kind: Some(LinkKind::Hardlink),
        source_container_id: None,
        broken: false,
        pack_locked: false,
    };

    store::remove_entry(&game_dir, "1.21", &root, &entry).unwrap();
    assert!(!target.exists());
    assert!(blob.is_file());
    assert_eq!(std::fs::read(&blob).unwrap(), b"mod-bytes");
}

#[test]
fn add_and_remove_keep_the_blob() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"mod-bytes").unwrap();

    let entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "sodium.jar".into(),
        LinkMode::Copy,
    )
    .unwrap();
    assert_eq!(entry.link_kind, Some(LinkKind::Copy));

    let target = game_dir.join("mods").join("sodium.jar");
    let blob = root.join("mods").join(format!("{}.jar", entry.id));
    assert_eq!(std::fs::read(&target).unwrap(), b"mod-bytes");
    assert!(blob.is_file());

    store::remove_entry(&game_dir, "1.21", &root, &entry).unwrap();
    assert!(!target.exists());
    assert!(blob.is_file(), "el blob del store no se borra");
}

#[cfg(unix)]
#[test]
fn remove_only_unlinks_the_symlink_and_keeps_the_blob() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"mod-bytes").unwrap();

    let entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "sodium.jar".into(),
        LinkMode::Native,
    )
    .unwrap();
    assert_eq!(entry.link_kind, Some(LinkKind::Symlink));

    let target = game_dir.join("mods").join("sodium.jar");
    let blob = root.join("mods").join(format!("{}.jar", entry.id));
    store::remove_entry(&game_dir, "1.21", &root, &entry).unwrap();
    assert!(!target.exists());
    assert!(blob.is_file(), "el destino del enlace no se toca");
}

#[test]
fn add_rejects_a_collision_and_never_overwrites() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let existing = game_dir.join("mods").join("sodium.jar");
    std::fs::create_dir_all(existing.parent().unwrap()).unwrap();
    std::fs::write(&existing, b"user-file").unwrap();

    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"new-mod").unwrap();

    let result = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "sodium.jar".into(),
        LinkMode::Native,
    );
    assert!(result.is_err());
    assert_eq!(std::fs::read(&existing).unwrap(), b"user-file");
}

#[test]
fn remove_refuses_a_file_that_changed() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"mod-bytes").unwrap();

    let entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "sodium.jar".into(),
        LinkMode::Copy,
    )
    .unwrap();
    let target = game_dir.join("mods").join("sodium.jar");
    std::fs::write(&target, b"user-edit").unwrap();

    assert!(store::remove_entry(&game_dir, "1.21", &root, &entry).is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"user-edit");
}

#[test]
fn an_existing_blob_is_not_rewritten() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"mod-bytes").unwrap();
    let id = compute_file_sha1(&source).unwrap();

    let blob = root.join("mods").join(format!("{id}.jar"));
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, b"other-bytes").unwrap();

    let result = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "sodium.jar".into(),
        LinkMode::Native,
    );
    assert!(result.is_err());
    assert_eq!(std::fs::read(&blob).unwrap(), b"other-bytes");
}

#[test]
fn deploy_removes_a_disabled_entry_but_keeps_the_blob() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"mod-bytes").unwrap();

    let mut entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "sodium.jar".into(),
        LinkMode::Copy,
    )
    .unwrap();
    entry.enabled = false;

    let warnings = store::deploy(&game_dir, "1.21", &root, &[entry.clone()]).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(!game_dir.join("mods").join("sodium.jar").exists());
    let blob = root.join("mods").join(format!("{}.jar", entry.id));
    assert!(blob.is_file(), "el blob no se borra al deshabilitar");
}

#[test]
fn deploy_recreates_a_missing_link() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"mod-bytes").unwrap();

    let entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "sodium.jar".into(),
        LinkMode::Copy,
    )
    .unwrap();
    let target = game_dir.join("mods").join("sodium.jar");
    std::fs::remove_file(&target).unwrap();

    let warnings = store::deploy(&game_dir, "1.21", &root, std::slice::from_ref(&entry)).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(std::fs::read(&target).unwrap(), b"mod-bytes");
}

#[cfg(unix)]
#[test]
fn deploy_warns_when_a_symlink_is_broken() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"mod-bytes").unwrap();

    let entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "sodium.jar".into(),
        LinkMode::Native,
    )
    .unwrap();
    let target = game_dir.join("mods").join("sodium.jar");
    std::fs::remove_file(root.join("mods").join(format!("{}.jar", entry.id))).unwrap();

    let warnings = store::deploy(&game_dir, "1.21", &root, std::slice::from_ref(&entry)).unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("Falta el blob"));
    assert!(
        std::fs::symlink_metadata(&target)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn deploy_leaves_a_loose_legacy_file_intact() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let legacy = game_dir.join("mods").join("legacy.jar");
    std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    std::fs::write(&legacy, b"legacy-mod").unwrap();

    let warnings = store::deploy(&game_dir, "1.21", &root, &[]).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(std::fs::read(&legacy).unwrap(), b"legacy-mod");
}

#[test]
fn scan_available_dedups_by_sha1_and_flags_loose_files_as_legacy() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let shared = b"shared-mod";
    let shared_source = temp.path().join("shared.jar");
    std::fs::write(&shared_source, shared).unwrap();
    let shared_id = compute_file_sha1(&shared_source).unwrap();

    let blob = root.join("mods").join(format!("{shared_id}.jar"));
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, shared).unwrap();

    std::fs::create_dir_all(game_dir.join("mods")).unwrap();
    std::fs::write(game_dir.join("mods").join("managed.jar"), shared).unwrap();
    std::fs::write(game_dir.join("mods").join("legacy.jar"), b"legacy-mod").unwrap();

    let manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Global,
        shared_with_others: false,
        entries: vec![ContainerContentEntry {
            id: shared_id.clone(),
            file_name: "managed.jar".into(),
            kind: ContentKind::Mod,
            enabled: true,
            added_at: 1,
            link_kind: Some(LinkKind::Copy),
            source_container_id: None,
            broken: false,
            pack_locked: false,
        }],
    };
    let instances = vec![InstanceScan {
        id: UUID.into(),
        name: "Pack".into(),
        game_dir,
        version: "1.21".into(),
        manifest,
    }];

    let found = store::scan_available(&root, instances);
    assert_eq!(found.len(), 2, "{found:?}");

    let store_entry = found.iter().find(|c| c.id == shared_id).unwrap();
    assert_eq!(store_entry.origin, ContentOrigin::Store);
    assert!(!store_entry.legacy);
    assert_eq!(store_entry.file_name, "managed.jar");

    let legacy = found.iter().find(|c| c.file_name == "legacy.jar").unwrap();
    assert!(legacy.legacy);
    assert_eq!(legacy.origin, ContentOrigin::Instance);
    assert_eq!(legacy.instance_id.as_deref(), Some(UUID));
}

#[test]
fn available_content_serializes_with_camel_case_keys_for_the_frontend() {
    let item = store::AvailableContent {
        id: "a".repeat(40),
        file_name: "legacy.jar".into(),
        kind: ContentKind::Mod,
        size: 3,
        origin: ContentOrigin::Instance,
        instance_id: Some(UUID.into()),
        instance_name: Some("Pack".into()),
        legacy: true,
        exclusive: false,
        shared: false,
        path: PathBuf::from("/tmp/legacy.jar"),
    };
    let json: serde_json::Value =
        serde_json::to_value(&item).expect("available content must serialize");
    assert_eq!(json["fileName"], "legacy.jar");
    assert_eq!(json["instanceId"], UUID);
    assert_eq!(json["instanceName"], "Pack");
    assert!(json.get("file_name").is_none(), "{json}");
}

#[cfg(unix)]
#[test]
fn scan_available_ignores_instance_links_into_the_store() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"shared-mod").unwrap();
    let id = compute_file_sha1(&source).unwrap();

    let blob = root.join("mods").join(format!("{id}.jar"));
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, b"shared-mod").unwrap();
    std::fs::create_dir_all(game_dir.join("mods")).unwrap();
    std::os::unix::fs::symlink(&blob, game_dir.join("mods").join("linked.jar")).unwrap();

    let instances = vec![InstanceScan {
        id: UUID.into(),
        name: "Pack".into(),
        game_dir,
        version: "1.21".into(),
        manifest: ContainerManifest::default(),
    }];
    let found = store::scan_available(&root, instances);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].origin, ContentOrigin::Store);
}

#[test]
fn a_single_game_dir_prefers_the_configured_one() {
    let mut data = InstanceData::new("Pack".into(), "1.21".into(), None);
    assert_eq!(data.get_game_dir(), data.get_instance_dir());

    data.game_dir = Some(PathBuf::from("/games/custom"));
    assert_eq!(data.get_game_dir(), PathBuf::from("/games/custom"));
}

#[test]
fn deploy_uses_the_configured_game_dir() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let custom_dir = temp.path().join("custom-game");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"mod-bytes").unwrap();

    let mut data = InstanceData::new("Pack".into(), "1.21".into(), None);
    data.game_dir = Some(custom_dir.clone());
    let game_dir = data.get_game_dir();

    let entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "sodium.jar".into(),
        LinkMode::Copy,
    )
    .unwrap();
    let warnings = store::deploy(&game_dir, "1.21", &root, &[entry]).unwrap();

    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(custom_dir.join("mods").join("sodium.jar").is_file());
    assert!(!data.get_instance_dir().join("mods").exists());
}

#[test]
fn deploy_without_a_manifest_does_not_touch_the_game_dir() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");

    let warnings = store::deploy(&game_dir, "1.21", &root, &[]).unwrap();
    assert!(warnings.is_empty());
    assert!(!game_dir.join("mods").exists());
}

#[test]
fn importing_a_legacy_file_from_the_same_instance_keeps_it_in_place() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let legacy = game_dir.join("mods").join("legacy.jar");
    std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    std::fs::write(&legacy, b"legacy-mod").unwrap();

    let added = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &legacy,
        ContentKind::Mod,
        "legacy.jar".into(),
        LinkMode::Copy,
    )
    .unwrap();

    assert_eq!(added.link_kind, Some(LinkKind::Copy));
    assert_eq!(std::fs::read(&legacy).unwrap(), b"legacy-mod");
    let blob = store::blob_path(&root, ContentKind::Mod, &added.id, "legacy.jar").unwrap();
    assert!(blob.is_file());
}

#[tokio::test]
async fn deploy_patches_options_txt_in_the_configured_game_dir() {
    let temp = tempfile::tempdir().unwrap();
    let custom_dir = temp.path().join("custom-game");
    std::fs::create_dir_all(&custom_dir).unwrap();
    std::fs::write(custom_dir.join("options.txt"), "fov:0.5\n").unwrap();

    let mut data = InstanceData::new("Pack".into(), "1.21".into(), None);
    data.game_dir = Some(custom_dir.clone());
    data.content_manifest.entries.push(ContainerContentEntry {
        id: "a".repeat(40),
        file_name: "pack.zip".into(),
        kind: ContentKind::ResourcePack,
        enabled: true,
        added_at: 1,
        link_kind: None,
        source_container_id: None,
        broken: false,
        pack_locked: false,
    });
    let handle = InstanceHandle::new(data);
    let game_dir = handle.get_game_dir().await;

    let warnings = ContainerManager::deploy(&handle, game_dir).await.unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");

    let patched = std::fs::read_to_string(custom_dir.join("options.txt")).unwrap();
    assert!(patched.contains("file/pack.zip"), "{patched}");
    assert!(!handle.get_instance_dir().await.join("options.txt").exists());
}

#[test]
fn download_publishes_to_the_global_store_and_links_the_container() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let target = game_dir.join("mods").join("sodium.jar");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, b"mod-bytes").unwrap();

    let downloaded_mtime = std::fs::metadata(&target).unwrap().modified().unwrap();
    let entry = store::publish_download(
        &game_dir,
        "1.21",
        &root,
        ContentKind::Mod,
        "sodium.jar",
        ContentStorage::Global,
    )
    .unwrap();
    assert!(matches!(
        entry.link_kind,
        Some(LinkKind::Symlink | LinkKind::Hardlink)
    ));
    let blob = root.join("mods").join(format!("{}.jar", entry.id));
    assert_eq!(
        std::fs::read(&blob).unwrap(),
        b"mod-bytes",
        "blob global publicado"
    );
    assert_eq!(
        std::fs::metadata(&blob).unwrap().modified().unwrap(),
        downloaded_mtime,
        "el blob conserva la mtime de la descarga"
    );
    assert_eq!(std::fs::read(&target).unwrap(), b"mod-bytes");
    let sidecar = PathBuf::from(format!("{}.name", blob.display()));
    assert_eq!(std::fs::read_to_string(&sidecar).unwrap(), "sodium.jar");
    let found = store::scan_available(&root, vec![]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        found[0].file_name, "sodium.jar",
        "se muestra el nombre real, no el sha1"
    );

    // Descargar lo mismo otra vez no reescribe el blob existente.
    let other_game = temp.path().join("other-game");
    let other_target = other_game.join("mods").join("sodium.jar");
    std::fs::create_dir_all(other_target.parent().unwrap()).unwrap();
    std::fs::write(&other_target, b"mod-bytes").unwrap();
    let again = store::publish_download(
        &other_game,
        "1.21",
        &root,
        ContentKind::Mod,
        "sodium.jar",
        ContentStorage::Global,
    )
    .unwrap();
    assert_eq!(again.id, entry.id);
    assert!(matches!(
        again.link_kind,
        Some(LinkKind::Symlink | LinkKind::Hardlink)
    ));
    assert_eq!(std::fs::read(&other_target).unwrap(), b"mod-bytes");
    assert_eq!(std::fs::read(&blob).unwrap(), b"mod-bytes");
}

#[test]
fn legacy_local_entries_load_and_are_left_untouched() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let target = game_dir.join("mods").join("local.jar");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, b"local-bytes").unwrap();
    let id = compute_file_sha1(&target).unwrap();

    // Manifiesto de una versión previa, con linkKind "local".
    let json = format!(
        r#"{{"schema_version":1,"entries":[{{"id":"{id}","fileName":"local.jar","kind":"mod","enabled":true,"addedAt":1,"linkKind":"local"}}]}}"#
    );
    let manifest: ContainerManifest = serde_json::from_str(&json).unwrap();
    assert_eq!(manifest.entries[0].link_kind, Some(LinkKind::Legacy));

    let warnings = store::deploy(&game_dir, "1.21", &root, &manifest.entries).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        std::fs::read(&target).unwrap(),
        b"local-bytes",
        "deploy no toca el archivo"
    );

    // Quitar la entrada del manifiesto tampoco borra el archivo suelto.
    assert!(!store::remove_entry(&game_dir, "1.21", &root, &manifest.entries[0]).unwrap());
    assert_eq!(std::fs::read(&target).unwrap(), b"local-bytes");

    std::fs::remove_file(&target).unwrap();
    let warnings = store::deploy(&game_dir, "1.21", &root, &manifest.entries).unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
}

fn make_world(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("level.dat"), b"level-bytes").unwrap();
    std::fs::write(dir.join("data.txt"), b"original").unwrap();
    dir.to_path_buf()
}

#[test]
fn world_add_copies_independently_and_remove_keeps_the_base() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = make_world(&temp.path().join("src-world"));

    let entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::World,
        "Mi mundo".into(),
        LinkMode::Native,
    )
    .unwrap();
    assert_eq!(entry.kind, ContentKind::World);
    assert_eq!(entry.link_kind, Some(LinkKind::Copy));

    let copy = game_dir.join("saves").join("Mi mundo");
    let blob = root.join("world").join(&entry.id);
    assert_eq!(std::fs::read(copy.join("data.txt")).unwrap(), b"original");
    assert!(blob.join("level.dat").is_file());

    // Jugar la copia no toca la base global.
    std::fs::write(copy.join("data.txt"), b"played").unwrap();
    assert_eq!(std::fs::read(blob.join("data.txt")).unwrap(), b"original");

    // Quitar del contenedor borra solo la copia local.
    store::remove_entry(&game_dir, "1.21", &root, &entry).unwrap();
    assert!(!copy.exists());
    assert!(blob.is_dir(), "la base global no se borra");

    // Re-agregarlo copia la base otra vez, independiente.
    let again = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &blob,
        ContentKind::World,
        "Mi mundo".into(),
        LinkMode::Native,
    )
    .unwrap();
    assert_eq!(again.id, entry.id);
    assert_eq!(std::fs::read(copy.join("data.txt")).unwrap(), b"original");
}

#[test]
fn world_deploy_toggle_stashes_and_restores_the_same_copy() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = make_world(&temp.path().join("src-world"));
    let mut entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::World,
        "Mi mundo".into(),
        LinkMode::Native,
    )
    .unwrap();

    let copy = game_dir.join("saves").join("Mi mundo");
    std::fs::write(copy.join("progress.txt"), b"farmed diamonds").unwrap();

    entry.enabled = false;
    let warnings = store::deploy(&game_dir, "1.21", &root, std::slice::from_ref(&entry)).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(!copy.exists(), "desactivado sale de saves/");
    let stash = store::world_stash_path(&game_dir, "Mi mundo").unwrap();
    assert_eq!(
        std::fs::read(stash.join("progress.txt")).unwrap(),
        b"farmed diamonds"
    );

    entry.enabled = true;
    let warnings = store::deploy(&game_dir, "1.21", &root, std::slice::from_ref(&entry)).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        std::fs::read(copy.join("progress.txt")).unwrap(),
        b"farmed diamonds",
        "el progreso de este contenedor se conserva"
    );
    assert!(!stash.exists());
}

#[test]
fn world_deploy_recopies_from_the_base_when_the_local_copy_is_gone() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = make_world(&temp.path().join("src-world"));
    let entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::World,
        "Mi mundo".into(),
        LinkMode::Native,
    )
    .unwrap();

    let copy = game_dir.join("saves").join("Mi mundo");
    std::fs::remove_dir_all(&copy).unwrap();

    let warnings = store::deploy(&game_dir, "1.21", &root, std::slice::from_ref(&entry)).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(std::fs::read(copy.join("data.txt")).unwrap(), b"original");
}

#[test]
fn world_add_rejects_a_name_collision_without_overwriting() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let existing = make_world(&game_dir.join("saves").join("Mi mundo"));
    let source = temp.path().join("other-world");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join("level.dat"), b"other-level").unwrap();

    let result = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::World,
        "Mi mundo".into(),
        LinkMode::Native,
    );
    assert!(result.is_err());
    assert_eq!(
        std::fs::read(existing.join("data.txt")).unwrap(),
        b"original"
    );
}

#[test]
fn scan_available_lists_store_worlds_with_their_sidecar_name() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let source = make_world(&temp.path().join("src-world"));

    let id = store::publish_world(&root, &source, "Nombre visible").unwrap();
    // Publicar lo mismo otra vez no reescribe la base.
    std::fs::write(source.join("data.txt"), b"changed").unwrap();
    assert_eq!(
        store::publish_world(&root, &source, "Otro nombre").unwrap(),
        id
    );
    assert_eq!(
        std::fs::read(root.join("world").join(&id).join("data.txt")).unwrap(),
        b"original"
    );

    let found = store::scan_available(&root, vec![]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, ContentKind::World);
    assert_eq!(found[0].id, id);
    assert_eq!(found[0].file_name, "Nombre visible");
    assert_eq!(found[0].origin, ContentOrigin::Store);
}

fn pack_state(
    locked: bool,
    needs_inventory: bool,
    files: &[&str],
) -> crate::services::modpack::PackState {
    crate::services::modpack::PackState {
        schema_version: 1,
        source: "local".into(),
        project_id: None,
        version_id: None,
        name: "Pack".into(),
        author: None,
        icon_url: None,
        version: "1.0".into(),
        game_version: "1.21".into(),
        locked,
        files: files
            .iter()
            .map(|f| {
                (
                    (*f).to_string(),
                    crate::services::modpack::PackFile {
                        sha1: String::new(),
                        downloads: Vec::new(),
                        size: 0,
                    },
                )
            })
            .collect(),
        identities: Default::default(),
        needs_inventory,
        provenance: Default::default(),
    }
}

#[test]
fn adopt_pack_files_only_adopts_pack_files_and_leaves_loose_files() {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path().join("game");
    let root = temp.path().join("store");
    for (dir, name) in [
        ("mods", "pack.jar"),
        ("mods", "user.jar"),
        ("resourcepacks", "pack.zip"),
        ("shaderpacks", "sh.zip"),
    ] {
        let folder = game.join(dir);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(name), b"data").unwrap();
    }
    let pack_files: std::collections::BTreeSet<String> = [
        "mods/Pack.jar",
        "resourcepacks/pack.zip",
        "shaderpacks/sh.zip",
        "config/pack.toml",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    let (entries, warnings) = super::transfer::adopt_pack_files_with_progress(
        &game,
        "1.21",
        &root,
        ContentStorage::Global,
        &pack_files,
        &|_, _| {},
    );

    assert!(warnings.is_empty(), "{warnings:?}");
    let mut names: Vec<String> = entries
        .iter()
        .map(|e| format!("{:?}/{}", e.kind, e.file_name))
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "Mod/pack.jar".to_string(),
            "ResourcePack/pack.zip".to_string(),
            "ShaderPack/sh.zip".to_string(),
        ]
    );
    // decisión a): el archivo suelto queda en su sitio; solo se publica el blob.
    assert!(game.join("mods/pack.jar").is_file());
    assert!(game.join("mods/user.jar").is_file());
}

#[test]
fn merge_adopted_entries_is_idempotent_by_kind_and_file_name_even_if_sha_changes() {
    let mut manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Global,
        shared_with_others: false,
        entries: vec![entry()],
    };
    let mut updated = entry();
    updated.id = "b".repeat(40);
    updated.file_name = "Sodium.jar".into();

    let added = super::manager::merge_adopted_entries(&mut manifest, vec![updated]);

    assert_eq!(added, 0);
    assert_eq!(manifest.entries.len(), 1);
    assert_eq!(manifest.entries[0].id, "a".repeat(40));
}

#[test]
fn protected_change_detection_uses_backend_state_not_frontend_pack_locked() {
    let state = pack_state(true, false, &["mods/sodium.jar"]);
    let prev = vec![entry()];
    // El frontend forja pack_locked=false y desactiva: igual debe rechazarse.
    let mut forged = entry();
    forged.enabled = false;
    forged.pack_locked = false;
    let err = super::manager::protected_change_error(&prev, &[forged], Some(&state), "1.21");
    assert!(err.is_some(), "toggle protegido no rechazado");
    // Borrada completa también es cambio protegido.
    assert!(super::manager::protected_change_error(&prev, &[], Some(&state), "1.21").is_some());
    // Cambiar el sha (p. ej. tras update) vía set_manifest también se rechaza.
    let mut new_sha = entry();
    new_sha.id = "c".repeat(40);
    assert!(
        super::manager::protected_change_error(&prev, &[new_sha], Some(&state), "1.21").is_some()
    );

    // Desbloqueado: el backend manda y el flag del frontend no bloquea.
    let unlocked = pack_state(false, false, &["mods/sodium.jar"]);
    let mut forged_locked = entry();
    forged_locked.enabled = false;
    forged_locked.pack_locked = true;
    assert!(
        super::manager::protected_change_error(&prev, &[forged_locked], Some(&unlocked), "1.21")
            .is_none()
    );

    // Entrada ajena al pack: sin restricción.
    let mut user = entry();
    user.file_name = "user.jar".into();
    let mut user_off = entry();
    user_off.file_name = "user.jar".into();
    user_off.enabled = false;
    assert!(
        super::manager::protected_change_error(&[user], &[user_off], Some(&state), "1.21")
            .is_none()
    );
}

fn adopt_fixture(
    temp: &tempfile::TempDir,
    state: crate::services::modpack::PackState,
) -> (InstanceHandle, PathBuf) {
    let mut data = InstanceData::new("Pack".into(), "1.21".into(), None);
    data.instance_root = temp.path().to_path_buf();
    let instance_dir = data.get_instance_dir();
    for (dir, name) in [("mods", "pack.jar"), ("resourcepacks", "pack.zip")] {
        let folder = instance_dir.join(dir);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(name), b"data").unwrap();
    }
    crate::services::modpack::save(&instance_dir, &state).unwrap();
    (InstanceHandle::new(data), instance_dir)
}

#[tokio::test]
async fn adopt_on_unlock_populates_manifest_and_is_idempotent() {
    let temp = tempfile::tempdir().unwrap();
    let store_root = temp.path().join("store");
    let state = pack_state(false, false, &["mods/pack.jar", "resourcepacks/pack.zip"]);
    let (handle, _dir) = adopt_fixture(&temp, state);
    let guard = handle.try_lock_files().unwrap();

    let (added, warnings) = ContainerManager::adopt_pack_content_at(&handle, &guard, &store_root)
        .await
        .unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(added, 2);
    assert_eq!(handle.get_content_manifest().await.entries.len(), 2);

    // Segundo desbloqueo: no duplica aunque el sha difiera tras un update.
    let (added, _) = ContainerManager::adopt_pack_content_at(&handle, &guard, &store_root)
        .await
        .unwrap();
    assert_eq!(added, 0);
    assert_eq!(handle.get_content_manifest().await.entries.len(), 2);
}

#[tokio::test]
async fn failed_adoption_on_unlock_leaves_pack_locked() {
    let temp = tempfile::tempdir().unwrap();
    let store_root = temp.path().join("store");
    let state = pack_state(true, true, &[]);
    let (handle, dir) = adopt_fixture(&temp, state);
    let guard = handle.try_lock_files().unwrap();

    let err = ContainerManager::set_pack_locked_at(&handle, &guard, false, &store_root)
        .await
        .unwrap_err();
    assert!(err.contains("versión original"), "{err}");

    let saved = crate::services::modpack::load(&dir).unwrap().unwrap();
    assert!(saved.locked);
    assert!(handle.get_content_manifest().await.entries.is_empty());
}

#[tokio::test]
async fn unlock_adopts_then_saves_unlocked() {
    let temp = tempfile::tempdir().unwrap();
    let store_root = temp.path().join("store");
    let state = pack_state(true, false, &["mods/pack.jar"]);
    let (handle, dir) = adopt_fixture(&temp, state);
    let guard = handle.try_lock_files().unwrap();

    let saved = ContainerManager::set_pack_locked_at(&handle, &guard, false, &store_root)
        .await
        .unwrap();
    assert!(!saved.locked);
    assert!(
        !crate::services::modpack::load(&dir)
            .unwrap()
            .unwrap()
            .locked
    );
    assert_eq!(handle.get_content_manifest().await.entries.len(), 1);
}

#[tokio::test]
async fn adopt_on_unlock_with_missing_inventory_and_no_version_errors_without_adopting() {
    let temp = tempfile::tempdir().unwrap();
    let store_root = temp.path().join("store");
    let state = pack_state(false, true, &[]);
    let (handle, _dir) = adopt_fixture(&temp, state);
    let guard = handle.try_lock_files().unwrap();

    let err = ContainerManager::adopt_pack_content_at(&handle, &guard, &store_root)
        .await
        .unwrap_err();
    assert!(err.contains("versión original"), "{err}");
    assert!(handle.get_content_manifest().await.entries.is_empty());
}

#[tokio::test]
async fn prepare_pack_state_without_version_fails_clearly_when_inventory_is_missing() {
    let temp = tempfile::tempdir().unwrap();
    let state = pack_state(true, true, &[]);
    let err = super::manager::prepare_pack_state(temp.path(), state)
        .await
        .unwrap_err();
    assert!(err.contains("versión original"), "{err}");

    // Sin inventario pendiente no toca la red ni el disco de packs.
    let state = pack_state(true, false, &["mods/sodium.jar"]);
    let prepared = super::manager::prepare_pack_state(temp.path(), state)
        .await
        .unwrap();
    assert!(!prepared.needs_inventory);
    assert!(prepared.locked);
}

fn copy_fixture(
    temp: &tempfile::TempDir,
) -> (PathBuf, PathBuf, PathBuf, ContainerContentEntry, PathBuf) {
    let root = temp.path().join("store");
    let game_dir = temp.path().join("game");
    let cache = temp.path().join("cache").join("sha1.crep");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"mod-bytes").unwrap();
    let entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "sodium.jar".into(),
        LinkMode::Copy,
    )
    .unwrap();
    let target = game_dir.join("mods").join("sodium.jar");
    (root, game_dir, cache, entry, target)
}

#[test]
fn sha1_cache_reuses_verified_hash_and_invalidates_on_changes() {
    let temp = tempfile::tempdir().unwrap();
    let (root, game_dir, cache_path, entry, target) = copy_fixture(&temp);
    let warnings = store::deploy_with_cache(
        &game_dir,
        "1.21",
        &root,
        std::slice::from_ref(&entry),
        &cache_path,
    )
    .unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");

    let meta = std::fs::metadata(&target).unwrap();
    let cache = store::Sha1DiskCache::load(&cache_path);
    assert!(cache.is_valid(&target, &meta, &entry.id));
    assert!(!cache.is_valid(&target, &meta, &"b".repeat(40)));

    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&target)
        .unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000))
        .unwrap();
    let meta_mtime = std::fs::metadata(&target).unwrap();
    assert!(!cache.is_valid(&target, &meta_mtime, &entry.id));

    std::fs::write(&target, b"mod-bytes-changed").unwrap();
    let meta_size = std::fs::metadata(&target).unwrap();
    assert!(!cache.is_valid(&target, &meta_size, &entry.id));
    drop(cache);
}

#[cfg(unix)]
#[test]
fn cached_entry_skips_rehash_when_file_matches_cache() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let (root, game_dir, cache_path, entry, target) = copy_fixture(&temp);
    store::deploy_with_cache(
        &game_dir,
        "1.21",
        &root,
        std::slice::from_ref(&entry),
        &cache_path,
    )
    .unwrap();

    let original = std::fs::metadata(&target).unwrap().permissions();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o000)).unwrap();
    let warnings = store::deploy_with_cache(
        &game_dir,
        "1.21",
        &root,
        std::slice::from_ref(&entry),
        &cache_path,
    )
    .unwrap();
    std::fs::set_permissions(&target, original).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(std::fs::read(&target).unwrap(), b"mod-bytes");
}

#[test]
fn corrupt_or_unwritable_cache_does_not_block_deploy() {
    let temp = tempfile::tempdir().unwrap();
    let (root, game_dir, cache_path, entry, target) = copy_fixture(&temp);
    std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
    std::fs::write(&cache_path, b"archivo corrupto").unwrap();

    let warnings = store::deploy_with_cache(
        &game_dir,
        "1.21",
        &root,
        std::slice::from_ref(&entry),
        &cache_path,
    )
    .unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(std::fs::read(&target).unwrap(), b"mod-bytes");
    let meta = std::fs::metadata(&target).unwrap();
    let cache = store::Sha1DiskCache::load(&cache_path);
    assert!(cache.is_valid(&target, &meta, &entry.id));
    drop(cache);

    let blocked = temp.path().join("cache-bloqueada");
    std::fs::create_dir_all(&blocked).unwrap();
    let warnings = store::deploy_with_cache(
        &game_dir,
        "1.21",
        &root,
        std::slice::from_ref(&entry),
        &blocked,
    )
    .unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn hardlink_target_is_verified_and_cached() {
    let temp = tempfile::tempdir().unwrap();
    let (root, game_dir, cache_path, mut entry, target) = copy_fixture(&temp);
    let blob = store::blob_path(&root, ContentKind::Mod, &entry.id, "sodium.jar").unwrap();
    std::fs::remove_file(&target).unwrap();
    std::fs::hard_link(&blob, &target).unwrap();
    entry.link_kind = Some(LinkKind::Hardlink);

    let warnings = store::deploy_with_cache(
        &game_dir,
        "1.21",
        &root,
        std::slice::from_ref(&entry),
        &cache_path,
    )
    .unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let meta = std::fs::metadata(&target).unwrap();
    let cache = store::Sha1DiskCache::load(&cache_path);
    assert!(cache.is_valid(&target, &meta, &entry.id));
}

fn write_mod_jar(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    std::io::Write::write_all(
        &mut zip,
        br#"{"schemaVersion":1,"id":"sodium","name":"Sodium","version":"0.5.11"}"#,
    )
    .unwrap();
    zip.finish().unwrap();
}

#[test]
fn adding_to_an_exclusive_container_copies_without_publishing_a_blob() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"exclusive mod").unwrap();

    let entry = store::add_entry_with_storage(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "local.jar".into(),
        ContentStorage::Exclusive,
        LinkMode::Native,
    )
    .unwrap();

    let target = game_dir.join("mods/local.jar");
    assert_eq!(std::fs::read(&target).unwrap(), b"exclusive mod");
    assert_eq!(entry.link_kind, Some(LinkKind::Copy));
    assert!(
        !store::blob_path(&root, ContentKind::Mod, &entry.id, &entry.file_name)
            .unwrap()
            .exists()
    );
}

#[test]
fn scan_available_lists_exclusive_files_with_their_container_origin() {
    let temp = tempfile::tempdir().unwrap();
    let game_dir = temp.path().join("source");
    let file = game_dir.join("mods/local.jar");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"exclusive mod").unwrap();
    let mut entry = entry();
    entry.file_name = "local.jar".into();
    entry.id = compute_file_sha1(&file).unwrap();
    entry.link_kind = Some(LinkKind::Copy);
    let manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Exclusive,
        shared_with_others: false,
        entries: vec![entry],
    };

    let found = store::scan_available(
        &temp.path().join("content"),
        vec![InstanceScan {
            id: "source-id".into(),
            name: "Source container".into(),
            game_dir,
            version: "1.21".into(),
            manifest,
        }],
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].file_name, "local.jar");
    assert_eq!(found[0].origin, ContentOrigin::Instance);
    assert_eq!(found[0].instance_name.as_deref(), Some("Source container"));
    assert!(found[0].exclusive);
}

#[test]
fn scan_available_cached_reuses_sha1_until_the_file_changes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let mods = game_dir.join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    let file = mods.join("legacy.jar");
    std::fs::write(&file, b"first").unwrap();
    let instances = vec![InstanceScan {
        id: "legacy-id".into(),
        name: "Legacy".into(),
        game_dir,
        version: "1.21".into(),
        manifest: ContainerManifest::default(),
    }];
    let cache = temp.path().join("cache/sha1.crep");

    let first = store::scan_available_cached(&root, instances.clone(), &cache);
    assert_eq!(first.len(), 1);
    let id = first[0].id.clone();
    assert_eq!(id, compute_file_sha1(&file).unwrap());

    let cached = store::scan_available_cached(&root, instances.clone(), &cache);
    assert_eq!(cached[0].id, id);

    std::fs::write(&file, b"changed content").unwrap();
    let changed = store::scan_available_cached(&root, instances, &cache);
    assert_eq!(changed[0].id, compute_file_sha1(&file).unwrap());
    assert_ne!(changed[0].id, id);
}

#[test]
fn scan_available_uses_manifest_id_for_exclusive_copies() {
    let temp = tempfile::tempdir().unwrap();
    let game_dir = temp.path().join("source");
    let file = game_dir.join("mods/local.jar");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"original").unwrap();
    let mut entry = entry();
    entry.file_name = "local.jar".into();
    entry.id = compute_file_sha1(&file).unwrap();
    entry.link_kind = Some(LinkKind::Copy);
    std::fs::write(&file, b"changed later").unwrap();
    let manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Exclusive,
        shared_with_others: false,
        entries: vec![entry.clone()],
    };

    let found = store::scan_available(
        &temp.path().join("content"),
        vec![InstanceScan {
            id: "source-id".into(),
            name: "Source container".into(),
            game_dir,
            version: "1.21".into(),
            manifest,
        }],
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].id, entry.id);
}

#[test]
fn scan_available_keeps_exclusive_entry_when_store_has_same_sha1() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let other_game = temp.path().join("other-game");
    let source = temp.path().join("shared.jar");
    std::fs::write(&source, b"shared mod").unwrap();
    let existing = store::add_entry_with_storage(
        &other_game,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "shared.jar".into(),
        ContentStorage::Global,
        LinkMode::Native,
    )
    .unwrap();

    let game_dir = temp.path().join("source");
    let file = game_dir.join("mods/shared-new.jar");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"shared mod").unwrap();
    let mut entry = entry();
    entry.file_name = "shared-new.jar".into();
    entry.id = existing.id.clone();
    entry.link_kind = Some(LinkKind::Copy);
    let manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Exclusive,
        shared_with_others: false,
        entries: vec![entry],
    };

    let found = store::scan_available(
        &root,
        vec![InstanceScan {
            id: "source-id".into(),
            name: "Source container".into(),
            game_dir,
            version: "1.21".into(),
            manifest,
        }],
    );
    let store_entry = found
        .iter()
        .find(|i| i.id == existing.id && i.origin == ContentOrigin::Store)
        .unwrap();
    assert_eq!(store_entry.file_name, "shared.jar");
    let exclusive = found
        .iter()
        .find(|i| i.id == existing.id && i.origin == ContentOrigin::Instance)
        .unwrap();
    assert_eq!(exclusive.file_name, "shared-new.jar");
    assert!(exclusive.exclusive);
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn add_entry_writes_the_name_sidecar_for_the_store_blob() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = temp.path().join("sodium-fabric-0.5.11.jar");
    write_mod_jar(&source);

    let entry = store::add_entry(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "sodium-fabric-0.5.11.jar".into(),
        LinkMode::Native,
    )
    .unwrap();
    let blob = store::blob_path(&root, ContentKind::Mod, &entry.id, &entry.file_name).unwrap();
    assert_eq!(
        std::fs::read_to_string(format!("{}.name", blob.display())).unwrap(),
        "sodium-fabric-0.5.11.jar"
    );

    let found = store::scan_available(&root, vec![]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].file_name, "sodium-fabric-0.5.11.jar");
}

#[test]
fn scan_available_backfills_the_name_from_jar_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let source = temp.path().join("origin.jar");
    write_mod_jar(&source);
    let id = compute_file_sha1(&source).unwrap();
    let blob = root.join("mods").join(format!("{id}.jar"));
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::copy(&source, &blob).unwrap();

    let found = store::scan_available(&root, vec![]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].file_name, "Sodium-0.5.11.jar");
    assert_eq!(
        std::fs::read_to_string(format!("{}.name", blob.display())).unwrap(),
        "Sodium-0.5.11.jar"
    );
    assert_eq!(
        store::scan_available(&root, vec![])[0].file_name,
        "Sodium-0.5.11.jar"
    );
}

#[test]
fn convert_exclusive_to_global_publishes_blobs_and_leaves_worlds_alone() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = temp.path().join("local.jar");
    std::fs::write(&source, b"local mod").unwrap();
    let mod_entry = store::add_entry_with_storage(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "local.jar".into(),
        ContentStorage::Exclusive,
        LinkMode::Native,
    )
    .unwrap();

    let world_source = temp.path().join("world-src");
    std::fs::create_dir_all(&world_source).unwrap();
    std::fs::write(world_source.join("level.dat"), b"world").unwrap();
    let world_entry = store::add_entry_with_storage(
        &game_dir,
        "1.21",
        &root,
        &world_source,
        ContentKind::World,
        "Mi mundo".into(),
        ContentStorage::Exclusive,
        LinkMode::Native,
    )
    .unwrap();

    let mut manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Exclusive,
        shared_with_others: false,
        entries: vec![mod_entry.clone(), world_entry.clone()],
    };
    let conversion = store::convert_storage(
        &game_dir,
        "1.21",
        &root,
        &mut manifest,
        ContentStorage::Global,
    )
    .unwrap();
    drop(conversion);

    assert_eq!(manifest.content_storage, ContentStorage::Global);
    assert_eq!(manifest.entries[0].id, mod_entry.id);
    assert!(manifest.entries[0].link_kind.is_some());
    let blob = store::blob_path(&root, ContentKind::Mod, &mod_entry.id, "local.jar").unwrap();
    assert_eq!(std::fs::read(&blob).unwrap(), b"local mod");
    assert_eq!(
        std::fs::read(game_dir.join("mods/local.jar")).unwrap(),
        b"local mod"
    );
    assert_eq!(manifest.entries[1], world_entry);
    assert_eq!(
        std::fs::read(game_dir.join("saves/Mi mundo/level.dat")).unwrap(),
        b"world"
    );
}

#[test]
fn convert_global_to_exclusive_copies_files_and_keeps_blobs() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let source = temp.path().join("local.jar");
    std::fs::write(&source, b"global mod").unwrap();
    let mut mod_entry = store::add_entry_with_storage(
        &game_dir,
        "1.21",
        &root,
        &source,
        ContentKind::Mod,
        "local.jar".into(),
        ContentStorage::Global,
        LinkMode::Native,
    )
    .unwrap();
    mod_entry.enabled = false;
    let disabled_target = game_dir.join("mods/local.jar.disabled");
    std::fs::rename(game_dir.join("mods/local.jar"), &disabled_target).unwrap();

    let mut manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Global,
        shared_with_others: false,
        entries: vec![mod_entry.clone()],
    };
    let conversion = store::convert_storage(
        &game_dir,
        "1.21",
        &root,
        &mut manifest,
        ContentStorage::Exclusive,
    )
    .unwrap();
    drop(conversion);

    assert_eq!(manifest.content_storage, ContentStorage::Exclusive);
    assert_eq!(manifest.entries[0].link_kind, Some(LinkKind::Copy));
    assert!(!manifest.entries[0].enabled);
    let meta = std::fs::symlink_metadata(&disabled_target).unwrap();
    assert!(meta.is_file() && !meta.file_type().is_symlink());
    assert_eq!(std::fs::read(&disabled_target).unwrap(), b"global mod");
    let blob = store::blob_path(&root, ContentKind::Mod, &mod_entry.id, "local.jar").unwrap();
    assert_eq!(std::fs::read(&blob).unwrap(), b"global mod");
}

#[test]
fn convert_storage_fails_without_changing_manifest_when_a_file_is_missing() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("content");
    let game_dir = temp.path().join("game");
    let mut mod_entry = entry();
    mod_entry.file_name = "missing.jar".into();
    mod_entry.link_kind = Some(LinkKind::Copy);
    let mut manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Exclusive,
        shared_with_others: false,
        entries: vec![mod_entry],
    };

    let err = match store::convert_storage(
        &game_dir,
        "1.21",
        &root,
        &mut manifest,
        ContentStorage::Global,
    ) {
        Ok(_) => panic!("missing file must abort conversion"),
        Err(err) => err,
    };
    assert!(err.contains("No se convirtió ningún archivo"), "{err}");
    assert_eq!(manifest.content_storage, ContentStorage::Exclusive);
    assert_eq!(manifest.entries[0].link_kind, Some(LinkKind::Copy));
}

fn make_test_instance(
    temp: &tempfile::TempDir,
    name: &str,
) -> (InstanceHandle, PathBuf, PathBuf, PathBuf) {
    let instances_root = temp.path().join("instances");
    let instance_dir = instances_root.join(name);
    std::fs::create_dir_all(&instance_dir).unwrap();
    let game_dir = temp.path().join("game").join(name);
    std::fs::create_dir_all(&game_dir).unwrap();
    let store_root = temp.path().join("content");
    std::fs::create_dir_all(store_root.join("mods")).unwrap();

    let mut data = InstanceData::new(name.into(), "1.21".into(), None);
    data.instance_root = instances_root;
    data.game_dir = Some(game_dir.clone());
    let handle = InstanceHandle::new(data);
    (handle, instance_dir, game_dir, store_root)
}

#[tokio::test]
async fn manager_adopt_simulated_pack_starts_exclusive_without_store_blobs() {
    let temp = tempfile::tempdir().unwrap();
    let store_root = temp.path().join("store");
    let state = pack_state(false, false, &["mods/pack.jar", "resourcepacks/pack.zip"]);
    let (handle, _dir) = adopt_fixture(&temp, state);
    let guard = handle.try_lock_files().unwrap();

    let (added, warnings) = ContainerManager::adopt_pack_content_at(&handle, &guard, &store_root)
        .await
        .unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(added, 2);
    let manifest = handle.get_content_manifest().await;
    assert_eq!(manifest.content_storage, ContentStorage::Exclusive);
    assert_eq!(manifest.entries.len(), 2);
    assert!(
        !store_root.join("mods").exists(),
        "adoptar un pack exclusivo no debe crear blobs"
    );
    assert!(!store_root.join("resourcepacks").exists());
}

#[tokio::test]
async fn manager_convert_storage_preserves_preexisting_store_blobs_and_listing() {
    let temp = tempfile::tempdir().unwrap();
    let (handle, _instance_dir, game_dir, store_root) =
        make_test_instance(&temp, "test-convert-prior");

    let other_game = temp.path().join("other-game");
    let shared_source = temp.path().join("shared.jar");
    std::fs::write(&shared_source, b"shared mod").unwrap();
    let shared_entry = store::add_entry_with_storage(
        &other_game,
        "1.21",
        &store_root,
        &shared_source,
        ContentKind::Mod,
        "shared.jar".into(),
        ContentStorage::Global,
        LinkMode::Native,
    )
    .unwrap();
    let clash_source = temp.path().join("clash-old.jar");
    std::fs::write(&clash_source, b"old clash").unwrap();
    let clash_entry = store::add_entry_with_storage(
        &other_game,
        "1.21",
        &store_root,
        &clash_source,
        ContentKind::Mod,
        "clash.jar".into(),
        ContentStorage::Global,
        LinkMode::Native,
    )
    .unwrap();

    let shared_blob = store::blob_path(
        &store_root,
        ContentKind::Mod,
        &shared_entry.id,
        "shared.jar",
    )
    .unwrap();
    let clash_blob =
        store::blob_path(&store_root, ContentKind::Mod, &clash_entry.id, "clash.jar").unwrap();
    let shared_sidecar = format!("{}.name", shared_blob.display());
    let clash_sidecar = format!("{}.name", clash_blob.display());
    let before_shared = std::fs::read(&shared_blob).unwrap();
    let before_clash = std::fs::read(&clash_blob).unwrap();
    let before_shared_sidecar = std::fs::read_to_string(&shared_sidecar).unwrap();
    let before_clash_sidecar = std::fs::read_to_string(&clash_sidecar).unwrap();
    assert_eq!(before_shared_sidecar, "shared.jar");
    assert_eq!(before_clash_sidecar, "clash.jar");

    let new_shared_source = temp.path().join("shared-new-src.jar");
    std::fs::write(&new_shared_source, b"shared mod").unwrap();
    let new_shared_entry = store::add_entry_with_storage(
        &game_dir,
        "1.21",
        &store_root,
        &new_shared_source,
        ContentKind::Mod,
        "shared-new.jar".into(),
        ContentStorage::Exclusive,
        LinkMode::Native,
    )
    .unwrap();
    let new_clash_source = temp.path().join("clash-new-src.jar");
    std::fs::write(&new_clash_source, b"new clash").unwrap();
    let new_clash_entry = store::add_entry_with_storage(
        &game_dir,
        "1.21",
        &store_root,
        &new_clash_source,
        ContentKind::Mod,
        "clash.jar".into(),
        ContentStorage::Exclusive,
        LinkMode::Native,
    )
    .unwrap();
    assert_eq!(new_shared_entry.id, shared_entry.id);
    let new_clash_blob = store::blob_path(
        &store_root,
        ContentKind::Mod,
        &new_clash_entry.id,
        "clash.jar",
    )
    .unwrap();
    assert!(
        !new_clash_blob.exists(),
        "el contenedor exclusivo no debe publicar blobs"
    );

    handle
        .set_content_manifest(ContainerManifest {
            schema_version: SCHEMA_VERSION,
            content_storage: ContentStorage::Exclusive,
            shared_with_others: false,
            entries: vec![new_shared_entry.clone(), new_clash_entry.clone()],
        })
        .await;
    let guard = handle.try_lock_files().unwrap();
    ContainerManager::convert_storage_locked(&handle, &guard, &store_root, ContentStorage::Global)
        .await
        .unwrap();
    guard.save_if_dirty().await.unwrap();

    let updated = handle.get_content_manifest().await;
    assert_eq!(updated.content_storage, ContentStorage::Global);
    assert_eq!(updated.entries.len(), 2);
    assert_eq!(std::fs::read(&shared_blob).unwrap(), before_shared);
    assert_eq!(std::fs::read(&clash_blob).unwrap(), before_clash);
    assert_eq!(
        std::fs::read_to_string(&shared_sidecar).unwrap(),
        before_shared_sidecar
    );
    assert_eq!(
        std::fs::read_to_string(&clash_sidecar).unwrap(),
        before_clash_sidecar
    );
    assert_eq!(std::fs::read(&new_clash_blob).unwrap(), b"new clash");

    let found = store::scan_available(
        &store_root,
        vec![InstanceScan {
            id: handle.uuid.to_string(),
            name: "test-convert-prior".into(),
            game_dir: game_dir.clone(),
            version: "1.21".into(),
            manifest: updated.clone(),
        }],
    );
    let listed_shared = found
        .iter()
        .find(|i| i.id == shared_entry.id && i.origin == ContentOrigin::Store)
        .unwrap();
    assert_eq!(listed_shared.file_name, "shared.jar");
    assert!(
        found
            .iter()
            .any(|i| i.id == clash_entry.id && i.origin == ContentOrigin::Store)
    );
    assert!(
        found
            .iter()
            .any(|i| i.id == new_clash_entry.id && i.origin == ContentOrigin::Store)
    );

    let other_manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Global,
        shared_with_others: false,
        entries: vec![shared_entry.clone(), clash_entry.clone()],
    };
    ContainerManager::convert_storage_locked_with(
        &handle,
        &guard,
        &store_root,
        ContentStorage::Exclusive,
        true,
        &[other_manifest],
    )
    .await
    .unwrap();
    guard.save_if_dirty().await.unwrap();

    let updated = handle.get_content_manifest().await;
    assert_eq!(updated.content_storage, ContentStorage::Exclusive);
    assert_eq!(updated.entries[0].link_kind, Some(LinkKind::Copy));
    assert_eq!(std::fs::read(&shared_blob).unwrap(), before_shared);
    assert_eq!(std::fs::read(&clash_blob).unwrap(), before_clash);
    assert_eq!(
        std::fs::read_to_string(&shared_sidecar).unwrap(),
        before_shared_sidecar
    );
    assert_eq!(
        std::fs::read_to_string(&clash_sidecar).unwrap(),
        before_clash_sidecar
    );
    assert!(
        !new_clash_blob.exists(),
        "un blob sin otros contenedores que lo usen se quita de la biblioteca"
    );
    assert_eq!(
        std::fs::read(game_dir.join("mods/shared-new.jar")).unwrap(),
        b"shared mod"
    );
    assert_eq!(
        std::fs::read(game_dir.join("mods/clash.jar")).unwrap(),
        b"new clash"
    );
}

#[tokio::test]
async fn manager_convert_storage_locked_exclusive_to_global_persists_and_reflects_manifest() {
    let temp = tempfile::tempdir().unwrap();
    let (handle, _instance_dir, game_dir, store_root) =
        make_test_instance(&temp, "test-excl-to-global");

    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"exclusive mod").unwrap();

    let mod_entry = store::add_entry_with_storage(
        &game_dir,
        "1.21",
        &store_root,
        &source,
        ContentKind::Mod,
        "local.jar".into(),
        ContentStorage::Exclusive,
        LinkMode::Native,
    )
    .unwrap();

    let manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Exclusive,
        shared_with_others: false,
        entries: vec![mod_entry.clone()],
    };
    handle.set_content_manifest(manifest).await;

    let guard = handle.try_lock_files().unwrap();
    super::ContainerManager::convert_storage_locked(
        &handle,
        &guard,
        &store_root,
        ContentStorage::Global,
    )
    .await
    .unwrap();
    guard.save_if_dirty().await.unwrap();

    let updated = handle.get_content_manifest().await;
    assert_eq!(updated.content_storage, ContentStorage::Global);
    assert!(updated.entries[0].link_kind.is_some());
    let blob = store::blob_path(&store_root, ContentKind::Mod, &mod_entry.id, "local.jar").unwrap();
    assert!(blob.exists(), "blob should be published to store");
    assert_eq!(std::fs::read(&blob).unwrap(), b"exclusive mod");
    assert_eq!(
        std::fs::read(game_dir.join("mods/local.jar")).unwrap(),
        b"exclusive mod"
    );
}

#[tokio::test]
async fn manager_convert_storage_locked_global_to_exclusive_copies_files_and_keeps_blobs() {
    let temp = tempfile::tempdir().unwrap();
    let (handle, _instance_dir, game_dir, store_root) =
        make_test_instance(&temp, "test-global-to-excl");

    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"global mod").unwrap();

    let mut mod_entry = store::add_entry_with_storage(
        &game_dir,
        "1.21",
        &store_root,
        &source,
        ContentKind::Mod,
        "local.jar".into(),
        ContentStorage::Global,
        LinkMode::Native,
    )
    .unwrap();
    mod_entry.enabled = false;
    let disabled_target = game_dir.join("mods/local.jar.disabled");
    std::fs::rename(game_dir.join("mods/local.jar"), &disabled_target).unwrap();

    let manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Global,
        shared_with_others: false,
        entries: vec![mod_entry.clone()],
    };
    handle.set_content_manifest(manifest).await;

    let guard = handle.try_lock_files().unwrap();
    let removed = super::ContainerManager::convert_storage_locked_with(
        &handle,
        &guard,
        &store_root,
        ContentStorage::Exclusive,
        false,
        &[],
    )
    .await
    .unwrap();
    guard.save_if_dirty().await.unwrap();
    assert_eq!(removed, 0);

    let updated = handle.get_content_manifest().await;
    assert_eq!(updated.content_storage, ContentStorage::Exclusive);
    assert_eq!(updated.entries[0].link_kind, Some(LinkKind::Copy));
    assert!(!updated.entries[0].enabled);
    let meta = std::fs::symlink_metadata(&disabled_target).unwrap();
    assert!(meta.is_file() && !meta.file_type().is_symlink());
    assert_eq!(std::fs::read(&disabled_target).unwrap(), b"global mod");
    let blob = store::blob_path(&store_root, ContentKind::Mod, &mod_entry.id, "local.jar").unwrap();
    assert!(
        blob.exists(),
        "blob should remain in store after conversion back to exclusive"
    );
    assert_eq!(std::fs::read(&blob).unwrap(), b"global mod");
}

#[tokio::test]
async fn manager_convert_global_to_exclusive_removes_unused_blob_when_enabled() {
    let temp = tempfile::tempdir().unwrap();
    let (handle, _instance_dir, game_dir, store_root) =
        make_test_instance(&temp, "test-clean-enabled");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"global mod").unwrap();
    let mod_entry = store::add_entry_with_storage(
        &game_dir,
        "1.21",
        &store_root,
        &source,
        ContentKind::Mod,
        "local.jar".into(),
        ContentStorage::Global,
        LinkMode::Native,
    )
    .unwrap();
    let blob = store::blob_path(&store_root, ContentKind::Mod, &mod_entry.id, "local.jar").unwrap();
    let sidecar = PathBuf::from(format!("{}.name", blob.display()));
    assert!(blob.is_file() && sidecar.is_file());

    handle
        .set_content_manifest(ContainerManifest {
            schema_version: SCHEMA_VERSION,
            content_storage: ContentStorage::Global,
            shared_with_others: false,
            entries: vec![mod_entry.clone()],
        })
        .await;
    let guard = handle.try_lock_files().unwrap();
    let removed = super::ContainerManager::convert_storage_locked_with(
        &handle,
        &guard,
        &store_root,
        ContentStorage::Exclusive,
        true,
        &[],
    )
    .await
    .unwrap();
    guard.save_if_dirty().await.unwrap();

    assert_eq!(removed, 1);
    assert!(!blob.exists());
    assert!(!sidecar.exists());
    assert_eq!(
        std::fs::read(game_dir.join("mods/local.jar")).unwrap(),
        b"global mod"
    );
}

#[tokio::test]
async fn manager_convert_global_to_exclusive_keeps_blob_used_by_another_container() {
    let temp = tempfile::tempdir().unwrap();
    let (handle, _instance_dir, game_dir, store_root) =
        make_test_instance(&temp, "test-clean-shared");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"shared mod").unwrap();
    let mod_entry = store::add_entry_with_storage(
        &game_dir,
        "1.21",
        &store_root,
        &source,
        ContentKind::Mod,
        "local.jar".into(),
        ContentStorage::Global,
        LinkMode::Native,
    )
    .unwrap();
    let blob = store::blob_path(&store_root, ContentKind::Mod, &mod_entry.id, "local.jar").unwrap();
    let sidecar = PathBuf::from(format!("{}.name", blob.display()));

    handle
        .set_content_manifest(ContainerManifest {
            schema_version: SCHEMA_VERSION,
            content_storage: ContentStorage::Global,
            shared_with_others: false,
            entries: vec![mod_entry.clone()],
        })
        .await;
    let other_manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Global,
        shared_with_others: false,
        entries: vec![mod_entry.clone()],
    };
    let guard = handle.try_lock_files().unwrap();
    let removed = super::ContainerManager::convert_storage_locked_with(
        &handle,
        &guard,
        &store_root,
        ContentStorage::Exclusive,
        true,
        &[other_manifest],
    )
    .await
    .unwrap();
    guard.save_if_dirty().await.unwrap();

    assert_eq!(removed, 0);
    assert_eq!(std::fs::read(&blob).unwrap(), b"shared mod");
    assert!(sidecar.is_file());
    assert_eq!(
        std::fs::read(game_dir.join("mods/local.jar")).unwrap(),
        b"shared mod"
    );
}

#[tokio::test]
async fn manager_convert_global_to_exclusive_keeps_blobs_when_cleanup_disabled() {
    let temp = tempfile::tempdir().unwrap();
    let (handle, _instance_dir, game_dir, store_root) =
        make_test_instance(&temp, "test-clean-disabled");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"kept mod").unwrap();
    let mod_entry = store::add_entry_with_storage(
        &game_dir,
        "1.21",
        &store_root,
        &source,
        ContentKind::Mod,
        "local.jar".into(),
        ContentStorage::Global,
        LinkMode::Native,
    )
    .unwrap();
    let blob = store::blob_path(&store_root, ContentKind::Mod, &mod_entry.id, "local.jar").unwrap();
    let sidecar = PathBuf::from(format!("{}.name", blob.display()));

    handle
        .set_content_manifest(ContainerManifest {
            schema_version: SCHEMA_VERSION,
            content_storage: ContentStorage::Global,
            shared_with_others: false,
            entries: vec![mod_entry.clone()],
        })
        .await;
    let guard = handle.try_lock_files().unwrap();
    let removed = super::ContainerManager::convert_storage_locked_with(
        &handle,
        &guard,
        &store_root,
        ContentStorage::Exclusive,
        false,
        &[],
    )
    .await
    .unwrap();
    guard.save_if_dirty().await.unwrap();

    assert_eq!(removed, 0);
    assert_eq!(std::fs::read(&blob).unwrap(), b"kept mod");
    assert!(sidecar.is_file());
}

#[tokio::test]
async fn manager_convert_global_to_exclusive_keeps_blobs_when_manifest_save_fails() {
    let temp = tempfile::tempdir().unwrap();
    let (handle, instance_dir, game_dir, store_root) =
        make_test_instance(&temp, "test-clean-save-fail");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"rollback mod").unwrap();
    let mod_entry = store::add_entry_with_storage(
        &game_dir,
        "1.21",
        &store_root,
        &source,
        ContentKind::Mod,
        "local.jar".into(),
        ContentStorage::Global,
        LinkMode::Native,
    )
    .unwrap();
    let blob = store::blob_path(&store_root, ContentKind::Mod, &mod_entry.id, "local.jar").unwrap();
    let sidecar = PathBuf::from(format!("{}.name", blob.display()));

    handle
        .set_content_manifest(ContainerManifest {
            schema_version: SCHEMA_VERSION,
            content_storage: ContentStorage::Global,
            shared_with_others: false,
            entries: vec![mod_entry.clone()],
        })
        .await;
    std::fs::remove_dir_all(&instance_dir).unwrap();
    let guard = handle.try_lock_files().unwrap();
    let error = super::ContainerManager::convert_storage_locked_with(
        &handle,
        &guard,
        &store_root,
        ContentStorage::Exclusive,
        true,
        &[],
    )
    .await
    .unwrap_err();

    assert!(
        error.contains("No se pudo guardar el manifiesto"),
        "{error}"
    );
    assert_eq!(std::fs::read(&blob).unwrap(), b"rollback mod");
    assert!(sidecar.is_file());
    assert_eq!(
        handle.get_content_manifest().await.content_storage,
        ContentStorage::Global
    );
}

#[tokio::test]
async fn manager_convert_global_to_exclusive_leaves_other_container_blobs_intact() {
    let temp = tempfile::tempdir().unwrap();
    let (handle, _instance_dir, game_dir, store_root) =
        make_test_instance(&temp, "test-clean-other");
    let source = temp.path().join("source.jar");
    std::fs::write(&source, b"own mod").unwrap();
    let own_entry = store::add_entry_with_storage(
        &game_dir,
        "1.21",
        &store_root,
        &source,
        ContentKind::Mod,
        "own.jar".into(),
        ContentStorage::Global,
        LinkMode::Native,
    )
    .unwrap();

    let other_game = temp.path().join("other-game");
    let other_source = temp.path().join("other.jar");
    std::fs::write(&other_source, b"other mod bytes").unwrap();
    let other_entry = store::add_entry_with_storage(
        &other_game,
        "1.21",
        &store_root,
        &other_source,
        ContentKind::Mod,
        "other.jar".into(),
        ContentStorage::Global,
        LinkMode::Native,
    )
    .unwrap();
    let other_blob =
        store::blob_path(&store_root, ContentKind::Mod, &other_entry.id, "other.jar").unwrap();
    let other_sidecar = format!("{}.name", other_blob.display());
    let before_blob = std::fs::read(&other_blob).unwrap();
    let before_sidecar = std::fs::read(&other_sidecar).unwrap();

    handle
        .set_content_manifest(ContainerManifest {
            schema_version: SCHEMA_VERSION,
            content_storage: ContentStorage::Global,
            shared_with_others: false,
            entries: vec![own_entry.clone()],
        })
        .await;
    let other_manifest = ContainerManifest {
        schema_version: SCHEMA_VERSION,
        content_storage: ContentStorage::Global,
        shared_with_others: false,
        entries: vec![other_entry],
    };
    let guard = handle.try_lock_files().unwrap();
    let removed = super::ContainerManager::convert_storage_locked_with(
        &handle,
        &guard,
        &store_root,
        ContentStorage::Exclusive,
        true,
        &[other_manifest],
    )
    .await
    .unwrap();
    guard.save_if_dirty().await.unwrap();

    assert_eq!(removed, 1);
    assert_eq!(std::fs::read(&other_blob).unwrap(), before_blob);
    assert_eq!(std::fs::read(&other_sidecar).unwrap(), before_sidecar);
}

async fn shared_source_fixture(
    temp: &tempfile::TempDir,
    name: &str,
) -> (InstanceHandle, PathBuf, PathBuf) {
    let (handle, _instance_dir, game_dir, store_root) = make_test_instance(temp, name);
    let file = game_dir.join("mods/shared.jar");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"shared mod").unwrap();
    let mut item = entry();
    item.file_name = "shared.jar".into();
    item.id = compute_file_sha1(&file).unwrap();
    item.link_kind = Some(LinkKind::Copy);
    handle
        .set_content_manifest(ContainerManifest {
            schema_version: SCHEMA_VERSION,
            content_storage: ContentStorage::Exclusive,
            shared_with_others: false,
            entries: vec![item],
        })
        .await;
    (handle, game_dir, store_root)
}

#[tokio::test]
async fn manager_sharing_controls_exclusive_availability_and_imports() {
    let temp = tempfile::tempdir().unwrap();
    let (source, source_game, store_root) = shared_source_fixture(&temp, "shared-source").await;
    let (target, _target_dir, target_game, _) = make_test_instance(&temp, "shared-target");
    let source_id = source.uuid.to_string();
    let source_file = source_game.join("mods/shared.jar");

    let scan = |manifest: ContainerManifest| {
        store::scan_available(
            &store_root,
            vec![InstanceScan {
                id: source_id.clone(),
                name: "shared-source".into(),
                game_dir: source_game.clone(),
                version: "1.21".into(),
                manifest,
            }],
        )
    };
    let listed = scan(source.get_content_manifest().await);
    assert!(listed.iter().any(|item| item.exclusive && !item.shared));

    let error = ContainerManager::add_content_on(
        &target,
        Some(&source),
        &store_root,
        source_file.clone(),
        ContentKind::Mod,
        "shared.jar".into(),
        Some(source_id.clone()),
    )
    .await
    .unwrap_err();
    assert!(error.contains("no comparte"), "{error}");
    assert!(target.get_content_manifest().await.entries.is_empty());

    let mut manifest = source.get_content_manifest().await;
    manifest.shared_with_others = true;
    ContainerManager::set_manifest_on(&source, manifest)
        .await
        .unwrap();
    let listed = scan(source.get_content_manifest().await);
    assert!(listed.iter().any(|item| item.exclusive && item.shared));

    let added = ContainerManager::add_content_on(
        &target,
        Some(&source),
        &store_root,
        source_file,
        ContentKind::Mod,
        "shared.jar".into(),
        Some(source_id.clone()),
    )
    .await
    .unwrap();
    assert_eq!(
        added.source_container_id.as_deref(),
        Some(source_id.as_str())
    );
    let target_manifest = target.get_content_manifest().await;
    assert_eq!(target_manifest.entries.len(), 1);
    assert_eq!(
        target_manifest.entries[0].source_container_id.as_deref(),
        Some(source_id.as_str())
    );
    assert_eq!(
        std::fs::read(target_game.join("mods/shared.jar")).unwrap(),
        b"shared mod"
    );

    let handles = vec![source.clone(), target.clone()];
    let state = ContainerManager::get_manifest_from(&target, &handles, &store_root)
        .await
        .unwrap();
    assert!(!state.entries[0].broken);

    let mut manifest = source.get_content_manifest().await;
    manifest.shared_with_others = false;
    ContainerManager::set_manifest_on(&source, manifest)
        .await
        .unwrap();
    let state = ContainerManager::get_manifest_from(&target, &handles, &store_root)
        .await
        .unwrap();
    assert!(state.entries[0].broken);
    assert!(target_game.join("mods/shared.jar").is_file());
}

#[tokio::test]
async fn manager_deleting_source_marks_imported_references_broken_without_touching_target() {
    let temp = tempfile::tempdir().unwrap();
    let (source, source_game, store_root) = shared_source_fixture(&temp, "deleted-source").await;
    let (target, _target_dir, target_game, _) = make_test_instance(&temp, "broken-target");
    let source_id = source.uuid.to_string();
    let source_file = source_game.join("mods/shared.jar");

    let mut manifest = source.get_content_manifest().await;
    manifest.shared_with_others = true;
    ContainerManager::set_manifest_on(&source, manifest)
        .await
        .unwrap();
    ContainerManager::add_content_on(
        &target,
        Some(&source),
        &store_root,
        source_file,
        ContentKind::Mod,
        "shared.jar".into(),
        Some(source_id),
    )
    .await
    .unwrap();

    let before_manifest = target.get_content_manifest().await;
    let before_bytes = std::fs::read(target_game.join("mods/shared.jar")).unwrap();
    let state =
        ContainerManager::get_manifest_from(&target, std::slice::from_ref(&target), &store_root)
            .await
            .unwrap();
    assert!(state.entries[0].broken);
    assert_eq!(target.get_content_manifest().await, before_manifest);
    assert_eq!(
        std::fs::read(target_game.join("mods/shared.jar")).unwrap(),
        before_bytes
    );
}

#[test]
fn broken_entry_is_serialized_for_frontend() {
    let mut item = entry();
    item.broken = true;
    let value = serde_json::to_value(&item).unwrap();
    assert_eq!(value["broken"], true);
}

#[tokio::test]
async fn manager_lists_containers_using_shared_source_resources() {
    let temp = tempfile::tempdir().unwrap();
    let (source, source_game, store_root) = shared_source_fixture(&temp, "dep-source").await;
    let (target, _target_dir, _target_game, _) = make_test_instance(&temp, "dep-target");
    let source_id = source.uuid.to_string();
    let mut manifest = source.get_content_manifest().await;
    manifest.shared_with_others = true;
    ContainerManager::set_manifest_on(&source, manifest)
        .await
        .unwrap();
    ContainerManager::add_content_on(
        &target,
        Some(&source),
        &store_root,
        source_game.join("mods/shared.jar"),
        ContentKind::Mod,
        "shared.jar".into(),
        Some(source_id.clone()),
    )
    .await
    .unwrap();
    let handles = vec![source.clone(), target.clone()];
    let dependents = ContainerManager::dependents_from(&source_id, &handles).await;
    assert_eq!(dependents.len(), 1);
    assert_eq!(dependents[0].id, target.uuid.to_string());
    assert_eq!(dependents[0].name, target.get_name().await.to_string());
    assert_eq!(dependents[0].count, 1);
}

#[tokio::test]
async fn manager_lists_installed_content_across_containers_with_origin_and_sharing() {
    let temp = tempfile::tempdir().unwrap();
    let (source, source_game, store_root) = shared_source_fixture(&temp, "scope-source").await;
    let (target, _target_dir, target_game, _) = make_test_instance(&temp, "scope-target");
    let source_id = source.uuid.to_string();
    let mut manifest = source.get_content_manifest().await;
    manifest.shared_with_others = true;
    ContainerManager::set_manifest_on(&source, manifest)
        .await
        .unwrap();
    ContainerManager::add_content_on(
        &target,
        Some(&source),
        &store_root,
        source_game.join("mods/shared.jar"),
        ContentKind::Mod,
        "shared.jar".into(),
        Some(source_id.clone()),
    )
    .await
    .unwrap();

    let handles = vec![source.clone(), target.clone()];
    let listed =
        ContainerManager::installed_content_from(&handles, &store_root, ContentKind::Mod).await;
    assert_eq!(listed.len(), 2);
    let source_item = listed
        .iter()
        .find(|item| item.container_id == source_id)
        .unwrap();
    assert_eq!(source_item.container_name, "scope-source");
    assert_eq!(source_item.storage, ContentStorage::Exclusive);
    assert!(source_item.shared);
    assert_eq!(
        source_item.path.as_deref(),
        Some(source_game.join("mods/shared.jar").as_path())
    );
    let target_item = listed
        .iter()
        .find(|item| item.container_id == target.uuid.to_string())
        .unwrap();
    assert_eq!(target_item.container_name, "scope-target");
    assert_eq!(
        target_item.source_container_id.as_deref(),
        Some(source_id.as_str())
    );
    assert!(!target_item.broken);
    assert_eq!(
        target_item.path.as_deref(),
        Some(target_game.join("mods/shared.jar").as_path())
    );

    let mut manifest = source.get_content_manifest().await;
    manifest.shared_with_others = false;
    ContainerManager::set_manifest_on(&source, manifest)
        .await
        .unwrap();
    let listed =
        ContainerManager::installed_content_from(&handles, &store_root, ContentKind::Mod).await;
    assert!(
        !listed
            .iter()
            .find(|item| item.container_id == source_id)
            .unwrap()
            .shared
    );
    assert!(
        listed
            .iter()
            .find(|item| item.container_id == target.uuid.to_string())
            .unwrap()
            .broken
    );
}
