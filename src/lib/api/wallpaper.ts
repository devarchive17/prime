import { convertFileSrc } from "@tauri-apps/api/core";

/** "theme" ignora la ruta guardada; "custom" sin imagen deja el fondo del tema. */
export function wallpaperOverride(mode: string, path: string): string | null {
	return mode === "custom" && path ? path : null;
}

/** El fondo propio vive en variables propias: `applyTheme` reescribe
 * `--bg-image` en cada cambio de tema y así la imagen del usuario sobrevive. */
export function applyCustomWallpaper(path: string | null): void {
	const root = document.documentElement;
	if (!path) {
		root.style.removeProperty("--custom-bg-image");
		root.style.removeProperty("--custom-bg-loaded");
		return;
	}
	root.style.setProperty(
		"--custom-bg-image",
		`url("${convertFileSrc(path)}?wallpaper-revision=${Date.now()}")`,
	);
	root.style.setProperty("--custom-bg-loaded", "1");
}
