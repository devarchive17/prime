import { convertFileSrc } from "@tauri-apps/api/core";

export const DEFAULT_WALLPAPER_OPACITY = 20;

/** "theme" ignora la ruta guardada; "custom" sin imagen deja el fondo del tema. */
export function wallpaperOverride(mode: string, path: string): string | null {
	return mode === "custom" && path ? path : null;
}

export function clampWallpaperOpacity(value: number | undefined): number {
	if (value == null || !Number.isFinite(value))
		return DEFAULT_WALLPAPER_OPACITY;
	return Math.min(100, Math.max(0, Math.round(value)));
}

/** El fondo propio vive en variables propias: `applyTheme` reescribe
 * `--bg-image` en cada cambio de tema y así la imagen del usuario sobrevive.
 * La opacidad es absoluta (0-100) y solo se aplica con fondo propio. */
export function applyCustomWallpaper(
	path: string | null,
	opacity?: number,
): void {
	const root = document.documentElement;
	if (!path) {
		root.style.removeProperty("--custom-bg-image");
		root.style.removeProperty("--custom-bg-loaded");
		root.style.removeProperty("--custom-bg-opacity");
		return;
	}
	root.style.setProperty(
		"--custom-bg-image",
		`url("${convertFileSrc(path)}?wallpaper-revision=${Date.now()}")`,
	);
	root.style.setProperty("--custom-bg-loaded", "1");
	root.style.setProperty(
		"--custom-bg-opacity",
		String(clampWallpaperOpacity(opacity) / 100),
	);
}
