import { invoke } from "@tauri-apps/api/core";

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

export const importContainerTransfer = (id: string, path: string) =>
	invoke<TransferResult>("import_container_transfer", { id, path });

export const exportContainerLegacyZip = (id: string, dest: string) =>
	invoke<string>("export_container_legacy_zip", { id, dest });
