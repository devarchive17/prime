use super::*;

async fn fixture() -> (tempfile::TempDir, Arc<InstanceManager>) {
    let temp = tempfile::tempdir().unwrap();
    let instance_dir = temp.path().join("instances");
    tokio_fs::create_dir(&instance_dir).await.unwrap();
    let manager = Arc::new(InstanceManager {
        instances: Arc::new(RwLock::new(HashMap::new())),
        instance_dir: parking_lot::RwLock::new(instance_dir),
        _sync_handle: tokio::spawn(async {}),
    });
    (temp, manager)
}

async fn create(manager: &InstanceManager) -> InstanceHandle {
    manager
        .create_instance(
            "Pack".into(),
            "1.21".into(),
            None,
            crate::services::container::ContentStorage::Exclusive,
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn create_instance_uses_explicit_initial_storage() {
    let (_temp, manager) = fixture().await;
    let global = manager
        .create_instance(
            "Global".into(),
            "1.21".into(),
            None,
            crate::services::container::ContentStorage::Global,
        )
        .await
        .unwrap();
    assert_eq!(
        global.get_content_manifest().await.content_storage,
        crate::services::container::ContentStorage::Global
    );
    let exclusive = manager
        .create_instance(
            "Exclusive".into(),
            "1.21".into(),
            None,
            crate::services::container::ContentStorage::Exclusive,
        )
        .await
        .unwrap();
    assert_eq!(
        exclusive.get_content_manifest().await.content_storage,
        crate::services::container::ContentStorage::Exclusive
    );
}

#[tokio::test]
async fn deleted_handles_cannot_save_or_touch_a_replacement_with_the_same_name() {
    let (_temp, manager) = fixture().await;
    let old = create(&manager).await;
    let stale = old.clone();
    stale.set_pinned(true).await;
    let dir = old.get_instance_dir().await;
    manager.delete_instance(&old.uuid).await.unwrap();
    assert!(!dir.exists());
    assert!(manager.get_handle(&old.uuid).await.is_none());
    assert!(stale.try_lock_files().is_err());
    assert_eq!(
        stale.save_if_dirty().await.unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    assert!(!dir.exists());

    let replacement = create(&manager).await;
    let manifest = tokio_fs::read(dir.join("instance.cub")).await.unwrap();
    stale.set_icon(Some("old.png".into())).await;
    assert!(stale.save_if_dirty().await.is_err());
    assert!(manager.delete_instance(&old.uuid).await.is_err());
    assert_eq!(
        tokio_fs::read(dir.join("instance.cub")).await.unwrap(),
        manifest
    );
    assert_ne!(replacement.uuid, old.uuid);
    assert_eq!(manager.count().await, 1);
}

#[tokio::test]
async fn deletion_rejects_an_active_file_operation_without_changing_disk_or_memory() {
    let (_temp, manager) = fixture().await;
    let handle = create(&manager).await;
    let guard = handle.try_lock_files().unwrap();
    handle.set_pinned(true).await;
    guard.save_if_dirty().await.unwrap();
    assert!(manager.delete_instance(&handle.uuid).await.is_err());
    assert!(
        handle
            .get_instance_dir()
            .await
            .join("instance.cub")
            .is_file()
    );
    assert_eq!(manager.count().await, 1);
    drop(guard);
    manager.delete_instance(&handle.uuid).await.unwrap();
}

#[tokio::test]
async fn failed_quarantine_keeps_the_complete_instance_and_allows_retry() {
    let (_temp, manager) = fixture().await;
    let handle = create(&manager).await;
    let dir = handle.get_instance_dir().await;
    tokio_fs::write(dir.join("world.dat"), "world data")
        .await
        .unwrap();
    let trash = trash_dir(&manager.base_dir());
    tokio_fs::write(&trash, "blocked destination")
        .await
        .unwrap();
    assert!(manager.delete_instance(&handle.uuid).await.is_err());
    assert_eq!(
        tokio_fs::read_to_string(dir.join("world.dat"))
            .await
            .unwrap(),
        "world data"
    );
    assert!(dir.join("instance.cub").is_file());
    assert_eq!(manager.count().await, 1);
    assert!(handle.try_lock_files().is_ok());
    handle.set_pinned(true).await;
    handle.save_if_dirty().await.unwrap();
    tokio_fs::remove_file(&trash).await.unwrap();
    manager.delete_instance(&handle.uuid).await.unwrap();
    assert!(!dir.exists());
}

#[tokio::test]
async fn missing_directory_can_be_deleted_and_autosave_never_recreates_it() {
    let (_temp, manager) = fixture().await;
    let handle = create(&manager).await;
    let dir = handle.get_instance_dir().await;
    tokio_fs::remove_dir_all(&dir).await.unwrap();
    handle.set_pinned(true).await;
    assert_eq!(
        handle.save_if_dirty().await.unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    assert!(!dir.exists());
    // A missing folder must not allow two live UUIDs to share the same path.
    assert!(
        manager
            .create_instance(
                "Pack".into(),
                "1.21".into(),
                None,
                crate::services::container::ContentStorage::Exclusive
            )
            .await
            .is_err()
    );
    manager.delete_instance(&handle.uuid).await.unwrap();
    assert_eq!(manager.count().await, 0);
}

#[tokio::test]
async fn quarantine_is_recoverable_and_cleanup_does_not_touch_live_instances() {
    let (_temp, manager) = fixture().await;
    let handle = create(&manager).await;
    let dir = handle.get_instance_dir().await;
    let trash = trash_dir(&manager.base_dir());
    quarantine_instance(&dir, &trash, &handle.uuid)
        .await
        .unwrap();
    assert!(!dir.exists());
    assert!(
        trash
            .join(handle.uuid.as_ref())
            .join("instance.cub")
            .is_file()
    );
    tokio_fs::create_dir(&dir).await.unwrap();
    tokio_fs::write(dir.join("new-world"), "keep")
        .await
        .unwrap();
    tokio_fs::create_dir(trash.join("unrelated")).await.unwrap();
    cleanup_deleted_instances(&trash).await;
    assert!(!trash.join(handle.uuid.as_ref()).exists());
    assert!(trash.join("unrelated").is_dir());
    assert_eq!(
        tokio_fs::read_to_string(dir.join("new-world"))
            .await
            .unwrap(),
        "keep"
    );
    cleanup_deleted_instances(&trash).await;
}

#[tokio::test]
async fn concurrent_creates_reserve_a_name_once() {
    let (_temp, manager) = fixture().await;
    let (a, b) = tokio::join!(
        manager.create_instance(
            "Pack".into(),
            "1.21".into(),
            None,
            crate::services::container::ContentStorage::Exclusive
        ),
        manager.create_instance(
            "Pack".into(),
            "1.21".into(),
            None,
            crate::services::container::ContentStorage::Exclusive
        ),
    );
    assert_ne!(a.is_ok(), b.is_ok());
    assert_eq!(manager.count().await, 1);
}

#[tokio::test]
async fn admitted_deletion_finishes_when_the_caller_is_cancelled() {
    let (_temp, manager) = fixture().await;
    let handle = create(&manager).await;
    let dir = handle.get_instance_dir().await;
    let mut deletion = Box::pin(manager.delete_instance(&handle.uuid));
    assert!(futures::poll!(deletion.as_mut()).is_pending());
    drop(deletion);
    time::timeout(Duration::from_secs(2), async {
        while manager.get_handle(&handle.uuid).await.is_some() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!dir.exists());
    assert!(handle.save_if_dirty().await.is_err());
}

#[tokio::test]
async fn failed_cleanup_retains_the_pending_entry_for_a_later_retry() {
    let (_temp, manager) = fixture().await;
    let trash = trash_dir(&manager.base_dir());
    tokio_fs::create_dir(&trash).await.unwrap();
    let pending = trash.join(uuid::Uuid::new_v4().to_string());
    // An unexpected file cannot be removed with remove_dir_all on any platform.
    tokio_fs::write(&pending, "blocked cleanup").await.unwrap();
    cleanup_deleted_instances(&trash).await;
    assert!(pending.exists());
    tokio_fs::remove_file(&pending).await.unwrap();
    tokio_fs::create_dir(&pending).await.unwrap();
    tokio_fs::write(pending.join("instance.cub"), "pending")
        .await
        .unwrap();
    cleanup_deleted_instances(&trash).await;
    assert!(!pending.exists());
}

#[tokio::test]
async fn quarantine_rejects_external_paths_and_untrusted_uuids() {
    let (temp, manager) = fixture().await;
    let outside = temp.path().join("outside");
    tokio_fs::create_dir(&outside).await.unwrap();
    tokio_fs::write(outside.join("sentinel"), b"unchanged")
        .await
        .unwrap();
    let handle = create(&manager).await;
    let trash = trash_dir(&manager.base_dir());
    assert!(
        quarantine_instance(&outside, &trash, &handle.uuid)
            .await
            .is_err()
    );
    assert!(
        quarantine_instance(&handle.get_instance_dir().await, &trash, "../../outside")
            .await
            .is_err()
    );
    assert!(handle.get_instance_dir().await.is_dir());
    assert_eq!(
        tokio_fs::read(outside.join("sentinel")).await.unwrap(),
        b"unchanged"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn cleanup_and_quarantine_refuse_a_symlinked_trash_directory() {
    let (temp, manager) = fixture().await;
    let outside = temp.path().join("outside");
    let victim = outside.join(uuid::Uuid::new_v4().to_string());
    tokio_fs::create_dir_all(&victim).await.unwrap();
    tokio_fs::write(victim.join("sentinel"), b"unchanged")
        .await
        .unwrap();
    let trash = trash_dir(&manager.base_dir());
    std::os::unix::fs::symlink(&outside, &trash).unwrap();
    let handle = create(&manager).await;
    assert!(manager.delete_instance(&handle.uuid).await.is_err());
    cleanup_deleted_instances(&trash).await;
    assert!(handle.get_instance_dir().await.is_dir());
    assert_eq!(
        tokio_fs::read(victim.join("sentinel")).await.unwrap(),
        b"unchanged"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn deletion_staging_stays_inside_a_symlinked_instance_root() {
    let temp = tempfile::tempdir().unwrap();
    let physical = temp.path().join("physical");
    tokio_fs::create_dir(&physical).await.unwrap();
    let logical = temp.path().join("instances");
    std::os::unix::fs::symlink(&physical, &logical).unwrap();
    let manager = InstanceManager {
        instances: Arc::new(RwLock::new(HashMap::new())),
        instance_dir: parking_lot::RwLock::new(logical.clone()),
        _sync_handle: tokio::spawn(async {}),
    };
    let handle = create(&manager).await;
    let trash = trash_dir(&logical);
    assert!(validate_instance_name(DELETION_DIR).is_err());
    quarantine_instance(&handle.get_instance_dir().await, &trash, &handle.uuid)
        .await
        .unwrap();
    assert!(
        physical
            .join(DELETION_DIR)
            .join(handle.uuid.as_ref())
            .is_dir()
    );
    cleanup_deleted_instances(&trash).await;
    assert!(logical.is_symlink());
    assert!(!physical.join("Pack").exists());
}

#[test]
fn kill_request_survives_cleanup_before_the_signal_is_received() {
    let id = uuid::Uuid::new_v4().to_string();
    let (tx, mut rx) = oneshot::channel();
    let requested = register_kill_sender(&id, tx);

    assert!(!requested.load(Ordering::Acquire));
    assert!(signal_kill(&id));
    unregister_kill_sender(&id);
    assert!(requested.load(Ordering::Acquire));
    assert_eq!(rx.try_recv(), Ok(()));
    assert!(!signal_kill(&id));
}

#[test]
fn unregistering_does_not_count_as_a_kill_request() {
    let id = uuid::Uuid::new_v4().to_string();
    let (tx, mut rx) = oneshot::channel();
    let requested = register_kill_sender(&id, tx);

    unregister_kill_sender(&id);
    assert!(!requested.load(Ordering::Acquire));
    assert_eq!(rx.try_recv(), Err(oneshot::error::TryRecvError::Closed));
    assert!(!signal_kill(&id));
}

#[test]
fn a_new_execution_does_not_inherit_a_previous_kill_request() {
    let id = uuid::Uuid::new_v4().to_string();
    let (old_tx, _old_rx) = oneshot::channel();
    let old_requested = register_kill_sender(&id, old_tx);
    assert!(signal_kill(&id));

    let (new_tx, _new_rx) = oneshot::channel();
    let new_requested = register_kill_sender(&id, new_tx);
    unregister_kill_sender(&id);
    assert!(old_requested.load(Ordering::Acquire));
    assert!(!new_requested.load(Ordering::Acquire));
}

#[test]
fn signaling_a_closed_receiver_returns_false() {
    let id = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = oneshot::channel();
    register_kill_sender(&id, tx);
    drop(rx);
    assert!(!signal_kill(&id));
}

#[cfg(unix)]
#[tokio::test]
async fn deleting_an_instance_does_not_follow_symlinks_out_of_it() {
    let (temp, manager) = fixture().await;
    let handle = create(&manager).await;
    let dir = handle.get_instance_dir().await;

    let outside_dir = temp.path().join("outside-dir");
    tokio_fs::create_dir(&outside_dir).await.unwrap();
    tokio_fs::write(outside_dir.join("keep.txt"), b"keep")
        .await
        .unwrap();
    let outside_file = temp.path().join("outside.jar");
    tokio_fs::write(&outside_file, b"jar").await.unwrap();

    std::os::unix::fs::symlink(&outside_dir, dir.join("linked-dir")).unwrap();
    std::os::unix::fs::symlink(&outside_file, dir.join("linked.jar")).unwrap();

    manager.delete_instance(&handle.uuid).await.unwrap();

    assert!(!dir.exists());
    assert_eq!(
        tokio_fs::read(outside_dir.join("keep.txt")).await.unwrap(),
        b"keep"
    );
    assert_eq!(tokio_fs::read(&outside_file).await.unwrap(), b"jar");
}

#[tokio::test]
async fn deleting_containers_keeps_global_blobs_and_other_container_copies() {
    let (temp, manager) = fixture().await;
    let exclusive = manager
        .create_instance(
            "Exclusive".into(),
            "1.21".into(),
            None,
            crate::services::container::ContentStorage::Exclusive,
        )
        .await
        .unwrap();
    let global = manager
        .create_instance(
            "Global".into(),
            "1.21".into(),
            None,
            crate::services::container::ContentStorage::Exclusive,
        )
        .await
        .unwrap();
    let other = manager
        .create_instance(
            "Other".into(),
            "1.21".into(),
            None,
            crate::services::container::ContentStorage::Exclusive,
        )
        .await
        .unwrap();

    let exclusive_dir = exclusive.get_instance_dir().await;
    let exclusive_mod = exclusive_dir.join("mods/only-exclusive.jar");
    tokio_fs::create_dir_all(exclusive_mod.parent().unwrap())
        .await
        .unwrap();
    tokio_fs::write(&exclusive_mod, b"exclusive-bytes")
        .await
        .unwrap();

    let blob_dir = temp.path().join("shared-library");
    tokio_fs::create_dir_all(&blob_dir).await.unwrap();
    let blob = blob_dir.join("global.jar");
    tokio_fs::write(&blob, b"global-bytes").await.unwrap();
    let global_dir = global.get_instance_dir().await;
    let global_link = global_dir.join("mods/global.jar");
    tokio_fs::create_dir_all(global_link.parent().unwrap())
        .await
        .unwrap();
    std::fs::hard_link(&blob, &global_link).unwrap();

    let other_dir = other.get_instance_dir().await;
    let other_copy = other_dir.join("mods/only-exclusive.jar");
    tokio_fs::create_dir_all(other_copy.parent().unwrap())
        .await
        .unwrap();
    tokio_fs::copy(&exclusive_mod, &other_copy).await.unwrap();

    manager.delete_instance(&exclusive.uuid).await.unwrap();
    assert!(!exclusive_dir.exists());
    assert!(other_copy.is_file());
    assert_eq!(std::fs::read(&other_copy).unwrap(), b"exclusive-bytes");

    manager.delete_instance(&global.uuid).await.unwrap();
    assert!(!global_dir.exists());
    assert!(blob.is_file());
    assert_eq!(std::fs::read(&blob).unwrap(), b"global-bytes");
    assert!(other_copy.is_file());
    assert_eq!(std::fs::read(&other_copy).unwrap(), b"exclusive-bytes");
}

#[tokio::test]
async fn deleting_an_instance_keeps_shared_content_blobs() {
    let (temp, manager) = fixture().await;
    let handle = create(&manager).await;
    let dir = handle.get_instance_dir().await;
    let blob_dir = temp.path().join("store con espacios ñ");
    tokio_fs::create_dir_all(&blob_dir).await.unwrap();
    let blob = blob_dir.join("blob ñ.jar");
    tokio_fs::write(&blob, b"mod-bytes").await.unwrap();
    let mods = dir.join("mods");
    tokio_fs::create_dir_all(&mods).await.unwrap();
    let linked = mods.join("mod ñandú.jar");
    std::fs::hard_link(&blob, &linked).unwrap();

    manager.delete_instance(&handle.uuid).await.unwrap();

    assert!(!dir.exists());
    assert!(blob.is_file());
    assert_eq!(std::fs::read(&blob).unwrap(), b"mod-bytes");
}

#[cfg(windows)]
#[tokio::test]
async fn windows_deleting_an_instance_unlinks_junctions_without_touching_the_target() {
    let (temp, manager) = fixture().await;
    let handle = create(&manager).await;
    let dir = handle.get_instance_dir().await;
    let outside = temp.path().join("store outside");
    tokio_fs::create_dir(&outside).await.unwrap();
    tokio_fs::write(outside.join("blob.jar"), b"mod-bytes")
        .await
        .unwrap();
    let junction = dir.join("mods");
    let created = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&junction)
        .arg(&outside)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !created {
        eprintln!("skipping Windows junction test: mklink /J unavailable");
        return;
    }

    manager.delete_instance(&handle.uuid).await.unwrap();

    assert!(!dir.exists());
    assert_eq!(
        std::fs::read(outside.join("blob.jar")).unwrap(),
        b"mod-bytes"
    );
}
