import { invoke } from "@tauri-apps/api/core";

export type ContentKind =
	"mod" | "resourcepack" | "shaderpack" | "world" | "unknown";
export type LinkKind = "symlink" | "hardlink" | "copy" | "legacy";
export type ContentStorage = "exclusive" | "global";

export interface ContainerContentEntry {
	id: string;
	fileName: string;
	kind: ContentKind;
	enabled: boolean;
	addedAt: number;
	linkKind: LinkKind | null;
	sourceContainerId?: string | null;
	broken: boolean;
	/** Del pack con el pack bloqueado, calculado en el backend. */
	packLocked: boolean;
}

export interface ContainerManifest {
	schema_version: number;
	content_storage: ContentStorage;
	shared_with_others: boolean;
	entries: ContainerContentEntry[];
}

export interface ContainerDependent {
	id: string;
	name: string;
	count: number;
}

export interface InstalledContentItem {
	containerId: string;
	containerName: string;
	id: string;
	fileName: string;
	kind: ContentKind;
	enabled: boolean;
	storage: ContentStorage;
	shared: boolean;
	broken: boolean;
	sourceContainerId: string | null;
	path: string | null;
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
	exclusive: boolean;
	shared: boolean;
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

export function convertContainerStorage(
	id: string,
	target: ContentStorage,
): Promise<number> {
	return invoke("convert_container_storage", { id, target });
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
	sourceContainerId: string | null = null,
): Promise<ContainerContentEntry> {
	return invoke("add_container_content", {
		instanceId,
		sourcePath,
		kind,
		fileName,
		sourceContainerId,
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

export function listContainerDependents(
	id: string,
): Promise<ContainerDependent[]> {
	return invoke("list_container_dependents", { id });
}

export function listContainerContent(
	kind: ContentKind,
): Promise<InstalledContentItem[]> {
	return invoke("list_container_content", { kind });
}

export function redownloadContainerContent(
	instanceId: string,
	contentId: string | null,
	kind: ContentKind,
	fileName: string,
): Promise<void> {
	return invoke("redownload_container_content", {
		instanceId,
		contentId,
		kind,
		fileName,
	});
}
