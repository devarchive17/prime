import { ask } from "@tauri-apps/plugin-dialog";
import {
	cancelCubicImport,
	importCubicData,
	type CubicDetection,
	type CubicProgress,
	type CubicReport,
	type CubicSelection,
} from "#lib/api/cubicImport.js";
import { t } from "#lib/i18n/index.js";

export const completeSelection = (): CubicSelection => ({
	instances: true,
	settings: true,
	accounts: true,
	skins: true,
	themes: true,
	others: true,
});

export function importErrorText(raw: unknown): string {
	try {
		const { code, params } = JSON.parse(String(raw));
		if (code) return t(`errors.${code}`, params ?? {});
	} catch {
		// Not every backend error is structured.
	}
	return String(raw);
}

/** One import at a time, shared by the startup window and the settings section. */
export function createCubicImport() {
	let running = $state(false);
	let confirming = false;
	let cancelling = $state(false);
	let progress = $state.raw<CubicProgress | null>(null);
	let report = $state.raw<CubicReport | null>(null);
	let error = $state("");

	return {
		get running() {
			return running;
		},
		get cancelling() {
			return cancelling;
		},
		get progress() {
			return progress;
		},
		get report() {
			return report;
		},
		get error() {
			return error;
		},
		reset() {
			report = null;
			error = "";
		},
		/** Resolves to `false` if the user did not confirm moving the folder. */
		async run(
			detection: CubicDetection,
			selection: CubicSelection,
			trashOriginal: boolean,
		): Promise<boolean> {
			if (running || confirming) return false;
			confirming = true;
			try {
				if (
					trashOriginal &&
					!(await ask(
						t("cubicImport.trashConfirm", { path: detection.root }),
						{
							title: t("cubicImport.trashConfirmTitle"),
							kind: "warning",
							okLabel: t("cubicImport.trashConfirmOk"),
							cancelLabel: t("common.cancel"),
						},
					))
				)
					return false;
			} catch (cause) {
				error = importErrorText(cause);
				return true;
			} finally {
				confirming = false;
			}
			running = true;
			cancelling = false;
			progress = null;
			report = null;
			error = "";
			try {
				report = await importCubicData(
					detection.root,
					selection,
					trashOriginal,
					(value) => (progress = value),
				);
			} catch (cause) {
				error = importErrorText(cause);
			} finally {
				running = false;
			}
			return true;
		},
		async cancel() {
			cancelling = true;
			await cancelCubicImport().catch(() => (cancelling = false));
		},
	};
}

export type CubicImport = ReturnType<typeof createCubicImport>;
