import { SvelteMap } from "svelte/reactivity";

export type LaunchStage =
	| "start"
	| "deps"
	| "deploy"
	| "legacy"
	| "java"
	| "tokens"
	| "auth"
	| "prep"
	| "spawn";

const STAGE_PERCENT: Record<LaunchStage, number> = {
	start: 0,
	deps: 12,
	deploy: 25,
	legacy: 37,
	java: 50,
	tokens: 62,
	auth: 75,
	prep: 87,
	spawn: 100,
};

// Si el marcador de menú no aparece (versión rara), la barra no queda pegada.
const MENU_TIMEOUT_MS = 5 * 60 * 1000;

const stages = new SvelteMap<string, LaunchStage>();
const timers = new SvelteMap<string, ReturnType<typeof setTimeout>>();

function clearTimer(id: string): void {
	const timer = timers.get(id);
	if (timer === undefined) return;
	clearTimeout(timer);
	timers.delete(id);
}

export function launchStage(id: string): LaunchStage | undefined {
	return stages.get(id);
}

export function isLaunching(id: string): boolean {
	return stages.has(id);
}

/** `null` = barra indeterminada (después del spawn). */
export function launchPercent(stage: LaunchStage): number | null {
	return stage === "spawn" ? null : STAGE_PERCENT[stage];
}

export function beginLaunch(id: string): void {
	clearTimer(id);
	stages.set(id, "start");
}

export function setLaunchStage(id: string, stage: string): void {
	if (!Object.hasOwn(STAGE_PERCENT, stage)) return;
	const known = stage as LaunchStage;
	clearTimer(id);
	stages.set(id, known);
	if (known === "spawn") {
		timers.set(
			id,
			setTimeout(() => endLaunch(id), MENU_TIMEOUT_MS),
		);
	}
}

export function endLaunch(id: string): void {
	clearTimer(id);
	stages.delete(id);
}
