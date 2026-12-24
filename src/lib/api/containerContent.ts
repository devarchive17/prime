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

let availableCache: AvailableContent[] | null = null;
let availableRequest: Promise<AvailableContent[]> | null = null;
let availableGeneration = 0;

export function invalidateAvailableContent(): void {
	availableGeneration++;
	availableCache = null;
	availableRequest = null;
}

function mutated<T>(request: Promise<T>): Promise<T> {
	invalidateAvailableContent();
	return request.then((result) => {
		invalidateAvailableContent();
		return result;
	});
}

export function getContainerManifest(id: string): Promise<ContainerManifest> {
	return invoke("get_container_manifest", { id });
}

export function setContainerManifest(
	id: string,
	manifest: ContainerManifest,
): Promise<void> {
	return mutated(invoke("set_container_manifest", { id, manifest }));
}

export function convertContainerStorage(
	id: string,
	target: ContentStorage,
): Promise<number> {
	return mutated(invoke("convert_container_storage", { id, target }));
}

export function syncContainerContent(instanceId: string): Promise<string[]> {
	return mutated(invoke("sync_container_content", { instanceId }));
}

export function listAvailableContent(): Promise<AvailableContent[]> {
	if (availableCache) return Promise.resolve(availableCache);
	if (availableRequest) return availableRequest;
	const generation = availableGeneration;
	const request = invoke<AvailableContent[]>("list_available_content")
		.then((items) => {
			if (generation === availableGeneration) availableCache = items;
			return items;
		})
		.finally(() => {
			if (availableRequest === request) availableRequest = null;
		});
	availableRequest = request;
	return request;
}

export function addContainerContent(
	instanceId: string,
	sourcePath: string,
	kind: ContentKind,
	fileName: string,
	sourceContainerId: string | null = null,
): Promise<ContainerContentEntry> {
	return mutated(
		invoke("add_container_content", {
			instanceId,
			sourcePath,
			kind,
			fileName,
			sourceContainerId,
		}),
	);
}

export function removeContainerContent(
	instanceId: string,
	contentId: string,
	fileName: string,
): Promise<void> {
	return mutated(
		invoke("remove_container_content", {
			instanceId,
			contentId,
			fileName,
		}),
	);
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
	return mutated(
		invoke("redownload_container_content", {
			instanceId,
			contentId,
			kind,
			fileName,
		}),
	);
}
