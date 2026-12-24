import { invoke } from "@tauri-apps/api/core";
import { invalidateAvailableContent } from "./containerContent";

export type TransferFormat = "legacy" | "mrpack" | "curseforge";

export interface TransferPreview {
	format: TransferFormat;
	name: string;
	version: string;
	mcVersion: string | null;
	loader: string | null;
	containerVersion: string;
	mismatch: boolean;
	hasExisting: boolean;
	existingFiles: number;
}

export interface TransferResult {
	adopted: number;
	warnings: string[];
}

export const previewContainerTransfer = (id: string, path: string) =>
	invoke<TransferPreview>("preview_container_transfer", { id, path });

export async function importContainerTransfer(id: string, path: string) {
	const result = await invoke<TransferResult>("import_container_transfer", {
		id,
		path,
	});
	invalidateAvailableContent();
	return result;
}

export const exportContainerLegacyZip = (id: string, dest: string) =>
	invoke<string>("export_container_legacy_zip", { id, dest });
