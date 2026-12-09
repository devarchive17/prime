import { expect, test } from "bun:test";
import {
	applyCustomWallpaper,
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

		applyCustomWallpaper(wallpaperOverride("theme", "/w/wallpaper_a.jpg"));

		expect(properties.has("--custom-bg-image")).toBe(false);
		expect(properties.has("--custom-bg-loaded")).toBe(false);
	});
});
