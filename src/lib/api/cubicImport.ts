import { Channel, invoke } from "@tauri-apps/api/core";

export interface CubicDetection {
	root: string;
	instances: string[];
	settings: boolean;
	accounts: string[];
	skins: number;
	themes: string[];
	others: boolean;
	/** Not everything has been imported yet, so startup must offer it. */
	pending: boolean;
}
export interface CubicSelection {
	instances: boolean;
	settings: boolean;
	accounts: boolean;
	skins: boolean;
	themes: boolean;
	others: boolean;
}
export interface CubicProgress {
	phase: "checking" | "copying" | "finishing" | "trashing";
	item: string;
	copied: number;
	total: number;
}
export type KeptReason =
	| "selection"
	| "issues"
	| "linkedFolder"
	| "customFolder"
	| "linkedInstances"
	| "inUse"
	| "changed"
	| "trash";
export interface CubicReport {
	instances: string[];
	accounts: number;
	unchanged: number;
	issues: { item: string; error: string }[];
	cancelled: boolean;
	archive: string | null;
	trash: {
		moved: boolean;
		reason: KeptReason | null;
		detail: string | null;
	} | null;
}

/** Without `root` it looks at the default CubicLauncher folder. */
export const detectCubicData = (root: string | null = null) =>
	invoke<CubicDetection | null>("detect_cubic_data", { root });

export const cancelCubicImport = () => invoke<void>("cancel_cubic_import");

export function importCubicData(
	root: string,
	selection: CubicSelection,
	trashOriginal: boolean,
	onProgress: (progress: CubicProgress) => void,
) {
	const channel = new Channel<CubicProgress>();
	channel.onmessage = onProgress;
	return invoke<CubicReport>("import_cubic_data", {
		root,
		selection,
		trashOriginal,
		onProgress: channel,
	});
}
