import { expect, test } from "bun:test";
import { resolveDownloadTarget } from "../../../src/lib/utils/downloadTarget.ts";

const instances = [{ uuid: "a" }, { uuid: "b" }];

test("selected instance in the list is the target", () => {
	expect(resolveDownloadTarget("b", instances)).toEqual({
		status: "selected",
		instance: { uuid: "b" },
	});
});

test("no valid selection asks to choose when instances exist", () => {
	expect(resolveDownloadTarget(null, instances)).toEqual({
		status: "choose",
	});
	expect(resolveDownloadTarget("gone", instances)).toEqual({
		status: "choose",
	});
	expect(resolveDownloadTarget(undefined, instances)).toEqual({
		status: "choose",
	});
});

test("no instances at all resolves to the empty state", () => {
	expect(resolveDownloadTarget(null, [])).toEqual({ status: "empty" });
	expect(resolveDownloadTarget("gone", [])).toEqual({ status: "empty" });
});
