import { invoke } from "@tauri-apps/api/core";
import { invalidateAvailableContent } from "./containerContent";

export interface ModVersionRef {
	source: "modrinth" | "curseforge";
	project_id: string;
	version_id: string;
}

export async function replaceInstanceMod(
	id: string,
	request: {
		filename: string;
		expected_sha1: string;
		target: ModVersionRef;
		downloads: ModVersionRef[];
	},
) {
	const filename = await invoke<string>("replace_instance_mod", {
		id,
		request,
	});
	invalidateAvailableContent();
	return filename;
}
