use super::*;
use std::io::Write;

#[test]
fn sodium_beta_for_mc_26_2_accepts_fabric_despite_display_name_casing() {
    let game = zellkern::GameVersion {
        mc_version: "26.2".into(),
        loader: zellkern::Loader::Fabric("0.19.0".into()),
    };
    let version = serde_json::json!({
        "name": "Sodium Fabric 0.9.2 beta 1 mc 26.2",
        "version_type": "beta",
        "game_versions": ["26.2"],
        "loaders": ["fabric"]
    });
    assert!(modrinth_compatible(&version, &game));
}

#[test]
fn modrinth_loader_matching_ignores_case_but_keeps_game_and_loader_requirements() {
    for (loader, name) in [
        (zellkern::Loader::Fabric("1".into()), "fabric"),
        (zellkern::Loader::Forge("1".into()), "forge"),
        (zellkern::Loader::NeoForge("1".into()), "neoforge"),
        (zellkern::Loader::Quilt("1".into()), "quilt"),
    ] {
        let game = zellkern::GameVersion {
            mc_version: "26.2".into(),
            loader,
        };
        for published_name in [
            name.to_string(),
            name.to_uppercase(),
            game.loader.name().to_string(),
        ] {
            assert!(modrinth_compatible(
                &serde_json::json!({
                    "game_versions": ["26.2"], "loaders": [published_name]
                }),
                &game
            ));
        }
        assert!(!modrinth_compatible(
            &serde_json::json!({
                "game_versions": ["26.1"], "loaders": [name]
            }),
            &game
        ));
        assert!(!modrinth_compatible(
            &serde_json::json!({
                "game_versions": ["26.2"], "loaders": ["unrelated"]
            }),
            &game
        ));
        assert!(!modrinth_compatible(
            &serde_json::json!({ "game_versions": ["26.2"] }),
            &game
        ));
        assert!(!modrinth_compatible(
            &serde_json::json!({ "loaders": [name] }),
            &game
        ));
    }
}

fn jar(path: &Path, id: &str, version: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    write!(
        zip,
        "{}",
        serde_json::json!({"schemaVersion":1,"id":id,"name":id,"version":version})
    )
    .unwrap();
    zip.finish().unwrap();
}

fn paths(root: &Path) -> ModPaths {
    ModPaths {
        game_dir: root.into(),
        content_root: root.join("content"),
    }
}

fn fixture(
    disabled: bool,
) -> (
    tempfile::TempDir,
    ReplaceRequest,
    Vec<RemoteFile>,
    Vec<InstalledFile>,
) {
    let temp = tempfile::tempdir().unwrap();
    let filename = if disabled {
        "old.jar.disabled"
    } else {
        "old.jar"
    };
    jar(&temp.path().join("mods").join(filename), "sample", "1");
    jar(&temp.path().join("stage/new.jar"), "sample", "2");
    jar(&temp.path().join("mods/user.jar"), "other", "1");
    let target = VersionRef {
        source: "modrinth".into(),
        project_id: "sample".into(),
        version_id: "v2".into(),
    };
    let request = ReplaceRequest {
        filename: filename.into(),
        expected_sha1: compute_file_sha1(&temp.path().join("mods").join(filename)).unwrap(),
        target: target.clone(),
    };
    let remote = RemoteFile {
        version: target,
        filename: "new.jar".into(),
        url: "https://example.invalid/new.jar".into(),
        sha1: compute_file_sha1(&temp.path().join("stage/new.jar")).unwrap(),
        size: std::fs::metadata(temp.path().join("stage/new.jar"))
            .unwrap()
            .len(),
    };
    let installed = scan(&paths(temp.path())).unwrap();
    (temp, request, vec![remote], installed)
}

#[test]
fn replacement_preserves_disabled_state_and_unrelated_mods_and_can_roll_back() {
    for disabled in [false, true] {
        let (temp, request, files, installed) = fixture(disabled);
        let (name, operations) = plan_change(
            temp.path(),
            &paths(temp.path()),
            &temp.path().join("stage"),
            &request,
            &files[0],
            &installed,
        )
        .unwrap();
        assert_eq!(
            name,
            if disabled {
                "new.jar.disabled"
            } else {
                "new.jar"
            }
        );
        let old = std::fs::read(temp.path().join("mods").join(&request.filename)).unwrap();
        let user = std::fs::read(temp.path().join("mods/user.jar")).unwrap();
        modpack_update::stage_file_changes(temp.path(), None, &operations).unwrap();
        assert!(!temp.path().join("mods").join(&request.filename).exists());
        assert_eq!(
            compute_file_sha1(&temp.path().join("mods").join(&name)).unwrap(),
            files[0].sha1
        );
        assert_eq!(
            std::fs::read(temp.path().join("mods/user.jar")).unwrap(),
            user
        );
        modpack_update::recover(temp.path()).unwrap();
        assert_eq!(
            std::fs::read(temp.path().join("mods").join(&request.filename)).unwrap(),
            old
        );
        assert!(!temp.path().join("mods").join(&name).exists());
    }
}

#[test]
fn same_filename_is_replaced_and_cache_identifies_the_exact_version() {
    let (temp, request, mut files, installed) = fixture(false);
    std::fs::rename(
        temp.path().join("stage/new.jar"),
        temp.path().join("stage/old.jar"),
    )
    .unwrap();
    files[0].filename = "old.jar".into();
    let (name, operations) = plan_change(
        temp.path(),
        &paths(temp.path()),
        &temp.path().join("stage"),
        &request,
        &files[0],
        &installed,
    )
    .unwrap();
    assert_eq!(operations.len(), 1);
    modpack_update::stage_file_changes(temp.path(), None, &operations).unwrap();
    modpack_update::commit_file_changes(temp.path()).unwrap();
    cache_version(temp.path(), &files[0], &name).unwrap();
    let fresh = scan(&paths(temp.path())).unwrap();
    let updated = fresh.iter().find(|f| f.filename == name).unwrap();
    assert_eq!(updated.source.version_id(), Some("v2"));
    assert_eq!(updated.source.project_id(), Some("sample"));
    assert_eq!(updated.sha1, files[0].sha1);
    assert!(!temp.path().join(modpack_update::JOURNAL_DIR).exists());
}

#[test]
fn stale_original_and_filename_collision_fail_before_mutating() {
    let (temp, mut request, files, installed) = fixture(false);
    request.expected_sha1 = "0".repeat(40);
    assert!(
        plan_change(
            temp.path(),
            &paths(temp.path()),
            &temp.path().join("stage"),
            &request,
            &files[0],
            &installed
        )
        .is_err()
    );
    request.expected_sha1 = installed
        .iter()
        .find(|f| f.filename == "old.jar")
        .unwrap()
        .sha1
        .clone();
    jar(&temp.path().join("mods/new.jar"), "unrelated", "1");
    assert!(
        plan_change(
            temp.path(),
            &paths(temp.path()),
            &temp.path().join("stage"),
            &request,
            &files[0],
            &scan(&paths(temp.path())).unwrap()
        )
        .is_err()
    );
    assert!(temp.path().join("mods/old.jar").is_file());
    assert!(!temp.path().join(modpack_update::JOURNAL_DIR).exists());
}

#[test]
fn duplicate_copies_of_the_project_are_replaced_by_the_chosen_version() {
    let (temp, request, files, _) = fixture(false);
    jar(&temp.path().join("mods/copy.jar"), "sample", "0");
    let installed = scan(&paths(temp.path())).unwrap();
    let (name, operations) = plan_change(
        temp.path(),
        &paths(temp.path()),
        &temp.path().join("stage"),
        &request,
        &files[0],
        &installed,
    )
    .unwrap();
    assert_eq!(name, "new.jar");
    modpack_update::stage_file_changes(temp.path(), None, &operations).unwrap();
    modpack_update::commit_file_changes(temp.path()).unwrap();
    let fresh = scan(&paths(temp.path())).unwrap();
    assert_eq!(fresh.len(), 2);
    assert!(fresh.iter().any(|file| file.filename == "new.jar"));
    assert!(fresh.iter().any(|file| file.filename == "user.jar"));
    assert!(!temp.path().join("mods/old.jar").exists());
    assert!(!temp.path().join("mods/copy.jar").exists());
}

#[test]
fn own_mod_updates_never_replace_pack_files_even_when_unlocked() {
    let (temp, request, files, installed) = fixture(false);
    let state = modpack::PackState {
        schema_version: 1,
        source: "local".into(),
        project_id: None,
        version_id: None,
        name: "Pack".into(),
        author: None,
        icon_url: None,
        version: "1".into(),
        game_version: "1.21.1".into(),
        locked: false,
        needs_inventory: false,
        provenance: Default::default(),
        files: BTreeMap::from([(
            "mods/old.jar".into(),
            modpack::PackFile {
                sha1: request.expected_sha1.clone(),
                size: 0,
                downloads: vec![],
            },
        )]),
        identities: BTreeMap::new(),
    };
    modpack::save(temp.path(), &state).unwrap();
    assert!(
        plan_change(
            temp.path(),
            &paths(temp.path()),
            &temp.path().join("stage"),
            &request,
            &files[0],
            &installed
        )
        .unwrap_err()
        .contains("Pack")
    );
    assert!(!temp.path().join(modpack_update::JOURNAL_DIR).exists());
}

#[cfg(unix)]
mod linked {
    use super::*;
    use crate::services::container::{ContainerContentEntry, ContentStorage, LinkKind};
    use crate::services::instance_manager::data::InstanceData;

    struct Container {
        temp: tempfile::TempDir,
        handle: InstanceHandle,
        paths: ModPaths,
        request: ReplaceRequest,
        file: RemoteFile,
        old_blob: PathBuf,
    }

    /// Two containers share the blob of `old.jar`; the first one is updated.
    async fn container(disabled: bool, own_game_dir: bool, storage: ContentStorage) -> Container {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut data = InstanceData::new("Pack".into(), "1.21".into(), None);
        data.instance_root = root.join("instances");
        std::fs::create_dir_all(data.get_instance_dir()).unwrap();
        if own_game_dir {
            data.game_dir = Some(root.join("game"));
        }
        data.content_manifest.content_storage = storage;
        let paths = ModPaths {
            game_dir: data.get_game_dir(),
            content_root: root.join("content"),
        };
        let publish = |game_dir: &Path, storage| {
            jar(&game_dir.join("mods/old.jar"), "sample", "1");
            publish_download(
                game_dir,
                "1.21",
                &paths.content_root,
                ContentKind::Mod,
                "old.jar",
                storage,
            )
            .unwrap()
        };
        publish(&root.join("other"), ContentStorage::Global);
        let mut entry = publish(&paths.game_dir, storage);
        let old_blob = std::fs::read_link(root.join("other/mods/old.jar")).unwrap();
        let mods = paths.game_dir.join("mods");
        let filename = if disabled {
            std::fs::rename(mods.join("old.jar"), mods.join("old.jar.disabled")).unwrap();
            entry.enabled = false;
            "old.jar.disabled"
        } else {
            "old.jar"
        };
        let expected_sha1 = entry.id.clone();
        data.content_manifest.entries.push(entry);
        data.dirty = true;
        data.save().await.unwrap();

        let staged = root.join("stage/new.jar");
        jar(&staged, "sample", "2");
        let target = VersionRef {
            source: "modrinth".into(),
            project_id: "sample".into(),
            version_id: "v2".into(),
        };
        Container {
            handle: InstanceHandle::new(data),
            request: ReplaceRequest {
                filename: filename.into(),
                expected_sha1,
                target: target.clone(),
            },
            file: RemoteFile {
                version: target,
                filename: "new.jar".into(),
                url: "https://example.invalid/new.jar".into(),
                sha1: compute_file_sha1(&staged).unwrap(),
                size: std::fs::metadata(&staged).unwrap().len(),
            },
            paths,
            old_blob,
            temp,
        }
    }

    impl Container {
        async fn update(&self) -> Result<String> {
            let guard = self.handle.try_lock_files()?;
            let (name, operations) = plan_change(
                &self.handle.get_instance_dir().await,
                &self.paths,
                &self.temp.path().join("stage"),
                &self.request,
                &self.file,
                &scan(&self.paths)?,
            )?;
            apply_change(&self.handle, &guard, &self.paths, &name, operations).await?;
            Ok(name)
        }

        fn mods(&self) -> PathBuf {
            self.paths.game_dir.join("mods")
        }

        async fn saved_manifest(&self) -> ContainerManifest {
            let path = self.handle.get_instance_dir().await.join("instance.cub");
            serde_json::from_slice::<InstanceData>(&std::fs::read(path).unwrap())
                .unwrap()
                .content_manifest
        }

        fn assert_other_container_untouched(&self) {
            let other = self.temp.path().join("other/mods/old.jar");
            assert_eq!(std::fs::read_link(&other).unwrap(), self.old_blob);
            assert_eq!(
                compute_file_sha1(&other).unwrap(),
                self.request.expected_sha1
            );
        }
    }

    #[tokio::test]
    async fn linked_mods_are_updated_with_their_manifest_and_leave_the_shared_blob_alone() {
        for (disabled, own_game_dir) in [(false, false), (true, false), (false, true), (true, true)]
        {
            let c = container(disabled, own_game_dir, ContentStorage::Global).await;
            let name = c.update().await.unwrap();
            assert_eq!(name.ends_with(".disabled"), disabled);

            let files: Vec<_> = scan(&c.paths).unwrap();
            assert_eq!(files.len(), 1);
            assert_eq!(files[0].filename, name);
            assert_eq!(files[0].sha1, c.file.sha1);
            let link = std::fs::read_link(c.mods().join(&name)).unwrap();
            assert!(link.starts_with(&c.paths.content_root));

            let manifest = c.saved_manifest().await;
            assert_eq!(manifest, c.handle.get_content_manifest().await);
            assert_eq!(manifest.entries.len(), 1);
            let entry = &manifest.entries[0];
            assert_eq!(entry.file_name, "new.jar");
            assert_eq!(entry.id, c.file.sha1);
            assert_eq!(entry.enabled, !disabled);
            assert_eq!(entry.link_kind, Some(LinkKind::Symlink));
            c.assert_other_container_untouched();

            let instance_dir = c.handle.get_instance_dir().await;
            assert!(!instance_dir.join(modpack_update::JOURNAL_DIR).exists());
            assert_eq!(instance_dir.join("mods").exists(), !own_game_dir);
        }
    }

    #[tokio::test]
    async fn exclusive_containers_keep_the_new_version_as_a_private_copy() {
        let c = container(false, false, ContentStorage::Exclusive).await;
        c.update().await.unwrap();
        let installed = c.mods().join("new.jar");
        assert!(std::fs::symlink_metadata(&installed).unwrap().is_file());
        let manifest = c.saved_manifest().await;
        assert_eq!(manifest.entries[0].id, c.file.sha1);
        assert_eq!(manifest.entries[0].link_kind, Some(LinkKind::Copy));
        // Nothing new is published: only the blob of the other container exists.
        let blobs = std::fs::read_dir(c.old_blob.parent().unwrap()).unwrap();
        assert!(
            !blobs
                .flatten()
                .any(|blob| blob.file_name().to_string_lossy().starts_with(&c.file.sha1))
        );
    }

    #[tokio::test]
    async fn mods_outside_the_manifest_are_replaced_without_adding_them() {
        let c = container(false, false, ContentStorage::Global).await;
        c.handle
            .set_content_manifest(ContainerManifest::default())
            .await;
        c.update().await.unwrap();
        assert!(
            std::fs::symlink_metadata(c.mods().join("new.jar"))
                .unwrap()
                .is_file()
        );
        assert!(c.handle.get_content_manifest().await.entries.is_empty());
        c.assert_other_container_untouched();
    }

    #[tokio::test]
    async fn links_leaving_the_store_and_dangling_links_are_rejected() {
        use std::os::unix::fs::symlink;
        for dangling in [false, true] {
            let c = container(false, false, ContentStorage::Global).await;
            let outside = c.temp.path().join("outside.jar");
            if !dangling {
                jar(&outside, "outside", "1");
            }
            // A path that only looks like the store must not pass either.
            let sneaky = c.paths.content_root.join("../outside.jar");
            symlink(&sneaky, c.mods().join("linked.jar")).unwrap();
            let error = c.update().await.unwrap_err();
            assert!(error.contains("Enlace no permitido"), "{error}");
            assert_eq!(outside.exists(), !dangling);
            assert!(c.mods().join("old.jar").exists());
        }
    }

    #[tokio::test]
    async fn a_linked_mods_folder_is_rejected_even_inside_the_store() {
        let c = container(false, false, ContentStorage::Global).await;
        std::fs::rename(c.mods(), c.paths.content_root.join("moved")).unwrap();
        std::os::unix::fs::symlink(c.paths.content_root.join("moved"), c.mods()).unwrap();
        assert!(c.update().await.is_err());
        assert!(c.paths.resolve("mods/old.jar").is_err());
    }

    async fn assert_restored(c: &Container, before: &ContainerManifest) {
        let files = scan(&c.paths).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].filename, c.request.filename);
        assert_eq!(files[0].sha1, c.request.expected_sha1);
        assert_eq!(&c.saved_manifest().await, before);
        let instance_dir = c.handle.get_instance_dir().await;
        assert!(!instance_dir.join(modpack_update::JOURNAL_DIR).exists());
        c.assert_other_container_untouched();
    }

    #[tokio::test]
    async fn a_failed_publish_restores_files_and_manifest() {
        for disabled in [false, true] {
            let c = container(disabled, true, ContentStorage::Global).await;
            let before = c.saved_manifest().await;
            // A folder where the new blob goes makes publishing fail.
            let blob = c.old_blob.with_file_name(format!("{}.jar", c.file.sha1));
            std::fs::create_dir_all(blob.join("busy")).unwrap();
            let error = c.update().await.unwrap_err();
            assert!(error.contains(&c.file.sha1), "{error}");
            assert_restored(&c, &before).await;
            assert_eq!(c.handle.get_content_manifest().await, before);
        }
    }

    #[tokio::test]
    async fn a_failed_manifest_save_restores_files_and_manifest() {
        let c = container(false, true, ContentStorage::Global).await;
        let before = c.saved_manifest().await;
        // An entry that does not validate makes `InstanceData::save` fail.
        let mut invalid = before.clone();
        invalid.entries.push(ContainerContentEntry {
            file_name: "../escape.jar".into(),
            ..before.entries[0].clone()
        });
        c.handle.set_content_manifest(invalid.clone()).await;
        let error = c.update().await.unwrap_err();
        assert!(error.contains("manifiesto"), "{error}");
        assert_restored(&c, &before).await;
        assert_eq!(c.handle.get_content_manifest().await, invalid);
    }

    #[tokio::test]
    async fn an_interrupted_swap_is_undone_on_startup() {
        for disabled in [false, true] {
            let c = container(disabled, true, ContentStorage::Global).await;
            let before = c.saved_manifest().await;
            let root = c.handle.get_instance_dir().await;
            let (name, mut operations) = plan_change(
                &root,
                &c.paths,
                &c.temp.path().join("stage"),
                &c.request,
                &c.file,
                &scan(&c.paths).unwrap(),
            )
            .unwrap();
            operations.entry("mods/new.jar".into()).or_insert(None);
            swap_files(&root, &c.paths, "1.21", before.clone(), &name, &operations)
                .unwrap()
                .unwrap();
            assert!(c.handle.try_lock_files().is_err());
            modpack_update::recover(&root).unwrap();
            assert_restored(&c, &before).await;
        }
    }

    #[tokio::test]
    async fn a_disabled_update_never_overwrites_an_enabled_file_with_that_name() {
        let c = container(true, false, ContentStorage::Global).await;
        let unrelated = c.mods().join("new.jar");
        jar(&unrelated, "unrelated", "1");
        let bytes = std::fs::read(&unrelated).unwrap();
        let error = c.update().await.unwrap_err();
        assert!(error.contains("llamado new.jar"), "{error}");
        assert_eq!(std::fs::read(&unrelated).unwrap(), bytes);
        assert!(c.mods().join("old.jar.disabled").exists());
    }
}
