import type { PackSummary } from "#lib/api/modpackApi.js";

export type PackLockPhase = "idle" | "unlocking" | "locking" | "saving";

export interface PackLockState {
	phase: PackLockPhase;
	progress: { current: number; total: number } | null;
}

export type PackLockOutcome =
	{ ok: true; pack: PackSummary } | { ok: false; error: unknown };

/** Runs the lock invoke and always returns to idle before any refresh. */
export async function runPackLock(
	state: PackLockState,
	target: boolean,
	invoke: () => Promise<PackSummary>,
): Promise<PackLockOutcome> {
	state.phase = target ? "locking" : "unlocking";
	state.progress = null;
	let outcome: PackLockOutcome;
	try {
		outcome = { ok: true, pack: await invoke() };
	} catch (error) {
		outcome = { ok: false, error };
	} finally {
		state.phase = "idle";
		state.progress = null;
	}
	return outcome;
}

export function acceptPackAdoptProgress(
	state: PackLockState,
	instanceId: string,
	data: { id?: string; current?: number; total?: number } | undefined,
): void {
	if (state.phase !== "unlocking") return;
	if (
		data?.id !== instanceId ||
		data.current === undefined ||
		data.total === undefined
	)
		return;
	if (data.current >= data.total) {
		state.phase = "saving";
		state.progress = null;
		return;
	}
	state.progress = { current: data.current, total: data.total };
}
