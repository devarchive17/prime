<script lang="ts">
	import { open } from "@tauri-apps/plugin-dialog";
	import { convertFileSrc, invoke } from "@tauri-apps/api/core";
	import {
		launcherStore,
		showError,
		showSuccess,
	} from "#lib/state/state.svelte.js";
	import { t } from "#lib/i18n/index.js";
	import {
		applyCustomWallpaper,
		wallpaperOverride,
	} from "#lib/api/wallpaper.js";
	import SegmentedControl from "./SegmentedControl.svelte";
	import "./controls.css";

	let { onsave }: { onsave: () => Promise<void> } = $props();
	let uploading = $state(false);

	const mode = $derived(
		launcherStore.settings.wallpaper_mode === "custom" ? "custom" : "theme",
	);
	const customPath = $derived(launcherStore.settings.custom_wallpaper);
	const modes = $derived([
		{ value: "theme", label: t("settings.wallpaper.theme") },
		{ value: "custom", label: t("settings.wallpaper.custom") },
	]);

	async function selectMode(value: string) {
		const next = value === "custom" ? "custom" : "theme";
		if (next === mode) return;
		const previous = mode;
		launcherStore.settings.wallpaper_mode = next;
		applyCustomWallpaper(wallpaperOverride(next, customPath));
		try {
			await onsave();
		} catch (error) {
			launcherStore.settings.wallpaper_mode = previous;
			applyCustomWallpaper(wallpaperOverride(previous, customPath));
			showError(t("settings.wallpaper.errorTitle"), String(error));
		}
	}

	async function uploadWallpaper() {
		if (uploading) return;
		uploading = true;
		const previousMode = launcherStore.settings.wallpaper_mode;
		const previousPath = launcherStore.settings.custom_wallpaper;
		try {
			const selected = await open({
				multiple: false,
				filters: [
					{
						name: t("settings.wallpaper.filter"),
						extensions: [
							"png",
							"jpg",
							"jpeg",
							"webp",
							"gif",
							"bmp",
						],
					},
				],
			});
			if (!selected || typeof selected !== "string") return;

			const path = await invoke<string>("set_custom_wallpaper", {
				sourcePath: selected,
			});
			launcherStore.settings.custom_wallpaper = path;
			launcherStore.settings.wallpaper_mode = "custom";
			applyCustomWallpaper(path);
			try {
				await onsave();
			} catch (error) {
				// La ruta anterior sigue existiendo: nunca se pisa el archivo.
				launcherStore.settings.custom_wallpaper = previousPath;
				launcherStore.settings.wallpaper_mode = previousMode;
				applyCustomWallpaper(
					wallpaperOverride(previousMode, previousPath),
				);
				throw error;
			}
			showSuccess(
				t("settings.wallpaper.successTitle"),
				t("settings.wallpaper.successMessage"),
			);
			if (previousPath && previousPath !== path) {
				void invoke("remove_custom_wallpaper_file", {
					path: previousPath,
				}).catch(() => {});
			}
		} catch (error) {
			showError(t("settings.wallpaper.errorTitle"), String(error));
		} finally {
			uploading = false;
		}
	}
</script>

<div class="wallpaper-settings" aria-busy={uploading}>
	<SegmentedControl
		id="wallpaper-mode"
		label={t("settings.wallpaper.title")}
		value={mode}
		options={modes}
		disabled={uploading}
		onchange={selectMode}
	/>
	{#if mode === "custom"}
		<div class="wallpaper-custom">
			<button
				type="button"
				class="detect-btn upload-btn"
				disabled={uploading}
				onclick={uploadWallpaper}
			>
				{uploading
					? t("settings.wallpaper.uploading")
					: t("settings.wallpaper.upload")}
			</button>
			{#if customPath}
				<img
					class="wallpaper-preview"
					src={convertFileSrc(customPath)}
					alt={t("settings.wallpaper.previewAlt")}
				/>
			{/if}
		</div>
	{/if}
	<p class="qm-ram-hint">{t("settings.wallpaper.hint")}</p>
</div>

<style>
	.wallpaper-settings {
		display: flex;
		flex-direction: column;
		gap: 12px;
		padding-top: 10px;
	}
	.wallpaper-custom {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 10px;
	}
	.upload-btn {
		padding: 8px 14px;
	}
	.upload-btn:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.wallpaper-preview {
		width: 100%;
		max-width: 320px;
		aspect-ratio: 16 / 9;
		object-fit: cover;
		border: 1px solid var(--border-color);
		border-radius: var(--border-radius-sm);
	}
	.wallpaper-settings :global(.qm-ram-hint) {
		margin: 0;
		padding: 0;
	}
</style>
