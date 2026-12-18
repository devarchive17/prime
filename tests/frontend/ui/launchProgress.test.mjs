import { expect, test } from "bun:test";
import {
	beginLaunch,
	endLaunch,
	isLaunching,
	launchPercent,
	launchStage,
	setLaunchStage,
} from "../../../src/lib/state/launchProgress.svelte.ts";

test("launch progress advances by stages, skips bad stages and clears", () => {
	const id = "11111111-1111-4111-8111-111111111111";
	expect(launchStage(id)).toBeUndefined();
	beginLaunch(id);
	expect(isLaunching(id)).toBe(true);
	expect(launchStage(id)).toBe("start");
	expect(launchPercent("start")).toBe(0);

	setLaunchStage(id, "deploy");
	expect(launchPercent(launchStage(id))).toBe(25);

	setLaunchStage(id, "menu");
	expect(launchStage(id)).toBe("deploy");

	setLaunchStage(id, "desconocida");
	expect(launchStage(id)).toBe("deploy");

	setLaunchStage(id, "spawn");
	expect(launchPercent(launchStage(id))).toBeNull();

	endLaunch(id);
	expect(isLaunching(id)).toBe(false);
});
