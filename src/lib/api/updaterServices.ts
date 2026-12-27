import { relaunch } from "@tauri-apps/plugin-process";
import { updaterState } from "#lib/state/updaterState.svelte.js";
import { createUpdateController } from "./updateController";

// Updates stay disabled until Papi Launcher Prime has its own signed updater.
// No build may query or install CubicLauncher releases in the meantime.
export const updater = createUpdateController(updaterState, {
	check: async () => null,
	relaunch,
	canAutoPrompt: () => false,
});

export async function autoUpdate() {}

export function startAutoUpdates() {
	return () => {};
}
