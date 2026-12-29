use super::*;

/// Si el manifiesto no se puede guardar, vuelven el manifiesto y los archivos.
#[tokio::test]
async fn a_failed_save_restores_manifest_and_files() {
    let temp = tempfile::tempdir().unwrap();
    let instances = temp.path().join("instances");
    std::fs::create_dir(&instances).unwrap();
    let manager = InstanceManager::detached(instances);
    let handle = manager
        .create_instance(
            "Pack".into(),
            "1.20.1".into(),
            None,
            ContentStorage::Exclusive,
        )
        .await
        .unwrap();
    let dir = handle.get_instance_dir().await;
    std::fs::create_dir_all(dir.join("mods")).unwrap();
    std::fs::write(dir.join("mods/viejo.jar"), b"viejo").unwrap();

    let staging = temp.path().join("staging");
    std::fs::create_dir_all(staging.join("mods")).unwrap();
    std::fs::write(staging.join("mods/nuevo.jar"), b"nuevo").unwrap();
    let mut swap = FolderSwap::new(&dir).unwrap();
    swap.clear().unwrap();
    swap.place("mods", &staging.join("mods"), &staging).unwrap();
    // Una carpeta en el sitio de `instance.cub` impide guardar.
    std::fs::remove_file(dir.join("instance.cub")).unwrap();
    std::fs::create_dir_all(dir.join("instance.cub/x")).unwrap();
    let previous = handle.get_content_manifest().await;
    let guard = handle.try_lock_files().unwrap();
    let entry: ContainerContentEntry = serde_json::from_value(serde_json::json!({
        "id": "0123456789abcdef0123456789abcdef01234567",
        "fileName": "nuevo.jar", "kind": "mod", "enabled": true, "addedAt": 0,
    }))
    .unwrap();

    assert!(
        publish_content(&handle, &guard, vec![entry], swap)
            .await
            .is_err()
    );

    assert_eq!(
        handle.get_content_manifest().await.entries.len(),
        previous.entries.len()
    );
    assert_eq!(std::fs::read(dir.join("mods/viejo.jar")).unwrap(), b"viejo");
    assert!(!dir.join("mods/nuevo.jar").exists());
}
