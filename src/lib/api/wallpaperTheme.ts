import { invoke } from "@tauri-apps/api/core";
import {
	applyTheme,
	applyThemeVariables,
	getCachedTheme,
} from "./themeManager.js";
import { wallpaperOverride } from "./wallpaper.js";
import type { Settings } from "../types/types";

/** Aplica la paleta del fondo como overlay en caliente. El tema base no se
 * guarda y conserva tipografía, iconos, layout y animaciones. */
let paletteGeneration = 0;

/** Ruta que activa el tema derivado: fondo propio y opción encendida. */
export function paletteWallpaperPath(settings: Settings): string | null {
	return settings.wallpaper_palette_theme
		? wallpaperOverride(settings.wallpaper_mode, settings.custom_wallpaper)
		: null;
}

export async function applyWallpaperPalette(
	themeId: string,
	wallpaperPath: string | null,
): Promise<void> {
	const generation = ++paletteGeneration;
	let base = getCachedTheme(themeId);
	if (!base) {
		await applyTheme(themeId);
		if (generation !== paletteGeneration) return;
		base = getCachedTheme(themeId);
	}
	if (!base) return;

	if (!wallpaperPath) {
		applyThemeVariables(base);
		return;
	}

	try {
		const variables = await invoke<Record<string, string>>(
			"create_wallpaper_theme",
			{ wallpaperPath, baseVariables: base.variables },
		);
		if (generation !== paletteGeneration) return;
		applyThemeVariables({ ...base, variables });
	} catch (error) {
		if (generation !== paletteGeneration) return;
		console.warn("No se pudo derivar el tema del fondo", error);
	}
}
