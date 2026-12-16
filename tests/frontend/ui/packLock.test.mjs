import { expect, mock, test } from "bun:test";
import {
	acceptPackAdoptProgress,
	runPackLock,
} from "../../../src/lib/utils/packLock.ts";

const freshState = () => ({ phase: "idle", progress: null });
const pack = { name: "Pack", locked: true };

function deferred() {
	let resolve, reject;
	const promise = new Promise((yes, no) => {
		resolve = yes;
		reject = no;
	});
	return { promise, resolve, reject };
}

test("phase goes locking/unlocking while pending and idle on success or error", async () => {
	for (const [target, phase] of [
		[true, "locking"],
		[false, "unlocking"],
	]) {
		const state = freshState();
		const request = deferred();
		const pending = runPackLock(state, target, () => request.promise);
		expect(state.phase).toBe(phase);
		request.resolve(pack);
		expect(await pending).toEqual({ ok: true, pack });
		expect(state).toEqual({ phase: "idle", progress: null });
	}

	const state = freshState();
	const failure = new Error("boom");
	const outcome = await runPackLock(state, false, async () => {
		throw failure;
	});
	expect(outcome).toEqual({ ok: false, error: failure });
	expect(state).toEqual({ phase: "idle", progress: null });
});

test("progress events after the invoke ends do not change state", async () => {
	const state = freshState();
	const request = deferred();
	const pending = runPackLock(state, false, () => request.promise);
	acceptPackAdoptProgress(state, "inst", {
		id: "inst",
		current: 41,
		total: 43,
	});
	expect(state.phase).toBe("unlocking");
	expect(state.progress).toEqual({ current: 41, total: 43 });

	acceptPackAdoptProgress(state, "inst", {
		id: "inst",
		current: 43,
		total: 43,
	});
	expect(state.phase).toBe("saving");
	expect(state.progress).toBeNull();

	request.resolve(pack);
	await pending;
	acceptPackAdoptProgress(state, "inst", {
		id: "inst",
		current: 43,
		total: 43,
	});
	acceptPackAdoptProgress(state, "inst", {
		id: "inst",
		current: 12,
		total: 43,
	});
	expect(state).toEqual({ phase: "idle", progress: null });
});

test("progress events only apply to unlocking of the same instance", async () => {
	const state = freshState();
	const request = deferred();
	const pending = runPackLock(state, true, () => request.promise);
	acceptPackAdoptProgress(state, "inst", {
		id: "inst",
		current: 1,
		total: 4,
	});
	expect(state).toEqual({ phase: "locking", progress: null });
	request.resolve(pack);
	await pending;

	const request2 = deferred();
	const pending2 = runPackLock(state, false, () => request2.promise);
	acceptPackAdoptProgress(state, "inst", {
		id: "other",
		current: 1,
		total: 4,
	});
	expect(state.progress).toBeNull();
	request2.resolve(pack);
	await pending2;
});
