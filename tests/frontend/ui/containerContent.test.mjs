import { expect, test } from "bun:test";
import {
	CONTENT_KINDS,
	availableMode,
	dedupeAvailable,
	filterAvailable,
	filterEntries,
	isAlreadyAdded,
	isPackLockedEntry,
	sortEntries,
	splitPackEntries,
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
	expect(
		filterEntries(entries, "mod", "", "az").map((e) => e.fileName),
	).toEqual(["Alpha.jar", "beta.jar"]);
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
	expect(filterAvailable(items, "mod", "zet").map((i) => i.fileName)).toEqual(
		["zeta.jar"],
	);
});

// Datos tal como llegan al diálogo tras abrirlo: store, legacy propio
// sin agregar y legacy de otra instancia; el manifiesto ya trae una
// entrada legacy antigua. Nada de esto debe lanzar.
test("dialog data flow handles store, legacy and local entries", () => {
	const localId = "c".repeat(40);
	const manifestEntries = [
		{ ...entry("local.jar", "mod", 1, localId), linkKind: "legacy" },
	];
	const available = [
		{
			id: localId,
			fileName: "local.jar",
			kind: "mod",
			size: 1,
			origin: "instance",
			instanceId: "inst-1",
			instanceName: "Esta",
			legacy: true,
			path: "/game/mods/local.jar",
		},
		{
			id: "d".repeat(40),
			fileName: "suelto.jar",
			kind: "mod",
			size: 1,
			origin: "instance",
			instanceId: "inst-1",
			instanceName: "Esta",
			legacy: true,
			path: "/game/mods/suelto.jar",
		},
		{
			id: "e".repeat(40),
			fileName: "del-store.jar",
			kind: "mod",
			size: 1,
			origin: "store",
			instanceId: null,
			instanceName: null,
			legacy: false,
			path: "/store/del-store.jar",
		},
		{
			id: "f".repeat(40),
			fileName: "ajeno.jar",
			kind: "mod",
			size: 1,
			origin: "instance",
			instanceId: "inst-2",
			instanceName: "Otra",
			legacy: true,
			path: "/otra/mods/ajeno.jar",
		},
	];
	const rows = filterAvailable(available, "mod", "");
	expect(rows.map((i) => i.fileName)).toEqual([
		"ajeno.jar",
		"del-store.jar",
		"local.jar",
		"suelto.jar",
	]);
	expect(
		filterAvailable(available, "mod", "store").map((i) => i.fileName),
	).toEqual(["del-store.jar"]);
	// La fila legacy ya está en el manifiesto; la suelta propia no.
	expect(isAlreadyAdded(rows[2], manifestEntries)).toBe(true);
	const adoptable = rows.filter(
		(i) =>
			i.legacy &&
			i.instanceId === "inst-1" &&
			!isAlreadyAdded(i, manifestEntries),
	);
	expect(adoptable.map((i) => i.fileName)).toEqual(["suelto.jar"]);
});

test("isPackLockedEntry only trusts the backend pack_locked flag", () => {
	expect(isPackLockedEntry(entry("pack.jar"))).toBe(false);
	expect(isPackLockedEntry({ ...entry("pack.jar"), packLocked: true })).toBe(
		true,
	);
	expect(
		isPackLockedEntry({ ...entry("pack.jar"), packLocked: undefined }),
	).toBe(false);
});

test("worlds are a content kind, last after shaderpacks", () => {
	expect(CONTENT_KINDS).toEqual([
		"mod",
		"resourcepack",
		"shaderpack",
		"world",
	]);
	const worldEntries = [
		entry("Mi mundo", "world", 5, "a".repeat(40)),
		entry("Otro mundo", "world", 9, "b".repeat(40)),
	];
	expect(
		filterEntries(worldEntries, "world", "", "az").map((e) => e.fileName),
	).toEqual(["Mi mundo", "Otro mundo"]);
	expect(
		filterEntries(worldEntries, "world", "otro", "az").map(
			(e) => e.fileName,
		),
	).toEqual(["Otro mundo"]);
	const storeWorld = {
		...entry("Mi mundo", "world", 0, "a".repeat(40)),
		origin: "store",
		path: "/store/world/aaa",
	};
	expect(isAlreadyAdded(storeWorld, worldEntries)).toBe(true);
	expect(
		filterAvailable([storeWorld], "world", "").map((i) => i.fileName),
	).toEqual(["Mi mundo"]);
});

test("blocked pack splits only pack_locked entries into the pack group", () => {
	const lockedEntry = (fileName, id = fileName) => ({
		...entry(fileName, "mod", 0, id),
		packLocked: true,
	});
	const rows = [
		lockedEntry("pack-a.jar"),
		entry("user.jar"),
		lockedEntry("pack-b.jar"),
	];
	const { pack, user } = splitPackEntries(rows);
	expect(pack.map((e) => e.fileName)).toEqual(["pack-a.jar", "pack-b.jar"]);
	expect(user.map((e) => e.fileName)).toEqual(["user.jar"]);
});

test("editable pack leaves every entry outside the group", () => {
	const rows = [
		{ ...entry("editable.jar"), packLocked: false },
		entry("user.jar"),
	];
	const { pack, user } = splitPackEntries(rows);
	expect(pack).toEqual([]);
	expect(user.map((e) => e.fileName)).toEqual(["editable.jar", "user.jar"]);
});

test("pack group only contains read-only (pack_locked) entries", () => {
	const rows = [
		{ ...entry("pack.jar"), packLocked: true },
		entry("user.jar"),
	];
	const { pack } = splitPackEntries(rows);
	expect(pack.every(isPackLockedEntry)).toBe(true);
});

test("filterAvailable separates global and exclusive copies", () => {
	const item = (overrides) => ({
		id: "a".repeat(40),
		fileName: "shared.jar",
		kind: "mod",
		size: 1,
		origin: "store",
		instanceId: null,
		instanceName: null,
		legacy: false,
		exclusive: false,
		path: "/store/shared.jar",
		...overrides,
	});
	const store = item({});
	const exclusive = item({
		fileName: "shared-new.jar",
		origin: "instance",
		instanceId: "self",
		instanceName: "Pack",
		exclusive: true,
	});
	const items = [store, exclusive];

	expect(filterAvailable(items, "mod", "", "all")).toHaveLength(2);
	expect(
		filterAvailable(items, "mod", "", "global").map((i) => i.origin),
	).toEqual(["store"]);
	expect(
		filterAvailable(items, "mod", "", "exclusive").map((i) => i.instanceId),
	).toEqual(["self"]);
});

test("dedupeAvailable keeps the exclusive row when sha1 exists in both", () => {
	const item = (overrides) => ({
		id: "a".repeat(40),
		fileName: "shared.jar",
		kind: "mod",
		size: 1,
		origin: "store",
		instanceId: null,
		instanceName: null,
		legacy: false,
		exclusive: false,
		path: "/store/shared.jar",
		...overrides,
	});
	const store = item({});
	const exclusive = item({
		fileName: "shared-copy.jar",
		origin: "instance",
		instanceId: "self",
		instanceName: "Pack",
		exclusive: true,
		path: "/game/mods/shared-copy.jar",
	});

	const deduped = dedupeAvailable([exclusive, store]);
	expect(deduped).toHaveLength(1);
	expect(deduped[0].origin).toBe("instance");
	expect(deduped[0].fileName).toBe("shared-copy.jar");
	expect(deduped[0].exclusive).toBe(true);

	const onlyExclusive = dedupeAvailable([exclusive]);
	expect(onlyExclusive).toHaveLength(1);
	expect(onlyExclusive[0].fileName).toBe("shared-copy.jar");
	expect(onlyExclusive[0].exclusive).toBe(true);
});

test("added exclusive copy shows Exclusive badge even with global blob", () => {
	const id = "a".repeat(40);
	const item = (overrides) => ({
		id,
		fileName: "shared.jar",
		kind: "mod",
		size: 1,
		origin: "store",
		instanceId: null,
		instanceName: null,
		legacy: false,
		exclusive: false,
		path: "/store/shared.jar",
		...overrides,
	});
	const store = item({});
	const exclusive = item({
		fileName: "shared-copy.jar",
		origin: "instance",
		instanceId: "self",
		instanceName: "Pack",
		exclusive: true,
		path: "/game/mods/shared-copy.jar",
	});
	const rows = dedupeAvailable([exclusive, store]);
	expect(rows).toHaveLength(1);

	const ownEntries = [
		{ ...entry("shared-copy.jar", "mod", 0, id), linkKind: "copy" },
	];
	expect(isAlreadyAdded(rows[0], ownEntries)).toBe(true);
	expect(availableMode(rows[0], ownEntries, "exclusive")).toBe("exclusive");

	const otherEntries = [];
	expect(isAlreadyAdded(rows[0], otherEntries)).toBe(false);
	expect(availableMode(rows[0], otherEntries, "global")).toBe("exclusive");
});

test("locked group appears when manifest and locked update without remount", () => {
	const userRow = entry("user.jar");
	const rawRow = entry("pack.jar");
	const initial = splitPackEntries([rawRow, userRow], false);
	expect(initial.pack).toEqual([]);
	expect(initial.user).toHaveLength(2);

	const afterManifest = splitPackEntries(
		[{ ...rawRow, packLocked: true }, userRow],
		true,
	);
	expect(afterManifest.pack.map((e) => e.fileName)).toEqual(["pack.jar"]);
	expect(afterManifest.user.map((e) => e.fileName)).toEqual(["user.jar"]);

	const editable = splitPackEntries(
		[{ ...rawRow, packLocked: true }, userRow],
		false,
	);
	expect(editable.pack).toEqual([]);
	expect(editable.user).toHaveLength(2);
});
