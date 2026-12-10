use super::rename_mod_file;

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
