use super::source::read_instance;
use super::*;
use crate::services::skin_closet_manager::{MAX_ENTRIES_PER_USER, SkinClosetData, SkinClosetEntry};
use launchwerk::MinecraftUser;
use serde_json::json;
use std::cell::{Cell, RefCell};

const ALL: Selection = Selection {
    instances: true,
    settings: true,
    accounts: true,
    skins: true,
    themes: true,
    others: true,
};
const SURVIVAL: &str = "11111111-1111-4111-8111-111111111111";
const GLOBAL: &str = "22222222-2222-4222-8222-222222222222";

struct Fixture {
    dir: tempfile::TempDir,
    target: Target,
}

fn write(path: PathBuf, content: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Contenido y fecha de cada archivo, para comprobar que nada cambió.
fn snapshot(root: &Path) -> BTreeMap<PathBuf, (Vec<u8>, std::time::SystemTime)> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).unwrap();
        if meta.is_dir() {
            files.extend(snapshot(&path));
        } else if meta.is_symlink() {
            let link = fs::read_link(&path).unwrap();
            let bytes = link.as_os_str().as_encoded_bytes().to_vec();
            files.insert(path, (bytes, meta.modified().unwrap()));
        } else {
            files.insert(
                path.clone(),
                (fs::read(&path).unwrap(), meta.modified().unwrap()),
            );
        }
    }
    files
}

fn codes(report: &Report) -> Vec<String> {
    report
        .issues
        .iter()
        .map(|issue| serde_json::from_str::<Value>(&issue.error).unwrap()["code"].to_string())
        .map(|code| code.trim_matches('"').to_string())
        .collect()
}

impl Fixture {
    /// Datos con el formato de CubicLauncher v39.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join(".papilauncherprime");
        let fixture = Self {
            target: Target {
                instances: data.join("instances"),
                shared: data.join("shared"),
                data,
            },
            dir,
        };
        fs::create_dir_all(&fixture.target.instances).unwrap();
        let root = fixture.root();
        let survival = root.join("instances/Survival");
        fixture.instance(
            "Survival",
            json!({
                "name": "Survival", "version": "1.20.1", "uuid": SURVIVAL, "last_played": 7,
                "icon": survival.join("icon.png"), "cover_image": survival.join("cover.jpg"),
                "future_field": {"kept": true},
            }),
        );
        write(survival.join("icon.png"), "icon");
        write(survival.join("saves/World/level.dat"), "world");
        write(
            survival.join(".papi-off/worlds/Off/level.dat"),
            "disabled world",
        );
        write(survival.join("mods/a.jar"), "mod");
        write(survival.join("mods/b.jar.disabled"), "disabled mod");
        write(survival.join("config/a.toml"), "config");
        write(survival.join("shaderpacks/s.zip"), "shader");
        write(survival.join("screenshots/1.png"), "shot");
        write(survival.join("logs/latest.log"), "log");
        write(root.join("shared/content/mods/abc.jar"), "library mod");
        for folder in ["libraries", "assets", "natives", "runtimes"] {
            write(root.join("shared").join(folder).join("x"), "download");
        }
        write(
            root.join("shared/versions/1.20.1/1.20.1.json"),
            json!({"downloads": {"client": {"url": "https://piston-data.mojang.com/c.jar"}}})
                .to_string(),
        );
        write(
            root.join("shared/versions/fabric-loader-0.15.11-1.20.1/x.json"),
            "{}",
        );
        for folder in ["cache", "logs", "crash-reports"] {
            write(root.join(folder).join("x"), "regenerable");
        }
        write(root.join("skins/uuid/skin.png"), "skin");
        write(root.join("wallpapers/wallpaper_1.jpg"), "wallpaper");
        write(root.join("themes/mine/theme.json"), "{}");
        fixture.settings(json!({
            "user": [
                {"username": "Alex", "uuid": "", "user_type": "Cracked",
                 "offline_skin_path": root.join("skins/uuid/skin.png")},
                {"username": "Online", "uuid": "33333333-3333-4333-8333-333333333333",
                 "user_type": "Microsoft"},
            ],
            "active_user_idx": 1, "min_memory": 2048, "max_memory": 6144,
            "theme": "user:mine", "language": "en",
            "custom_wallpaper": root.join("wallpapers/wallpaper_1.jpg"),
            "favorite_instances": [SURVIVAL],
        }));
        fixture
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join(".cubic")
    }

    fn instance(&self, folder: &str, data: Value) {
        write(
            self.root()
                .join("instances")
                .join(folder)
                .join("instance.cub"),
            data.to_string(),
        );
    }

    fn settings(&self, settings: Value) {
        write(
            self.root().join("settings/settings.cub"),
            settings.to_string(),
        );
    }

    fn source(&self) -> Source {
        Source::open(&self.root(), &self.target.data)
            .unwrap()
            .unwrap()
    }

    fn copy(&self, selection: Selection) -> Copied {
        self.try_copy(selection, &[(PathBuf::from("/"), u64::MAX)])
            .unwrap()
    }

    fn try_copy(&self, selection: Selection, disks: &[(PathBuf, u64)]) -> Result<Copied, String> {
        let cancelled = AtomicBool::new(false);
        let mut control = Control::new(&cancelled, &|_| {});
        copy_files(&self.source(), &self.target, selection, disks, &mut control)
    }

    fn import(&self) -> Report {
        let copied = self.copy(ALL);
        finish(&self.source(), &self.target, ALL, &copied.report).unwrap();
        copied.report
    }

    fn pending(&self) -> bool {
        describe(&self.source(), &self.target).pending
    }

    /// Botón "Sí, pasarlos", con una papelera de prueba.
    fn import_and_discard(&self, selection: Selection) -> (Report, TrashResult) {
        let source = self.source();
        let before = root_fingerprint(&source);
        let copied = self.copy(selection);
        let trash = self.dir.path().join("Trash");
        let result = discard(
            &source,
            before.as_deref(),
            selection,
            &copied.report,
            copied.linked,
            |path| fake_trash(&trash, path),
        );
        (copied.report, result)
    }

    fn assert_kept(&self, selection: Selection, reason: &str) {
        let before = snapshot(&self.root());
        let (_, trash) = self.import_and_discard(selection);
        assert!(!trash.moved);
        assert_eq!(trash.reason, Some(reason));
        assert_eq!(snapshot(&self.root()), before);
    }
}

#[cfg(target_os = "linux")]
fn fake_trash(trash: &Path, path: &Path) -> Result<(), String> {
    trash::trash_into(trash, path)
}

#[cfg(not(target_os = "linux"))]
fn fake_trash(trash: &Path, path: &Path) -> Result<(), String> {
    fs::create_dir_all(trash).unwrap();
    fs::rename(path, trash.join("files")).map_err(|e| e.to_string())
}

#[test]
fn copies_what_cannot_be_downloaded_and_leaves_the_source_untouched() {
    let f = Fixture::new();
    let before = snapshot(&f.root());
    let report = f.import();
    assert!(report.issues.is_empty(), "{report:?}");
    assert_eq!(report.instances, ["Survival"]);
    assert_eq!(snapshot(&f.root()), before);

    let copy = f.target.instances.join("Survival");
    for (file, content) in [
        ("saves/World/level.dat", "world"),
        (".papi-off/worlds/Off/level.dat", "disabled world"),
        ("mods/a.jar", "mod"),
        ("mods/b.jar.disabled", "disabled mod"),
        ("config/a.toml", "config"),
        ("shaderpacks/s.zip", "shader"),
        ("screenshots/1.png", "shot"),
    ] {
        assert_eq!(read(copy.join(file)), content);
    }
    let data = read_instance(&copy).unwrap();
    assert_eq!(data["uuid"], SURVIVAL);
    assert_eq!(data["icon"], copy.join("icon.png").to_str().unwrap());
    assert_eq!(
        data["cover_image"],
        copy.join("cover.jpg").to_str().unwrap()
    );
    assert_eq!(data["future_field"]["kept"], true);
    assert_eq!(
        read(f.target.shared.join("content/mods/abc.jar")),
        "library mod"
    );
    assert_eq!(read(f.target.data.join("skins/uuid/skin.png")), "skin");
    assert_eq!(
        read(f.target.data.join("wallpapers/wallpaper_1.jpg")),
        "wallpaper"
    );
    assert!(f.target.data.join("themes/mine/theme.json").is_file());
}

#[test]
fn game_files_java_caches_and_logs_are_not_copied_nor_reported() {
    let f = Fixture::new();
    let report = f.import();
    assert!(report.issues.is_empty());
    for path in ["cache", "logs", "crash-reports"] {
        assert!(!f.target.data.join(path).exists(), "{path}");
        assert!(!f.target.archive().join(path).exists(), "{path}");
    }
    for path in ["versions", "libraries", "assets", "natives", "runtimes"] {
        assert!(!f.target.shared.join(path).exists(), "{path}");
        assert!(
            !f.target.archive().join("shared").join(path).exists(),
            "{path}"
        );
    }
    assert!(!f.target.instances.join("Survival/logs").exists());
}

#[test]
fn unknown_files_and_hand_made_versions_are_archived() {
    let f = Fixture::new();
    write(f.root().join("notes/list.txt"), "notes");
    write(f.root().join("instances/loose.zip"), "backup");
    write(f.root().join("instances/Old backup/world.zip"), "old");
    write(f.root().join("shared/versions/Custom/Custom.json"), "{}");
    write(f.root().join("shared/extra.bin"), "extra");
    let report = f.import();
    assert!(report.issues.is_empty(), "{report:?}");
    let archive = report.archive.unwrap();
    assert_eq!(read(archive.join("notes/list.txt")), "notes");
    assert_eq!(read(archive.join("instances/loose.zip")), "backup");
    assert_eq!(read(archive.join("instances/Old backup/world.zip")), "old");
    assert_eq!(
        read(archive.join("shared/versions/Custom/Custom.json")),
        "{}"
    );
    assert_eq!(read(archive.join("shared/extra.bin")), "extra");
    assert!(archive.join("settings/settings.cub").is_file());
    assert!(!archive.join("shared/versions/1.20.1").exists());
    assert!(!archive.join("instances/Survival").exists());
}

#[test]
fn repeating_the_import_does_not_duplicate_anything() {
    let f = Fixture::new();
    assert!(f.pending());
    f.import();
    assert!(!f.pending());
    let first = snapshot(&f.target.data);
    let report = f.import();
    assert!(report.issues.is_empty(), "{report:?}");
    assert!(report.instances.is_empty());
    assert_eq!(report.unchanged, 1);
    let names = |files: &BTreeMap<PathBuf, _>| files.keys().cloned().collect::<Vec<_>>();
    assert_eq!(names(&snapshot(&f.target.data)), names(&first));
}

#[test]
fn existing_prime_data_is_never_overwritten() {
    let f = Fixture::new();
    let own = f.target.instances.join("survival");
    write(own.join("saves/World/level.dat"), "prime world");
    write(
        f.target.data.join("wallpapers/wallpaper_1.jpg"),
        "prime wallpaper",
    );
    write(
        f.target.data.join("themes/mine/theme.json"),
        "{\"prime\":1}",
    );
    let copied = f.copy(ALL);
    assert_eq!(copied.report.instances, ["Survival (2)"]);
    assert_eq!(read(own.join("saves/World/level.dat")), "prime world");
    assert_eq!(
        read(f.target.data.join("wallpapers/wallpaper_1.jpg")),
        "prime wallpaper"
    );
    assert_eq!(
        read(f.target.archive().join("wallpapers/wallpaper_1.jpg")),
        "wallpaper"
    );
    assert_eq!(
        read(f.target.data.join("themes/mine/theme.json")),
        "{\"prime\":1}"
    );
    assert_eq!(
        read(f.target.data.join("themes/mine-cubic/theme.json")),
        "{}"
    );
    assert_eq!(copied.themes["mine"], "mine-cubic");
}

#[test]
fn an_instance_changed_after_importing_is_reported_and_kept() {
    let f = Fixture::new();
    f.import();
    write(
        f.target.instances.join("Survival/saves/World/level.dat"),
        "played in prime",
    );
    write(
        f.root().join("instances/Survival/saves/World/level.dat"),
        "played in cubic",
    );
    let (report, trash) = f.import_and_discard(ALL);
    assert_eq!(codes(&report), ["CUBIC_IMPORT_EXISTS"]);
    assert_eq!(trash.reason, Some("issues"));
    assert_eq!(
        read(f.target.instances.join("Survival/saves/World/level.dat")),
        "played in prime"
    );
}

#[test]
fn lack_of_space_stops_before_copying() {
    let f = Fixture::new();
    let disks = [(PathBuf::from("/"), SPACE_MARGIN)];
    let error = f.try_copy(ALL, &disks).err().unwrap();
    assert!(error.contains("CUBIC_IMPORT_SPACE"), "{error}");
    assert!(snapshot(&f.target.data).is_empty());
}

#[test]
fn space_is_added_up_per_disk() {
    let disk = tempfile::tempdir().unwrap();
    let mount = fs::canonicalize(disk.path()).unwrap();
    let disks = [
        (PathBuf::from("/"), u64::MAX),
        (mount.clone(), SPACE_MARGIN + 100),
    ];
    let (a, b) = (mount.join("a"), mount.join("b/c"));
    assert!(check_space(&[(&a, 50), (&b, 50)], &disks).is_ok());
    assert!(check_space(&[(&a, 50), (&b, 51)], &disks).is_err());
}

#[test]
fn a_cancelled_import_can_be_resumed() {
    let f = Fixture::new();
    f.instance(
        "Second",
        json!({"name": "Second", "version": "1.20.1", "uuid": GLOBAL, "last_played": 1}),
    );
    write(
        f.root().join("instances/Second/saves/W/level.dat"),
        "second",
    );
    let cancelled = AtomicBool::new(false);
    let send = |progress: &Progress| {
        if progress.item == "Survival" {
            cancelled.store(true, Ordering::Relaxed);
        }
    };
    let mut control = Control::new(&cancelled, &send);
    let disks = [(PathBuf::from("/"), u64::MAX)];
    let copied = copy_files(&f.source(), &f.target, ALL, &disks, &mut control).unwrap();
    assert!(copied.report.cancelled);
    assert_eq!(copied.report.instances, ["Second"]);
    assert!(!f.target.instances.join("Survival").exists());
    finish(&f.source(), &f.target, ALL, &copied.report).unwrap();
    assert!(f.pending());

    // Restos de un corte brusco, que no pasa por la limpieza normal.
    write(
        f.target
            .instances
            .join(".papi-import-abc/Survival/mods/a.jar"),
        "half",
    );
    let report = f.import();
    assert_eq!(
        (report.instances.as_slice(), report.unchanged),
        (&["Survival".into()][..], 1)
    );
    assert!(!f.target.instances.join(".papi-import-abc").exists());
    assert!(!f.pending());
}

#[test]
fn a_failed_instance_does_not_stop_the_others_and_is_retried() {
    let f = Fixture::new();
    f.instance(
        "Broken",
        json!({"name": "Broken", "version": "1.20.1", "uuid": GLOBAL, "last_played": "x",
               "min_memory": "not a number"}),
    );
    write(f.root().join("instances/Corrupt/instance.cub"), "{");
    let report = f.import();
    assert_eq!(report.instances, ["Survival"]);
    assert_eq!(
        codes(&report),
        ["CUBIC_IMPORT_INSTANCE", "CUBIC_IMPORT_INSTANCE"]
    );
    assert!(f.pending());
    assert!(!f.target.instances.join("Broken").exists());

    fs::remove_dir_all(f.root().join("instances/Corrupt")).unwrap();
    f.instance(
        "Broken",
        json!({"name": "Broken", "version": "1.20.1", "uuid": GLOBAL, "last_played": 1}),
    );
    let report = f.import();
    assert!(report.issues.is_empty(), "{report:?}");
    assert_eq!(report.instances, ["Broken"]);
}

#[test]
fn an_unfinished_modpack_update_is_not_imported() {
    let f = Fixture::new();
    write(
        f.root()
            .join("instances/Survival")
            .join(JOURNAL_DIR)
            .join("journal.json"),
        "{}",
    );
    let (report, trash) = f.import_and_discard(ALL);
    assert_eq!(codes(&report), ["CUBIC_IMPORT_PENDING"]);
    assert_eq!(trash.reason, Some("issues"));
}

#[test]
fn an_external_game_dir_is_copied_into_the_instance() {
    let f = Fixture::new();
    let game = f.dir.path().join("game");
    write(game.join("saves/W/level.dat"), "external");
    write(game.join("options.txt"), "external options");
    write(f.root().join("instances/Ext/options.txt"), "unused options");
    f.instance(
        "Ext",
        json!({"name": "Ext", "version": "1.20.1", "uuid": GLOBAL, "last_played": 1,
               "game_dir": game}),
    );
    let report = f.import();
    assert!(report.issues.is_empty(), "{report:?}");
    let copy = f.target.instances.join("Ext");
    assert_eq!(read(copy.join("saves/W/level.dat")), "external");
    assert_eq!(read(copy.join("options.txt")), "external options");
    assert_eq!(
        read(f.target.archive().join("instances/Ext/options.txt")),
        "unused options"
    );
    assert!(read_instance(&copy).unwrap()["game_dir"].is_null());

    fs::remove_dir_all(&game).unwrap();
    fs::remove_dir_all(&copy).unwrap();
    assert_eq!(codes(&f.import()), ["CUBIC_IMPORT_SKIPPED"]);
}

#[cfg(unix)]
#[test]
fn links_point_to_the_prime_copy_and_never_back_to_the_source() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let mods = f.root().join("instances/Survival/mods");
    let outside = f.dir.path().join("outside.jar");
    write(outside.clone(), "outside");
    symlink(
        f.root().join("shared/content/mods/abc.jar"),
        mods.join("global.jar"),
    )
    .unwrap();
    symlink(&outside, mods.join("outside.jar")).unwrap();
    symlink("a.jar", mods.join("inner.jar")).unwrap();
    symlink(f.root().join("instances/Survival"), mods.join("loop")).unwrap();
    let report = f.import();
    assert!(report.issues.is_empty(), "{report:?}");
    let copy = f.target.instances.join("Survival/mods");
    assert_eq!(
        fs::read_link(copy.join("global.jar")).unwrap(),
        f.target.shared.join("content/mods/abc.jar")
    );
    assert_eq!(
        fs::read_link(copy.join("inner.jar")).unwrap(),
        Path::new("a.jar")
    );
    assert!(
        !fs::symlink_metadata(copy.join("outside.jar"))
            .unwrap()
            .is_symlink()
    );
    assert_eq!(read(copy.join("outside.jar")), "outside");
    fs::remove_dir_all(f.root()).unwrap();
    assert_eq!(read(copy.join("global.jar")), "library mod");
}

#[cfg(unix)]
#[test]
fn a_broken_link_is_reported_and_blocks_the_trash() {
    let f = Fixture::new();
    std::os::unix::fs::symlink(
        "/nowhere/x.jar",
        f.root().join("instances/Survival/mods/x.jar"),
    )
    .unwrap();
    let (report, trash) = f.import_and_discard(ALL);
    assert_eq!(report.instances, ["Survival"]);
    assert_eq!(codes(&report), ["CUBIC_IMPORT_SKIPPED"]);
    assert_eq!(trash.reason, Some("issues"));
    assert!(f.root().is_dir());
}

#[test]
fn the_first_option_trashes_the_folder_after_a_complete_copy() {
    let f = Fixture::new();
    let original = snapshot(&f.root()).len();
    let (report, trash) = f.import_and_discard(ALL);
    assert!(report.issues.is_empty(), "{report:?}");
    assert!(trash.moved, "{trash:?}");
    assert!(!f.root().exists());
    assert!(
        f.target
            .instances
            .join("Survival/saves/World/level.dat")
            .is_file()
    );
    #[cfg(target_os = "linux")]
    {
        let bin = f.dir.path().join("Trash");
        assert_eq!(snapshot(&bin.join("files/.cubic")).len(), original);
        let info = read(bin.join("info/.cubic.trashinfo"));
        assert!(info.starts_with("[Trash Info]\nPath=/"), "{info}");
        assert!(info.contains("/.cubic\nDeletionDate="), "{info}");
    }
    let _ = original;
}

#[test]
fn the_folder_is_kept_when_something_was_not_selected() {
    let f = Fixture::new();
    f.assert_kept(
        Selection {
            skins: false,
            ..ALL
        },
        "selection",
    );
}

#[test]
fn the_folder_is_kept_when_it_changes_during_the_import() {
    let f = Fixture::new();
    let source = f.source();
    let before = root_fingerprint(&source);
    let copied = f.copy(ALL);
    write(f.root().join("instances/Survival/options.txt"), "new");
    let called = Cell::new(false);
    let result = discard(
        &source,
        before.as_deref(),
        ALL,
        &copied.report,
        false,
        |_| {
            called.set(true);
            Ok(())
        },
    );
    assert_eq!(result.reason, Some("changed"));
    assert!(!called.get());
}

#[test]
fn a_trash_failure_keeps_the_folder_and_explains_why() {
    let f = Fixture::new();
    let source = f.source();
    let before = root_fingerprint(&source);
    let copied = f.copy(ALL);
    let discard = |move_to_trash: fn(&Path) -> Result<(), String>| {
        discard(
            &source,
            before.as_deref(),
            ALL,
            &copied.report,
            false,
            move_to_trash,
        )
    };
    let failed = discard(|_| Err("no trash".into()));
    assert_eq!((failed.moved, failed.reason), (false, Some("trash")));
    assert_eq!(failed.detail.as_deref(), Some("no trash"));
    // Una papelera que dice haber terminado pero no movió nada.
    assert_eq!(discard(|_| Ok(())).reason, Some("trash"));
    assert!(f.root().is_dir());
}

#[test]
fn custom_instance_folders_are_copied_but_never_trashed() {
    let f = Fixture::new();
    let custom = f.dir.path().join("my instances");
    fs::rename(f.root().join("instances"), &custom).unwrap();
    write(custom.join("unrelated/file.txt"), "not ours");
    f.settings(json!({"custom_instances_dir": custom}));
    let before = snapshot(&custom);
    let (report, trash) = f.import_and_discard(ALL);
    assert!(report.issues.is_empty(), "{report:?}");
    assert_eq!(report.instances, ["Survival"]);
    assert!(trash.moved);
    assert_eq!(snapshot(&custom), before);
    assert!(!f.target.archive().join("instances").exists());
}

#[test]
fn a_custom_instance_folder_inside_the_data_keeps_everything() {
    let f = Fixture::new();
    let custom = f.root().join("mine");
    fs::rename(f.root().join("instances"), &custom).unwrap();
    f.settings(json!({"custom_instances_dir": custom}));
    f.assert_kept(ALL, "customFolder");
    assert!(!f.target.archive().join("mine").exists());
}

#[cfg(unix)]
#[test]
fn custom_instances_linked_to_the_library_keep_the_folder() {
    let f = Fixture::new();
    let custom = f.dir.path().join("custom");
    fs::rename(f.root().join("instances"), &custom).unwrap();
    std::os::unix::fs::symlink(
        f.root().join("shared/content/mods/abc.jar"),
        custom.join("Survival/mods/global.jar"),
    )
    .unwrap();
    f.settings(json!({"custom_instances_dir": custom}));
    f.assert_kept(ALL, "linkedInstances");
}

#[test]
fn unreadable_settings_block_the_trash() {
    let f = Fixture::new();
    write(f.root().join("settings/settings.cub"), "{ not json");
    let (report, trash) = f.import_and_discard(ALL);
    assert_eq!(codes(&report), ["CUBIC_IMPORT_SETTINGS"]);
    assert_eq!(trash.reason, Some("issues"));
    assert_eq!(report.instances, ["Survival"]);
}

#[test]
fn detects_a_derived_launcher_folder_and_rejects_its_own() {
    let f = Fixture::new();
    let open = |path: &Path| Source::open(path, &f.target.data);
    assert!(open(&f.dir.path().join("missing")).unwrap().is_none());
    // La carpeta que contiene `.cubic` también sirve.
    assert_eq!(open(f.dir.path()).unwrap().unwrap().root, f.root());
    let derived = f.dir.path().join(".otherlauncher");
    fs::rename(f.root(), &derived).unwrap();
    let detection = describe(&open(&derived).unwrap().unwrap(), &f.target);
    assert_eq!(detection.instances, ["Survival"]);
    assert_eq!(detection.accounts, ["Alex", "Online"]);
    assert_eq!(detection.themes, ["mine"]);
    assert!(detection.settings && detection.pending);

    write(f.target.data.join("settings/settings.cub"), "{}");
    assert!(
        open(&f.target.data)
            .err()
            .unwrap()
            .contains("CUBIC_IMPORT_OWN_FOLDER")
    );
}

#[test]
fn settings_fill_only_what_prime_never_changed() {
    let f = Fixture::new();
    let copied = f.copy(ALL);
    let source = f.source();
    let mut current = SettingsManager {
        max_memory: 8192,
        ..Default::default()
    };
    merge_settings(&mut current, &source, &copied.paths, &copied.themes);
    assert_eq!((current.min_memory, current.max_memory), (2048, 8192));
    assert_eq!(current.language, "en");
    assert_eq!(current.theme, "user:mine");
    assert_eq!(
        current.custom_wallpaper,
        f.target.data.join("wallpapers/wallpaper_1.jpg")
    );
    assert_eq!(current.favorite_instances, [SURVIVAL]);
    assert_eq!(current.user.len(), 1);
}

#[test]
fn settings_ignore_unknown_shapes_and_the_java_that_is_not_copied() {
    let f = Fixture::new();
    f.settings(json!({
        "language": ["a", "list"], "jvm_args": "-Dx=1", "theme": "dark", "from_v40": 1,
        "jre17_path": f.root().join("shared/runtimes/17/bin/java"), "jre17_managed": false,
        "jre21_path": "/opt/java21/bin/java", "jre21_managed": false,
        "custom_shared_dir": "/elsewhere", "license_accepted": true,
    }));
    let source = f.source();
    let mut current = SettingsManager::default();
    merge_settings(&mut current, &source, &PathMap::default(), &HashMap::new());
    assert_eq!(current.language, "es");
    assert_eq!(current.jvm_args, "-Dx=1");
    assert_eq!(current.theme, "papi-launcher-look");
    assert_eq!(
        (current.jre17_path.as_os_str().len(), current.jre17_managed),
        (0, true)
    );
    assert_eq!(current.jre21_path, Path::new("/opt/java21/bin/java"));
    assert!(!current.jre21_managed);
    assert!(current.custom_shared_dir.as_os_str().is_empty());
    assert!(!current.license_accepted);

    // Un `settings.cub` de Prime sí eligió Oscuro.
    f.settings(json!({"theme": "dark", "startup_mode": "normal"}));
    merge_settings(
        &mut current,
        &f.source(),
        &PathMap::default(),
        &HashMap::new(),
    );
    assert_eq!(current.theme, "dark");
}

#[test]
fn accounts_replace_only_the_placeholder_and_keep_the_active_one() {
    let f = Fixture::new();
    let copied = f.copy(ALL);
    let source = f.source();
    let tokens = RefCell::new(Vec::new());
    let import_tokens = |uuid: &str| {
        tokens.borrow_mut().push(uuid.to_string());
        Ok(())
    };
    let mut issues = Vec::new();
    let mut current = SettingsManager::default();
    let added = merge_accounts(
        &mut current,
        &source,
        &copied.paths,
        import_tokens,
        &mut issues,
    );
    let names = |settings: &SettingsManager| {
        settings
            .user
            .iter()
            .map(|user| user.username.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(added, 2);
    assert_eq!(names(&current), ["Alex", "Online"]);
    assert_eq!(current.get_user().username, "Online");
    assert_eq!(*tokens.borrow(), ["33333333-3333-4333-8333-333333333333"]);
    assert_eq!(
        current.user[0].offline_skin_path.as_deref(),
        f.target.data.join("skins/uuid/skin.png").to_str()
    );

    let added = merge_accounts(
        &mut current,
        &source,
        &copied.paths,
        import_tokens,
        &mut issues,
    );
    assert_eq!(
        (added, names(&current).len(), tokens.borrow().len()),
        (0, 2, 1)
    );
    assert!(issues.is_empty());

    let mut own = SettingsManager {
        user: vec![MinecraftUser::cracked("Mine")],
        ..Default::default()
    };
    own.user[0].access_token = "secret".into();
    let failing = |_: &str| Err("vault".to_string());
    merge_accounts(&mut own, &source, &copied.paths, failing, &mut issues);
    assert_eq!(names(&own), ["Mine", "Alex", "Online"]);
    assert_eq!(own.get_user().username, "Mine");
    assert_eq!(own.user[0].access_token, "secret");
    assert_eq!(issues.len(), 1);
}

#[test]
fn skins_are_added_without_pushing_out_the_existing_ones() {
    let entry = |id: usize, path: &str| SkinClosetEntry {
        id: id.to_string(),
        url: String::new(),
        local_path: path.into(),
        variant: "classic".into(),
        alias: String::new(),
        saved_at: id as i64,
    };
    let closet = |entries| SkinClosetData {
        entries: HashMap::from([("u".to_string(), entries)]),
        ..Default::default()
    };
    let paths = PathMap(vec![("/cubic/skins".into(), "/prime/skins".into())]);
    let mut current = closet(
        (0..MAX_ENTRIES_PER_USER - 1)
            .map(|id| entry(id, "own"))
            .collect(),
    );
    let source = closet(vec![
        entry(0, "/cubic/skins/0.png"),
        entry(100, "/cubic/skins/100.png"),
        entry(101, "/cubic/skins/101.png"),
    ]);
    merge_closet(&mut current, source, &paths);
    let list = &current.entries["u"];
    assert_eq!(list.len(), MAX_ENTRIES_PER_USER);
    assert_eq!(
        Path::new(&list[0].local_path),
        Path::new("/prime/skins/100.png")
    );
    assert!(
        list.iter()
            .filter(|entry| entry.local_path == "own")
            .count()
            == list.len() - 1
    );
}

#[test]
fn names_are_adapted_to_the_prime_rules() {
    let dir = tempfile::tempdir().unwrap();
    let name = "abcdefghijklmnopqrstuvwxyz";
    assert_eq!(free_name(dir.path(), name), name[..24]);
    fs::create_dir(dir.path().join(&name[..24])).unwrap();
    assert_eq!(free_name(dir.path(), name), "abcdefghijklmnopqrst (2)");
    assert_eq!(free_name(dir.path(), "ñ"), "CubicLauncher");
}
