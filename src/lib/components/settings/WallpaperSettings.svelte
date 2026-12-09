<script lang="ts">
	import { ask, open } from "@tauri-apps/plugin-dialog";
	import { convertFileSrc, invoke } from "@tauri-apps/api/core";
	import {
		launcherStore,
		showError,
		showSuccess,
	} from "#lib/state/state.svelte.js";
	import { t } from "#lib/i18n/index.js";
	import {
		applyCustomWallpaper,
		clampWallpaperOpacity,
		wallpaperOverride,
	} from "#lib/api/wallpaper.js";
	import SegmentedControl from "./SegmentedControl.svelte";
	import "./controls.css";

	let { onsave }: { onsave: () => Promise<void> } = $props();
	let uploading = $state(false);
	let deleting = $state(false);

	const mode = $derived(
		launcherStore.settings.wallpaper_mode === "custom" ? "custom" : "theme",
	);
	const customPath = $derived(launcherStore.settings.custom_wallpaper);
	const opacity = $derived(
		clampWallpaperOpacity(launcherStore.settings.wallpaper_opacity),
	);
	let savedOpacity = clampWallpaperOpacity(
		launcherStore.settings.wallpaper_opacity,
	);

	function updateOpacity(value: number) {
		const next = clampWallpaperOpacity(value);
		launcherStore.settings.wallpaper_opacity = next;
		applyCustomWallpaper(wallpaperOverride(mode, customPath), next);
	}

	async function commitOpacity() {
		if (opacity === savedOpacity) return;
		const previous = savedOpacity;
		try {
			await onsave();
			savedOpacity = opacity;
		} catch (error) {
			launcherStore.settings.wallpaper_opacity = previous;
			applyCustomWallpaper(wallpaperOverride(mode, customPath), previous);
			showError(t("settings.wallpaper.errorTitle"), String(error));
		}
	}
	const modes = $derived([
		{ value: "theme", label: t("settings.wallpaper.theme") },
		{ value: "custom", label: t("settings.wallpaper.custom") },
	]);

	async function selectMode(value: string) {
		const next = value === "custom" ? "custom" : "theme";
		if (next === mode) return;
		const previous = mode;
		launcherStore.settings.wallpaper_mode = next;
		applyCustomWallpaper(wallpaperOverride(next, customPath), opacity);
		try {
			await onsave();
		} catch (error) {
			launcherStore.settings.wallpaper_mode = previous;
			applyCustomWallpaper(
				wallpaperOverride(previous, customPath),
				opacity,
			);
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
			applyCustomWallpaper(path, opacity);
			try {
				await onsave();
			} catch (error) {
				// La ruta anterior sigue existiendo: nunca se pisa el archivo.
				launcherStore.settings.custom_wallpaper = previousPath;
				launcherStore.settings.wallpaper_mode = previousMode;
				applyCustomWallpaper(
					wallpaperOverride(previousMode, previousPath),
					opacity,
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

	async function deleteWallpaper() {
		if (!customPath || uploading || deleting) return;
		deleting = true;
		const previousPath = customPath;
		const previousMode = mode;
		try {
			const confirmed = await ask(
				t("settings.wallpaper.deleteConfirmDesc"),
				{
					title: t("settings.wallpaper.deleteConfirmTitle"),
					kind: "warning",
					okLabel: t("settings.wallpaper.remove"),
					cancelLabel: t("common.cancel"),
				},
			);
			if (!confirmed) return;

			launcherStore.settings.custom_wallpaper = "";
			launcherStore.settings.wallpaper_mode = "theme";
			applyCustomWallpaper(null);
			try {
				await onsave();
			} catch (error) {
				// El archivo aún existe: recién se borra tras guardar bien.
				launcherStore.settings.custom_wallpaper = previousPath;
				launcherStore.settings.wallpaper_mode = previousMode;
				applyCustomWallpaper(
					wallpaperOverride(previousMode, previousPath),
					opacity,
				);
				throw error;
			}
			showSuccess(
				t("settings.wallpaper.successTitle"),
				t("settings.wallpaper.removedMessage"),
			);
			void invoke("remove_custom_wallpaper_file", {
				path: previousPath,
			}).catch(() => {});
		} catch (error) {
			showError(t("settings.wallpaper.deleteErrorTitle"), String(error));
		} finally {
			deleting = false;
		}
	}
</script>

<div class="wallpaper-settings" aria-busy={uploading || deleting}>
	<SegmentedControl
		id="wallpaper-mode"
		label={t("settings.wallpaper.title")}
		value={mode}
		options={modes}
		disabled={uploading || deleting}
		onchange={selectMode}
	/>
	{#if mode === "custom"}
		<div class="wallpaper-custom">
			<button
				type="button"
				class="detect-btn upload-btn"
				disabled={uploading || deleting}
				onclick={uploadWallpaper}
			>
				{uploading
					? t("settings.wallpaper.uploading")
					: t("settings.wallpaper.upload")}
			</button>
			<div class="range-field">
				<label class="input-label" for="wallpaper-opacity">
					{t("settings.wallpaper.opacity")}
					<output for="wallpaper-opacity">{opacity} %</output>
				</label>
				<input
					id="wallpaper-opacity"
					class="qm-range-input"
					type="range"
					min="0"
					max="100"
					step="1"
					value={opacity}
					style:--range-fill={`${opacity}%`}
					disabled={uploading || deleting}
					oninput={(event) =>
						updateOpacity(event.currentTarget.valueAsNumber)}
					onchange={commitOpacity}
				/>
			</div>
			{#if customPath}
				<img
					class="wallpaper-preview"
					src={convertFileSrc(customPath)}
					alt={t("settings.wallpaper.previewAlt")}
					style:opacity={opacity / 100}
				/>
				<button
					type="button"
					class="detect-btn upload-btn delete-btn"
					disabled={uploading || deleting}
					onclick={deleteWallpaper}
				>
					{t("settings.wallpaper.remove")}
				</button>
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
	.delete-btn:hover:not(:disabled) {
		border-color: var(--color-error);
		color: var(--color-error);
	}
	.range-field {
		display: flex;
		flex-direction: column;
		gap: 6px;
		width: 100%;
		max-width: 320px;
		min-width: 0;
	}
	.range-field label {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
	}
	.range-field output {
		flex-shrink: 0;
		color: var(--text-muted);
		font-size: 0.75rem;
	}
	.wallpaper-preview {
		width: 100%;
		max-width: 320px;
		aspect-ratio: 16 / 9;
		object-fit: cover;
		background: var(--bg-main);
		border: 1px solid var(--border-color);
		border-radius: var(--border-radius-sm);
	}
	.wallpaper-settings :global(.qm-ram-hint) {
		margin: 0;
		padding: 0;
	}
</style>
