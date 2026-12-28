//! Fusión de ajustes, cuentas y skins. Lo que ya hay en Prime siempre gana.

use launchwerk::MinecraftUser;
use launchwerk::auth::AccountType;
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::source::Source;
use super::{Issue, json_error};
use crate::services::SettingsManager;
use crate::services::skin_closet_manager::{MAX_ENTRIES_PER_USER, SkinClosetData};

/// Ajustes propios de cada instalación o que se fusionan aparte.
const EXCLUDED: [&str; 10] = [
    "user",
    "active_user_idx",
    "custom_instances_dir",
    "custom_shared_dir",
    "auto_updates",
    "update_channel",
    "show_tutorial",
    "license_accepted",
    "instance_order",
    "favorite_instances",
];
const BUILT_IN_THEMES: [&str; 5] = ["dark", "light", "lima", "navidad", "papi-launcher-look"];

/// Traduce rutas de CubicLauncher a las de sus copias en Prime.
#[derive(Default)]
pub(super) struct PathMap(pub Vec<(PathBuf, PathBuf)>);

impl PathMap {
    pub fn get(&self, path: &Path) -> Option<PathBuf> {
        self.0
            .iter()
            .find_map(|(from, to)| Some(to.join(path.strip_prefix(from).ok()?)))
    }

    pub fn apply(&self, path: &str) -> String {
        self.get(Path::new(path))
            .map_or_else(|| path.to_string(), |path| path.display().to_string())
    }
}

/// Aplica solo los ajustes que en Prime siguen con su valor por defecto.
pub(super) fn merge_settings(
    current: &mut SettingsManager,
    source: &Source,
    paths: &PathMap,
    themes: &HashMap<String, String>,
) {
    let to_value = |settings: &SettingsManager| serde_json::to_value(settings).unwrap_or_default();
    let defaults = to_value(&SettingsManager::default());
    let mut merged = to_value(current);
    let Some(defaults) = defaults.as_object() else {
        return;
    };
    for (key, default) in defaults {
        if EXCLUDED.contains(&key.as_str()) || merged[key] != *default {
            continue;
        }
        let Some(value) = import_value(key, source, paths, themes) else {
            continue;
        };
        let previous = std::mem::replace(&mut merged[key], value);
        // Una versión distinta puede guardar otro tipo de dato en esa clave.
        if serde_json::from_value::<SettingsManager>(merged.clone()).is_err() {
            merged[key] = previous;
        }
    }
    let Ok(mut merged) = serde_json::from_value::<SettingsManager>(merged) else {
        return;
    };
    // Los tokens de las cuentas no se serializan.
    merged.user = std::mem::take(&mut current.user);
    merged.migrate();
    for (list, key) in [
        (&mut merged.instance_order, "instance_order"),
        (&mut merged.favorite_instances, "favorite_instances"),
    ] {
        for id in source
            .settings
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(id) = id.as_str()
                && !list.iter().any(|existing| existing == id)
            {
                list.push(id.to_string());
            }
        }
    }
    *current = merged;
}

fn import_value(
    key: &str,
    source: &Source,
    paths: &PathMap,
    themes: &HashMap<String, String>,
) -> Option<Value> {
    let value = source.settings.get(key)?;
    match key {
        "theme" => {
            let theme = value.as_str()?;
            if let Some(id) = theme.strip_prefix("user:") {
                return Some(format!("user:{}", themes.get(id)?).into());
            }
            // Oscuro es el tema inicial de CubicLauncher, no una elección;
            // `startup_mode` solo existe en los ajustes de Prime.
            let chosen = theme != "dark" || source.settings.contains_key("startup_mode");
            (chosen && BUILT_IN_THEMES.contains(&theme)).then(|| value.clone())
        }
        "custom_wallpaper" => {
            let path = Path::new(value.as_str()?);
            let path = paths.get(path).unwrap_or_else(|| path.to_path_buf());
            path.is_file().then(|| path.display().to_string().into())
        }
        _ if key.starts_with("jre") => {
            // El Java de CubicLauncher no se copia: Prime descarga el suyo.
            let path = key.split('_').next().map(|jre| format!("{jre}_path"))?;
            let path = Path::new(source.settings.get(&path)?.as_str()?);
            let managed = path.starts_with(&source.root) || path.starts_with(&source.shared_dir);
            (!managed || key.ends_with("_vendor")).then(|| value.clone())
        }
        _ => Some(value.clone()),
    }
}

/// Añade las cuentas que faltan y devuelve cuántas. `import_tokens` copia la
/// sesión guardada de una cuenta.
pub(super) fn merge_accounts(
    current: &mut SettingsManager,
    source: &Source,
    paths: &PathMap,
    import_tokens: impl Fn(&str) -> Result<(), String>,
    issues: &mut Vec<Issue>,
) -> usize {
    let mut accounts = Vec::new();
    for value in source.users() {
        match serde_json::from_value::<MinecraftUser>(value.clone()) {
            Ok(mut user) => {
                user.ensure_offline_uuid();
                user.offline_skin_path = user.offline_skin_path.map(|path| paths.apply(&path));
                user.offline_cape_path = user.offline_cape_path.map(|path| paths.apply(&path));
                accounts.push(user);
            }
            Err(error) => issues.push(Issue::new(
                value["username"].as_str().unwrap_or("?"),
                json_error("CUBIC_IMPORT_ACCOUNT", &[("error", error.to_string())]),
            )),
        }
    }
    let active = source
        .settings
        .get("active_user_idx")
        .and_then(Value::as_u64)
        .and_then(|index| source.users().get(index as usize))
        .and_then(|user| user["username"].as_str())
        .map(str::to_owned);

    let placeholder = MinecraftUser::cracked("Steve");
    let is_placeholder =
        |user: &MinecraftUser| user.uuid == placeholder.uuid && user.offline_skin_path.is_none();
    let untouched = matches!(current.user.as_slice(), [user] if is_placeholder(user));

    let mut added = 0;
    for user in accounts {
        if let Some(existing) = current
            .user
            .iter_mut()
            .find(|other| other.uuid == user.uuid)
        {
            if existing.offline_skin_path.is_none() && user.offline_skin_path.is_some() {
                existing.offline_skin_path = user.offline_skin_path;
                existing.offline_skin_model = user.offline_skin_model;
            }
            if existing.offline_cape_path.is_none() {
                existing.offline_cape_path = user.offline_cape_path;
            }
            continue;
        }
        if user.user_type != AccountType::Cracked
            && let Err(error) = import_tokens(&user.uuid)
        {
            issues.push(Issue::new(
                &user.username,
                json_error("CUBIC_IMPORT_SESSION", &[("error", error)]),
            ));
        }
        current.user.push(user);
        added += 1;
    }

    if untouched && added > 0 {
        let in_source = source
            .users()
            .iter()
            .any(|user| user["username"] == "Steve");
        if !in_source {
            current.user.remove(0);
        }
        current.active_user_idx = active
            .and_then(|name| current.user.iter().position(|user| user.username == name))
            .unwrap_or(0);
    }
    added
}

/// Añade las skins que caben sin expulsar las que ya había en Prime.
pub(super) fn merge_closet(current: &mut SkinClosetData, source: SkinClosetData, paths: &PathMap) {
    for (uuid, entries) in source.entries {
        let list = current.entries.entry(uuid).or_default();
        for mut entry in entries {
            if list.len() >= MAX_ENTRIES_PER_USER {
                break;
            }
            if list.iter().any(|existing| existing.id == entry.id) {
                continue;
            }
            entry.local_path = paths.apply(&entry.local_path);
            list.push(entry);
        }
        list.sort_by_key(|entry| Reverse(entry.saved_at));
    }
}
