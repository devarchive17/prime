import { expect, test } from "bun:test";
import {
	isLoaderVersionInstalled,
	isMcVersionInstalled,
} from "../../../src/lib/utils/versionUtils.ts";

const raw = ["1.21.1", "fabric-loader-0.16.0-1.21.1", "1.21.1-forge-52.0.0"];
const loaderVersions = new Map([
	["fabric:1.21.1", new Set(["0.16.0"])],
	["forge:1.21.1", new Set(["52.0.0"])],
]);

test("MC vanilla instalada por la base vanilla", () => {
	expect(isMcVersionInstalled(raw, loaderVersions, "vanilla", "1.21.1")).toBe(
		true,
	);
	expect(isMcVersionInstalled(raw, loaderVersions, "vanilla", "1.20.1")).toBe(
		false,
	);
});

test("MC con loader: base vanilla o loader para esa MC cuentan", () => {
	// Base vanilla presente aunque falte el loader de esa MC.
	expect(isMcVersionInstalled(raw, loaderVersions, "quilt", "1.21.1")).toBe(
		true,
	);
	// Sin base ni loader para esa MC: no instalada.
	expect(isMcVersionInstalled(raw, loaderVersions, "fabric", "1.20.1")).toBe(
		false,
	);
	// Solo loader instalado (sin entrada vanilla en raw).
	expect(
		isMcVersionInstalled([], loaderVersions, "fabric", "1.21.1"),
	).toBe(true);
	expect(
		isMcVersionInstalled([], loaderVersions, "neoforge", "1.21.1"),
	).toBe(false);
});

test("loader concreto solo si está en el mapa para esa MC", () => {
	expect(
		isLoaderVersionInstalled(loaderVersions, "fabric", "1.21.1", "0.16.0"),
	).toBe(true);
	expect(
		isLoaderVersionInstalled(loaderVersions, "fabric", "1.21.1", "0.15.0"),
	).toBe(false);
	expect(
		isLoaderVersionInstalled(loaderVersions, "fabric", "1.20.1", "0.16.0"),
	).toBe(false);
	expect(isLoaderVersionInstalled(null, "fabric", "1.21.1", "0.16.0")).toBe(
		false,
	);
});
