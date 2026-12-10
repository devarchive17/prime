import { expect, test } from "bun:test";
import {
	filterCards,
	minecraftVersion,
	moveItem,
	sortCards,
	toggleFavorite,
	visibleFavorites,
	withoutInstance,
} from "../../../src/lib/utils/papiInstances.ts";
import { createDebounce } from "../../../src/lib/utils/debounce.ts";

const card = (name, extra = {}) => ({
	id: name,
	name,
	version: "fabric-loader-0.16-1.21",
	loader: "fabric",
	createdAt: 0,
	description: "",
	counts: { mods: 0, worlds: 0, resourcepacks: 0, shaderpacks: 0 },
	broken: false,
	...extra,
});

const cards = [
	card("beta", {
		createdAt: 20,
		counts: { mods: 5, worlds: 0, resourcepacks: 0, shaderpacks: 0 },
	}),
	card("Alpha", {
		createdAt: 30,
		counts: { mods: 1, worlds: 0, resourcepacks: 0, shaderpacks: 0 },
	}),
	card("gamma", {
		createdAt: 10,
		counts: { mods: 9, worlds: 0, resourcepacks: 0, shaderpacks: 0 },
	}),
];

test("filterCards matches name, version and loader, case-insensitive", () => {
	expect(filterCards(cards, "").map((c) => c.id)).toEqual([
		"beta",
		"Alpha",
		"gamma",
	]);
	expect(filterCards(cards, "ALP").map((c) => c.id)).toEqual(["Alpha"]);
	expect(filterCards(cards, "fabric").length).toBe(3);
	expect(filterCards(cards, "1.21").length).toBe(3);
	expect(filterCards(cards, "zzz")).toEqual([]);
});

test("sortCards covers az, za, recent, oldest and mostMods", () => {
	expect(sortCards(cards, "az", []).map((c) => c.id)).toEqual([
		"Alpha",
		"beta",
		"gamma",
	]);
	expect(sortCards(cards, "za", []).map((c) => c.id)).toEqual([
		"gamma",
		"beta",
		"Alpha",
	]);
	expect(sortCards(cards, "recent", []).map((c) => c.id)).toEqual([
		"Alpha",
		"beta",
		"gamma",
	]);
	expect(sortCards(cards, "oldest", []).map((c) => c.id)).toEqual([
		"gamma",
		"beta",
		"Alpha",
	]);
	expect(sortCards(cards, "mostMods", []).map((c) => c.id)).toEqual([
		"gamma",
		"beta",
		"Alpha",
	]);
	// Does not mutate the input.
	expect(cards.map((c) => c.id)).toEqual(["beta", "Alpha", "gamma"]);
});

test("sortCards manual follows the saved order, unknown ids last by name", () => {
	expect(
		sortCards(cards, "manual", ["gamma", "beta"]).map((c) => c.id),
	).toEqual(["gamma", "beta", "Alpha"]);
	expect(sortCards(cards, "manual", []).map((c) => c.id)).toEqual([
		"Alpha",
		"beta",
		"gamma",
	]);
});

test("moveItem relocates ids and ignores unknown or same targets", () => {
	expect(moveItem(["a", "b", "c"], "a", "c")).toEqual(["b", "c", "a"]);
	expect(moveItem(["a", "b", "c"], "c", "a")).toEqual(["c", "a", "b"]);
	expect(moveItem(["a", "b"], "a", "a")).toEqual(["a", "b"]);
	expect(moveItem(["a", "b"], "a", "zzz")).toEqual(["a", "b"]);
});

test("createDebounce trailing-fires after wait and cancel() suppresses it", async () => {
	let calls = 0;
	const run = createDebounce(() => calls++, 20, 1000);
	run();
	run();
	run();
	await Bun.sleep(40);
	expect(calls).toBe(1);

	const cancelled = createDebounce(() => calls++, 20, 1000);
	cancelled();
	cancelled.cancel();
	await Bun.sleep(40);
	expect(calls).toBe(1);
});

test("toggleFavorite adds and removes ids without mutating the input", () => {
	const ids = ["a"];
	expect(toggleFavorite(ids, "b")).toEqual(["a", "b"]);
	expect(toggleFavorite(ids, "a")).toEqual([]);
	expect(ids).toEqual(["a"]);
});

test("visibleFavorites ignores ids that no longer exist", () => {
	const existing = new Set(["a", "c"]);
	expect(visibleFavorites(["a", "gone", "c"], existing)).toEqual(["a", "c"]);
	expect(visibleFavorites([], existing)).toEqual([]);
});

test("withoutInstance removes the deleted instance from favorites", () => {
	expect(withoutInstance(["a", "b", "c"], "b")).toEqual(["a", "c"]);
	expect(withoutInstance(["a"], "zzz")).toEqual(["a"]);
});

test("minecraftVersion strips loader prefixes", () => {
	expect(minecraftVersion("fabric-loader-0.16-1.21")).toBe("1.21");
	expect(minecraftVersion("1.21-neoforge-21.1")).toBe("1.21");
	expect(minecraftVersion("1.20.1")).toBe("1.20.1");
});
