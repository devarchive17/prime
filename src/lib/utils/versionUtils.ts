import type { McVersion } from "../types/types";

export interface VersionIntegrity {
	version_id: string;
	dependencies: string[];
	missing: string[];
	complete: boolean;
}

export interface VersionStatus {
	version_id: string;
	complete: boolean;
	missing_deps: string[];
}

export function parseInstalledVersion(raw: string): McVersion {
	if (raw.includes("-OptiFine_")) {
		return { loader: "optifine", version: raw, type: "" };
	}
	if (raw.includes("fabric")) {
		const clean = raw
			.replace(/^fabric-loader-[\d.]+-/, "")
			.replace(/-fabric$/, "");
		return { loader: "fabric", version: clean, type: "" };
	}
	if (raw.includes("-neoforge-")) {
		const idx = raw.indexOf("-neoforge-");
		const mcVersion = raw.substring(0, idx);
		const neoforgeVersion = raw.substring(idx + 10);
		return {
			loader: "neoforge",
			version: `${mcVersion}-neoforge-${neoforgeVersion}`,
			type: "",
		};
	}
	if (raw.includes("-forge-")) {
		const idx = raw.indexOf("-forge-");
		const mcVersion = raw.substring(0, idx);
		const forgeVersion = raw.substring(idx + 7);
		return {
			loader: "forge",
			version: `${mcVersion}-forge-${forgeVersion}`,
			type: "",
		};
	}
	if (raw.includes("quilt-loader-")) {
		const clean = raw.replace(/^quilt-loader-[\d.]+-/, "");
		return { loader: "quilt", version: clean, type: "" };
	}
	return { loader: "vanilla", version: raw, type: "" };
}

export function getInstalledMcVersions(raw: string[]): {
	vanilla: Set<string>;
	fabric: Set<string>;
	forge: Set<string>;
	neoforge: Set<string>;
	quilt: Set<string>;
	optifine: Set<string>;
} {
	const vanilla = new Set<string>();
	const fabric = new Set<string>();
	const forge = new Set<string>();
	const neoforge = new Set<string>();
	const quilt = new Set<string>();
	const optifine = new Set<string>();
	for (const v of raw) {
		const parsed = parseInstalledVersion(v);
		if (parsed.loader === "vanilla") vanilla.add(parsed.version);
		else if (parsed.loader === "fabric") fabric.add(parsed.version);
		else if (parsed.loader === "forge") forge.add(parsed.version);
		else if (parsed.loader === "neoforge") neoforge.add(parsed.version);
		else if (parsed.loader === "quilt") quilt.add(parsed.version);
		else if (parsed.loader === "optifine") optifine.add(parsed.version);
	}
	return { vanilla, fabric, forge, neoforge, quilt, optifine };
}

function addInstalledLoaderVersion(
	map: Map<string, Set<string>>,
	loader: string,
	mcVersion: string,
	loaderVersion: string,
) {
	const key = `${loader}:${mcVersion}`;
	if (!map.has(key)) {
		map.set(key, new Set<string>());
	}
	map.get(key)!.add(loaderVersion);
}

/**
 * Devuelve un mapa con las versiones de loader instaladas, agrupadas por
 * loader y versión de Minecraft. La clave es `${loader}:${mcVersion}` y el
 * valor es el conjunto de versiones del loader instaladas para esa
 * combinación.
 */
export function getInstalledLoaderVersions(
	raw: string[],
): Map<string, Set<string>> {
	const result = new Map<string, Set<string>>();

	for (const v of raw) {
		if (v.includes("-OptiFine_")) {
			const [mcVersion, loaderVersion] = v.split("-OptiFine_");
			addInstalledLoaderVersion(
				result,
				"optifine",
				mcVersion,
				loaderVersion,
			);
			continue;
		}
		if (v.includes("fabric-loader-")) {
			const clean = v.replace(/-fabric$/, "");
			const prefix = "fabric-loader-";
			const rest = clean.substring(prefix.length);
			const dash = rest.indexOf("-");
			if (dash === -1) continue;
			const loaderVersion = rest.substring(0, dash);
			const mcVersion = rest.substring(dash + 1);
			addInstalledLoaderVersion(
				result,
				"fabric",
				mcVersion,
				loaderVersion,
			);
		} else if (v.includes("quilt-loader-")) {
			const prefix = "quilt-loader-";
			const rest = v.substring(prefix.length);
			const dash = rest.indexOf("-");
			if (dash === -1) continue;
			const loaderVersion = rest.substring(0, dash);
			const mcVersion = rest.substring(dash + 1);
			addInstalledLoaderVersion(
				result,
				"quilt",
				mcVersion,
				loaderVersion,
			);
		} else if (v.includes("-neoforge-")) {
			const idx = v.indexOf("-neoforge-");
			const mcVersion = v.substring(0, idx);
			const loaderVersion = v.substring(idx + 10);
			addInstalledLoaderVersion(
				result,
				"neoforge",
				mcVersion,
				loaderVersion,
			);
		} else if (v.includes("-forge-")) {
			const idx = v.indexOf("-forge-");
			const mcVersion = v.substring(0, idx);
			const loaderVersion = v.substring(idx + 7);
			addInstalledLoaderVersion(
				result,
				"forge",
				mcVersion,
				loaderVersion,
			);
		}
	}

	return result;
}

/** Una MC está instalada si está la base vanilla o algún loader para esa MC. */
export function isMcVersionInstalled(
	raw: string[],
	loaderVersions: Map<string, Set<string>> | null,
	loader: string,
	mcVersion: string,
): boolean {
	if (raw.includes(mcVersion)) return true;
	if (loader === "vanilla") return false;
	return (loaderVersions?.get(`${loader}:${mcVersion}`)?.size ?? 0) > 0;
}

/** Un loader concreto está instalado solo si el mapa lo trae para esa MC. */
export function isLoaderVersionInstalled(
	loaderVersions: Map<string, Set<string>> | null,
	loader: string,
	mcVersion: string,
	loaderVersion: string,
): boolean {
	return (
		loaderVersions?.get(`${loader}:${mcVersion}`)?.has(loaderVersion) ??
		false
	);
}

export interface ParsedVersionId {
	loader: "vanilla" | "fabric" | "quilt" | "forge" | "neoforge" | "optifine";
	mcVersion: string;
	loaderVersion: string;
}

export const LOADER_LABELS: Record<ParsedVersionId["loader"], string> = {
	vanilla: "",
	fabric: "Fabric",
	quilt: "Quilt",
	forge: "Forge",
	neoforge: "NeoForge",
	optifine: "OptiFine",
};

/** Desarma un id compuesto (`fabric-loader-x-1.21`, `1.21-forge-y`, …) en sus partes. */
export function parseVersionId(
	version: string | null | undefined,
): ParsedVersionId {
	if (!version)
		return { loader: "vanilla", mcVersion: "", loaderVersion: "" };

	const fabricMatch = version.match(/^fabric-loader-([\d.]+)-(.+)$/);
	if (fabricMatch)
		return {
			loader: "fabric",
			mcVersion: fabricMatch[2],
			loaderVersion: fabricMatch[1],
		};

	const quiltMatch = version.match(/^quilt-loader-([\d.]+)-(.+)$/);
	if (quiltMatch)
		return {
			loader: "quilt",
			mcVersion: quiltMatch[2],
			loaderVersion: quiltMatch[1],
		};

	const neoforgeIdx = version.indexOf("-neoforge-");
	const optifineIdx = version.indexOf("-OptiFine_");
	if (optifineIdx >= 0)
		return {
			loader: "optifine",
			mcVersion: version.substring(0, optifineIdx),
			loaderVersion: version.substring(optifineIdx + 10),
		};
	if (neoforgeIdx >= 0)
		return {
			loader: "neoforge",
			mcVersion: version.substring(0, neoforgeIdx),
			loaderVersion: version.substring(neoforgeIdx + 10),
		};

	const forgeIdx = version.indexOf("-forge-");
	if (forgeIdx >= 0)
		return {
			loader: "forge",
			mcVersion: version.substring(0, forgeIdx),
			loaderVersion: version.substring(forgeIdx + 7),
		};

	return { loader: "vanilla", mcVersion: version, loaderVersion: "" };
}

/** Etiqueta para listas: `Minecraft 1.21.1 · Fabric 0.16.0` (o solo MC si es vanilla). */
export function describeInstalledVersion(raw: string): string {
	const parsed = parseVersionId(raw);
	const label = LOADER_LABELS[parsed.loader];
	if (!label) return `Minecraft ${parsed.mcVersion}`;
	return `Minecraft ${parsed.mcVersion} · ${label}${parsed.loaderVersion ? ` ${parsed.loaderVersion}` : ""}`;
}
