import { expect, test } from "bun:test";
import { matchesQuery } from "../../../src/lib/utils/fuzzySearch";

test("typo tolerance: teror finds terror", () => {
	expect(matchesQuery("teror", ["Terror - Episodio 1"])).toBe(true);
	expect(matchesQuery("optifne", ["OptiFine HD"])).toBe(true);
});

test("accents and separators are ignored", () => {
	expect(matchesQuery("pocion", ["Poción de fuerza"])).toBe(true);
	expect(matchesQuery("jei forge", ["jei-1.20.1-forge.jar"])).toBe(true);
});

test("token order does not matter, short queries stay strict", () => {
	expect(matchesQuery("map journey", ["JourneyMap"])).toBe(true);
	expect(matchesQuery("xyz", ["Just Enough Items"])).toBe(false);
	expect(matchesQuery("", ["anything"])).toBe(true);
});
