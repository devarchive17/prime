import { convertFileSrc } from "@tauri-apps/api/core";

export const INSTANCE_LOGOS = [
	"vanilla.png",
	"fabric.png",
	"forge.png",
	"neoforged.png",
	"quilt.png",
	"optifine.png",
	"modth.png",
];

export const PRESET_ICON_PREFIX = "/images/instances/";

export const INSTANCE_ICON_OPTIONS = [
	`${PRESET_ICON_PREFIX}papi-launcher.png`,
	...INSTANCE_LOGOS.map((name) => `${PRESET_ICON_PREFIX}${name}`),
].map((path) => ({
	path,
	label:
		path
			.split("/")
			.pop()
			?.replace(/\.\w+$/, "") ?? path,
}));

const LOGO_MAP: Record<string, string> = {
	vanilla: "vanilla.png",
	fabric: "fabric.png",
	forge: "forge.png",
	neoforge: "neoforged.png",
	quilt: "quilt.png",
	optifine: "optifine.png",
};

export function getLoaderLogo(loader: string): string {
	return `${PRESET_ICON_PREFIX}${LOGO_MAP[loader.toLowerCase()] ?? "vanilla.png"}`;
}

const LOADER_COLOR_VAR: Record<string, string> = {
	vanilla: "--clr-loader-vanilla",
	fabric: "--clr-loader-fabric",
	forge: "--clr-loader-forge",
	neoforge: "--clr-loader-forge",
	quilt: "--clr-loader-quilt",
};

export function getLoaderColorVar(loader: string): string {
	return `var(${LOADER_COLOR_VAR[loader.toLowerCase()] ?? "--text-secondary"})`;
}

export function isPresetIcon(iconPath: string | null): boolean {
	return !!iconPath && iconPath.startsWith(PRESET_ICON_PREFIX);
}

export function isAssetIcon(iconPath: string | null): boolean {
	return !!iconPath && iconPath.startsWith("/images/");
}

export function getDisplayIconSrc(iconPath: string | null): string {
	if (!iconPath) return "/icons/brand/papi-launcher.png";
	if (isPresetIcon(iconPath)) return iconPath;
	return convertFileSrc(iconPath);
}

export function getPreviewIconSrc(iconPath: string | null): string {
	if (!iconPath) return "/icons/brand/papi-launcher.png";
	if (isAssetIcon(iconPath) || iconPath.startsWith("data:")) return iconPath;
	return convertFileSrc(iconPath);
}
