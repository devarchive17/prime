import { invoke } from "@tauri-apps/api/core";

export type ContentKind =
	"mod" | "resourcepack" | "shaderpack" | "world" | "unknown";
export type LinkKind = "symlink" | "hardlink" | "copy" | "legacy";

export interface ContainerContentEntry {
	id: string;
	fileName: string;
	kind: ContentKind;
	enabled: boolean;
	addedAt: number;
	linkKind: LinkKind | null;
	broken: boolean;
	/** Del pack con el pack bloqueado, calculado en el backend. */
	packLocked: boolean;
}

export interface ContainerManifest {
	schema_version: number;
	entries: ContainerContentEntry[];
}

export interface AvailableContent {
	id: string;
	fileName: string;
	kind: ContentKind;
	size: number;
	origin: "store" | "instance";
	instanceId: string | null;
	instanceName: string | null;
	legacy: boolean;
	path: string;
}

export function getContainerManifest(id: string): Promise<ContainerManifest> {
	return invoke("get_container_manifest", { id });
}

export function setContainerManifest(
	id: string,
	manifest: ContainerManifest,
): Promise<void> {
	return invoke("set_container_manifest", { id, manifest });
}

export function syncContainerContent(instanceId: string): Promise<string[]> {
	return invoke("sync_container_content", { instanceId });
}

export function listAvailableContent(): Promise<AvailableContent[]> {
	return invoke("list_available_content");
}

export function addContainerContent(
	instanceId: string,
	sourcePath: string,
	kind: ContentKind,
	fileName: string,
): Promise<ContainerContentEntry> {
	return invoke("add_container_content", {
		instanceId,
		sourcePath,
		kind,
		fileName,
	});
}

export function removeContainerContent(
	instanceId: string,
	contentId: string,
	fileName: string,
): Promise<void> {
	return invoke("remove_container_content", {
		instanceId,
		contentId,
		fileName,
	});
}
