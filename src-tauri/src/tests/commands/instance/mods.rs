use super::{
    AddonMetaNoIcon, ModDto, ModSource, PerFileCacheEntry, apply_storage, rename_mod_file,
    set_manifest_mod_enabled,
};
use crate::services::container::{
    ContainerContentEntry, ContainerManifest, ContentKind, ContentStorage, LinkKind,
};

#[test]
fn toggle_updates_the_matching_manifest_entry_even_for_disabled_filenames() {
    let mut manifest = ContainerManifest::default();
    manifest.entries.push(ContainerContentEntry {
        id: "a".repeat(40),
        file_name: "local.jar".into(),
        kind: ContentKind::Mod,
        enabled: true,
        added_at: 0,
        link_kind: None,
        source_container_id: None,
        broken: false,
        pack_locked: false,
    });

    assert!(set_manifest_mod_enabled(
        &mut manifest,
        "local.jar.disabled",
        false
    ));
    assert!(!manifest.entries[0].enabled);
    assert!(set_manifest_mod_enabled(&mut manifest, "local.jar", true));
    assert!(manifest.entries[0].enabled);
}

#[test]
fn toggle_renames_in_the_resolved_game_dir_not_the_instance_dir() {
    let temp = tempfile::tempdir().unwrap();
    let game_dir = temp.path().join("custom-game");
    let instance_mods = temp.path().join("instance").join("mods");
    let game_mods = game_dir.join("mods");
    std::fs::create_dir_all(&game_mods).unwrap();
    std::fs::create_dir_all(&instance_mods).unwrap();
    std::fs::write(game_mods.join("local.jar"), b"mod").unwrap();
    std::fs::write(instance_mods.join("local.jar"), b"other").unwrap();

    rename_mod_file(&game_dir, "local.jar", false).unwrap();
    assert!(game_mods.join("local.jar.disabled").is_file());
    assert!(!game_mods.join("local.jar").exists());
    assert_eq!(
        std::fs::read(instance_mods.join("local.jar")).unwrap(),
        b"other",
        "la carpeta de la instancia no se toca"
    );

    rename_mod_file(&game_dir, "local.jar.disabled", true).unwrap();
    assert!(game_mods.join("local.jar").is_file());
    assert!(!game_mods.join("local.jar.disabled").exists());
}

fn mod_dto(filename: &str, sha1: &str) -> ModDto {
    ModDto {
        icon_revision: None,
        name: filename.into(),
        filename: filename.into(),
        version: None,
        description: None,
        authors: None,
        icon: None,
        enabled: !filename.ends_with(".disabled"),
        sha1: sha1.into(),
        file_size: 1,
        source: "local".into(),
        project_id: None,
        version_id: None,
        slug: None,
        redistribution_allowed: true,
        pack_name: None,
        pack_locked: false,
        pack_modified: false,
        storage: None,
        source_container_id: None,
        broken: false,
    }
}

fn entry(
    kind: ContentKind,
    file_name: &str,
    id: &str,
    link_kind: Option<LinkKind>,
) -> ContainerContentEntry {
    ContainerContentEntry {
        id: id.into(),
        file_name: file_name.into(),
        kind,
        enabled: true,
        added_at: 0,
        link_kind,
        source_container_id: None,
        broken: false,
        pack_locked: false,
    }
}

#[test]
fn listing_reports_storage_from_the_container_manifest() {
    let sha_a = "a".repeat(40);
    let sha_b = "b".repeat(40);
    let mut global = ContainerManifest::default();
    global.entries.push(entry(
        ContentKind::Mod,
        "a.jar",
        &sha_a,
        Some(LinkKind::Hardlink),
    ));
    global.entries.push(entry(
        ContentKind::Mod,
        "legacy.jar",
        &sha_b,
        Some(LinkKind::Legacy),
    ));
    let mut mods = vec![
        mod_dto("a.jar", &sha_a),
        mod_dto("a.jar.disabled", ""),
        mod_dto("by-sha.jar", &sha_a),
        mod_dto("legacy.jar", &sha_b),
        mod_dto("manual.jar", &"c".repeat(40)),
    ];
    apply_storage(&global, ContentKind::Mod, &mut mods);
    assert_eq!(mods[0].storage, Some(ContentStorage::Global));
    assert_eq!(mods[1].storage, Some(ContentStorage::Global));
    assert_eq!(mods[2].storage, Some(ContentStorage::Global));
    assert_eq!(mods[3].storage, None);
    assert_eq!(mods[4].storage, None);
    assert_eq!(serde_json::to_value(&mods[0]).unwrap()["storage"], "global");
    assert!(
        serde_json::to_value(&mods[4])
            .unwrap()
            .get("storage")
            .is_none()
    );

    let mut exclusive = ContainerManifest {
        content_storage: ContentStorage::Exclusive,
        ..Default::default()
    };
    exclusive.entries.push(entry(
        ContentKind::Mod,
        "a.jar",
        &sha_a,
        Some(LinkKind::Copy),
    ));
    let mut mods = vec![mod_dto("a.jar", &sha_a), mod_dto("manual.jar", "")];
    apply_storage(&exclusive, ContentKind::Mod, &mut mods);
    assert_eq!(mods[0].storage, Some(ContentStorage::Exclusive));
    assert_eq!(mods[1].storage, None);
    assert_eq!(
        serde_json::to_value(&mods[0]).unwrap()["storage"],
        "exclusive"
    );
}

#[derive(serde::Serialize)]
struct CacheEntryWithoutRedistribution {
    sha1: String,
    metadata: Option<AddonMetaNoIcon>,
    source: ModSource,
}

#[test]
fn cache_entries_written_before_the_redistribution_flag_keep_their_source() {
    let source = ModSource::CurseForge {
        project_id: "238222".into(),
        file_id: "5101366".into(),
    };
    for metadata in [
        None,
        Some(AddonMetaNoIcon {
            name: "JEI".into(),
            version: Some("1.0".into()),
            description: None,
            authors: Some(vec!["mezz".into()]),
        }),
    ] {
        let data = postcard::to_stdvec(&CacheEntryWithoutRedistribution {
            sha1: "a".repeat(40),
            metadata: metadata.clone(),
            source: source.clone(),
        })
        .unwrap();

        let entry = PerFileCacheEntry::from_cache(&data).unwrap();
        assert_eq!(entry.sha1, "a".repeat(40));
        assert_eq!(entry.source, source);
        assert_eq!(
            entry.metadata.map(|meta| meta.name),
            metadata.map(|meta| meta.name)
        );
        assert!(entry.redistribution_allowed);
    }
}

#[test]
fn current_cache_entries_keep_the_redistribution_flag() {
    let data = postcard::to_stdvec(&PerFileCacheEntry {
        sha1: "b".repeat(40),
        metadata: None,
        source: ModSource::Local,
        redistribution_allowed: false,
    })
    .unwrap();
    assert!(
        !PerFileCacheEntry::from_cache(&data)
            .unwrap()
            .redistribution_allowed
    );
    assert!(PerFileCacheEntry::from_cache(&data[..10]).is_none());
}

#[test]
fn cache_entries_stay_byte_compatible_with_cubiclauncher() {
    // Bytes de CubicLauncher v39.0.0: los dos launchers comparten la caché.
    let mut expected = vec![40u8];
    expected.extend([b'c'; 40]);
    expected.push(0); // metadata: None
    expected.push(2); // ModSource::CurseForge
    expected.extend(b"\x0242");
    expected.extend(b"\x017");
    expected.push(0); // redistribution_allowed: false

    let entry = PerFileCacheEntry {
        sha1: "c".repeat(40),
        metadata: None,
        source: ModSource::CurseForge {
            project_id: "42".into(),
            file_id: "7".into(),
        },
        redistribution_allowed: false,
    };
    assert_eq!(postcard::to_stdvec(&entry).unwrap(), expected);

    expected.extend(b"campos de una version futura");
    let read = PerFileCacheEntry::from_cache(&expected).unwrap();
    assert_eq!(read.source, entry.source);
    assert!(!read.redistribution_allowed);
}
