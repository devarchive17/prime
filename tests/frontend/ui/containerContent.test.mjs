import { expect, test } from "bun:test";
import {
	filterAvailable,
	filterEntries,
	isAlreadyAdded,
	sortEntries,
} from "../../../src/lib/utils/contentList.ts";

const entry = (fileName, kind = "mod", addedAt = 0, id = fileName) => ({
	id,
	fileName,
	kind,
	enabled: true,
	addedAt,
	linkKind: "symlink",
	broken: false,
});

const entries = [
	entry("beta.jar", "mod", 10),
	entry("Alpha.jar", "mod", 30),
	entry("pack.zip", "resourcepack", 20),
];

test("filterEntries restricts to the kind and search text", () => {
	expect(filterEntries(entries, "mod", "", "az").map((e) => e.fileName)).toEqual([
		"Alpha.jar",
		"beta.jar",
	]);
	expect(
		filterEntries(entries, "mod", "ALP", "az").map((e) => e.fileName),
	).toEqual(["Alpha.jar"]);
	expect(filterEntries(entries, "shaderpack", "", "az")).toEqual([]);
});

test("sortEntries covers A-Z, Z-A and recent first", () => {
	expect(sortEntries(entries, "az").map((e) => e.fileName)).toEqual([
		"Alpha.jar",
		"beta.jar",
		"pack.zip",
	]);
	expect(sortEntries(entries, "za").map((e) => e.fileName)).toEqual([
		"pack.zip",
		"beta.jar",
		"Alpha.jar",
	]);
	expect(sortEntries(entries, "recent").map((e) => e.fileName)).toEqual([
		"Alpha.jar",
		"pack.zip",
		"beta.jar",
	]);
	// Does not mutate the input.
	expect(entries.map((e) => e.fileName)).toEqual([
		"beta.jar",
		"Alpha.jar",
		"pack.zip",
	]);
});

test("isAlreadyAdded matches by kind and sha1 id", () => {
	const item = {
		id: "beta.jar",
		fileName: "beta.jar",
		kind: "mod",
		size: 1,
		origin: "store",
		instanceId: null,
		instanceName: null,
		legacy: false,
		path: "/store/beta.jar",
	};
	expect(isAlreadyAdded(item, entries)).toBe(true);
	expect(isAlreadyAdded({ ...item, kind: "resourcepack" }, entries)).toBe(
		false,
	);
	expect(isAlreadyAdded({ ...item, id: "other" }, entries)).toBe(false);
});

test("filterAvailable restricts to the kind, searches and sorts by name", () => {
	const items = [
		{ ...entry("zeta.jar"), origin: "store", path: "/z" },
		{ ...entry("Alpha.jar"), origin: "instance", path: "/a" },
		{ ...entry("pack.zip", "resourcepack"), origin: "store", path: "/p" },
	];
	expect(filterAvailable(items, "mod", "").map((i) => i.fileName)).toEqual([
		"Alpha.jar",
		"zeta.jar",
	]);
	expect(filterAvailable(items, "mod", "zet").map((i) => i.fileName)).toEqual([
		"zeta.jar",
	]);
});
