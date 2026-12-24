import { invoke } from "@tauri-apps/api/core";
import { invalidateAvailableContent } from "./containerContent";

export interface PackSummary {
	schema_version: 1;
	source: "modrinth" | "curseforge" | "local";
	project_id: string | null;
	version_id: string | null;
	name: string;
	author?: string;
	icon_url?: string | null;
	version: string;
	game_version: string;
	locked: boolean;
	needs_inventory?: boolean;
}
export interface PackVersion {
	id: string;
	name: string;
	version: string;
}
export interface PackUpdatePreview {
	token: string;
	name: string;
	version: string;
	game_version: string;
	added: string[];
	removed: string[];
	changed: string[];
	conflicts: string[];
}
export type PackResolutions = Record<string, "keep" | "replace">;

export const getInstanceModpack = (id: string) =>
	invoke<PackSummary | null>("get_instance_modpack", { id });

export const setModpackLocked = (id: string, locked: boolean) =>
	invoke<PackSummary>("set_modpack_locked", { id, locked });

export async function restoreModpackInventory(id: string) {
	const summary = await invoke<PackSummary>("restore_modpack_inventory", {
		id,
	});
	invalidateAvailableContent();
	return summary;
}

export const listModpackVersions = (id: string) =>
	invoke<PackVersion[]>("list_modpack_versions", { id });

export const previewModpackUpdate = (
	id: string,
	versionId: string | null,
	path: string | null,
) =>
	invoke<PackUpdatePreview>("preview_modpack_update", {
		id,
		versionId,
		path,
	});

export async function applyModpackUpdate(
	id: string,
	token: string,
	resolutions: PackResolutions,
) {
	await invoke<void>("apply_modpack_update", { id, token, resolutions });
	invalidateAvailableContent();
}

export const cancelModpackUpdate = (id: string, token: string) =>
	invoke<void>("cancel_modpack_update", { id, token });
