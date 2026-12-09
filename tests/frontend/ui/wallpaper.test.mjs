import { expect, test } from "bun:test";
import {
	applyCustomWallpaper,
	clampWallpaperOpacity,
	wallpaperOverride,
} from "../../../src/lib/api/wallpaper.ts";

function withRoot(run) {
	const windowDescriptor = Object.getOwnPropertyDescriptor(
		globalThis,
		"window",
	);
	const documentDescriptor = Object.getOwnPropertyDescriptor(
		globalThis,
		"document",
	);
	const properties = new Map();
	Object.defineProperty(globalThis, "window", {
		configurable: true,
		value: {
			__TAURI_INTERNALS__: {
				convertFileSrc: (path, protocol = "asset") =>
					`${protocol}://localhost${path}`,
			},
		},
	});
	Object.defineProperty(globalThis, "document", {
		configurable: true,
		value: {
			documentElement: {
				style: {
					setProperty: (key, value) => properties.set(key, value),
					removeProperty: (key) => properties.delete(key),
					getPropertyValue: (key) => properties.get(key) ?? "",
				},
			},
		},
	});
	try {
		run(properties);
	} finally {
		if (windowDescriptor)
			Object.defineProperty(globalThis, "window", windowDescriptor);
		else delete globalThis.window;
		if (documentDescriptor)
			Object.defineProperty(globalThis, "document", documentDescriptor);
		else delete globalThis.document;
	}
}

test("theme mode ignores the saved image and custom without an image falls back to the theme", () => {
	expect(wallpaperOverride("theme", "/w/wallpaper_a.jpg")).toBeNull();
	expect(wallpaperOverride("custom", "")).toBeNull();
	expect(wallpaperOverride("custom", "/w/wallpaper_a.jpg")).toBe(
		"/w/wallpaper_a.jpg",
	);
});

test("custom wallpaper sets its own root variables and theme mode clears them", () => {
	withRoot((properties) => {
		applyCustomWallpaper("/w/wallpaper_a.jpg");

		const image = properties.get("--custom-bg-image");
		expect(image).toContain("asset://localhost/w/wallpaper_a.jpg");
		expect(image).toContain("wallpaper-revision=");
		expect(properties.get("--custom-bg-loaded")).toBe("1");
		expect(properties.get("--custom-bg-opacity")).toBe("0.2");

		applyCustomWallpaper(wallpaperOverride("theme", "/w/wallpaper_a.jpg"));

		expect(properties.has("--custom-bg-image")).toBe(false);
		expect(properties.has("--custom-bg-loaded")).toBe(false);
		expect(properties.has("--custom-bg-opacity")).toBe(false);
	});
});

test("opacity is clamped to 0-100 with the theme default", () => {
	expect(clampWallpaperOpacity(undefined)).toBe(20);
	expect(clampWallpaperOpacity(Number.NaN)).toBe(20);
	expect(clampWallpaperOpacity(-10)).toBe(0);
	expect(clampWallpaperOpacity(55.4)).toBe(55);
	expect(clampWallpaperOpacity(250)).toBe(100);

	withRoot((properties) => {
		applyCustomWallpaper("/w/wallpaper_a.jpg", 80);
		expect(properties.get("--custom-bg-opacity")).toBe("0.8");

		applyCustomWallpaper("/w/wallpaper_a.jpg", 0);
		expect(properties.get("--custom-bg-opacity")).toBe("0");
	});
});
