use super::*;

#[test]
fn stores_content_addressed_images_once() {
    let dir = tempfile::tempdir().unwrap();
    let first = store_in(dir.path(), b"png bytes", "png").unwrap();
    let second = store_in(dir.path(), b"png bytes", "png").unwrap();

    assert_eq!(first, second);
    assert_eq!(std::fs::read(&first).unwrap(), b"png bytes");
    assert_eq!(first.extension().unwrap(), "png");
}

#[test]
fn different_content_gets_a_different_file() {
    let dir = tempfile::tempdir().unwrap();
    let first = store_in(dir.path(), b"first", "png").unwrap();
    let second = store_in(dir.path(), b"second", "png").unwrap();

    assert_ne!(first, second);
    assert_eq!(std::fs::read(&second).unwrap(), b"second");
}

#[test]
fn rejects_empty_images() {
    let dir = tempfile::tempdir().unwrap();
    assert!(store_in(dir.path(), b"", "png").is_err());
}

#[test]
fn concurrent_writes_are_stored_whole() {
    let dir = tempfile::tempdir().unwrap();
    let handles: Vec<_> = (0..8u8)
        .map(|seed| {
            let dir = dir.path().to_path_buf();
            std::thread::spawn(move || {
                let bytes = vec![seed; 1024];
                (store_in(&dir, &bytes, "png").unwrap(), bytes)
            })
        })
        .collect();

    for handle in handles {
        let (path, bytes) = handle.join().unwrap();
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn truncated_images_are_written_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = store_in(dir.path(), b"png bytes", "png").unwrap();
    std::fs::write(&path, b"").unwrap();

    assert_eq!(store_in(dir.path(), b"png bytes", "png").unwrap(), path);
    assert_eq!(std::fs::read(&path).unwrap(), b"png bytes");
}

#[test]
fn pruning_waits_for_the_interval() {
    let dir = tempfile::tempdir().unwrap();
    let count = || std::fs::read_dir(dir.path()).unwrap().count();
    store_in(dir.path(), b"first", "png").unwrap();
    for i in 0..MAX_CACHE_ENTRIES {
        std::fs::write(dir.path().join(format!("{i}.png")), b"x").unwrap();
    }

    store_in(dir.path(), b"second", "png").unwrap();
    assert_eq!(count(), MAX_CACHE_ENTRIES + 2);

    CACHE_STATE.lock().remove(dir.path());
    store_in(dir.path(), b"third", "png").unwrap();
    assert_eq!(count(), MAX_CACHE_ENTRIES);
}
