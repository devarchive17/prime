import { expect, test } from "bun:test";
import {
	describeInstalledVersion,
	isLoaderVersionInstalled,
	isMcVersionInstalled,
	parseVersionId,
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
	expect(isMcVersionInstalled([], loaderVersions, "fabric", "1.21.1")).toBe(
		true,
	);
	expect(isMcVersionInstalled([], loaderVersions, "neoforge", "1.21.1")).toBe(
		false,
	);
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

test("parseVersionId desarma cada loader", () => {
	expect(parseVersionId("1.21.1")).toEqual({
		loader: "vanilla",
		mcVersion: "1.21.1",
		loaderVersion: "",
	});
	expect(parseVersionId("fabric-loader-0.16.0-1.21.1")).toEqual({
		loader: "fabric",
		mcVersion: "1.21.1",
		loaderVersion: "0.16.0",
	});
	expect(parseVersionId("quilt-loader-0.27.0-1.21.1")).toEqual({
		loader: "quilt",
		mcVersion: "1.21.1",
		loaderVersion: "0.27.0",
	});
	expect(parseVersionId("1.21.1-forge-52.0.0")).toEqual({
		loader: "forge",
		mcVersion: "1.21.1",
		loaderVersion: "52.0.0",
	});
	expect(parseVersionId("1.21.1-neoforge-21.1.0")).toEqual({
		loader: "neoforge",
		mcVersion: "1.21.1",
		loaderVersion: "21.1.0",
	});
	expect(parseVersionId("1.21.1-OptiFine_HD_U_J")).toEqual({
		loader: "optifine",
		mcVersion: "1.21.1",
		loaderVersion: "HD_U_J",
	});
	expect(parseVersionId(null)).toEqual({
		loader: "vanilla",
		mcVersion: "",
		loaderVersion: "",
	});
});

test("describeInstalledVersion arma la etiqueta legible", () => {
	expect(describeInstalledVersion("1.21.1")).toBe("Minecraft 1.21.1");
	expect(describeInstalledVersion("fabric-loader-0.16.0-1.21.1")).toBe(
		"Minecraft 1.21.1 · Fabric 0.16.0",
	);
	expect(describeInstalledVersion("1.21.1-neoforge-21.1.0")).toBe(
		"Minecraft 1.21.1 · NeoForge 21.1.0",
	);
});
