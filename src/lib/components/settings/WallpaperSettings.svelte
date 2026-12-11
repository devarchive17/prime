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
		clampWallpaperOpacity,
		wallpaperOverride,
	} from "#lib/api/wallpaper.js";
	import ModalBase from "#lib/components/layout/ModalBase.svelte";
	import SegmentedControl from "./SegmentedControl.svelte";
	import "./controls.css";

	let { onsave }: { onsave: () => Promise<void> } = $props();
	let uploading = $state(false);
	let deleting = $state(false);
	let confirmDeleteOpen = $state(false);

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

	async function togglePaletteTheme(event: Event) {
		const input = event.currentTarget as HTMLInputElement;
		launcherStore.settings.wallpaper_palette_theme = input.checked;
		await onsave();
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

	function requestDeleteWallpaper() {
		if (!customPath || uploading || deleting) return;
		confirmDeleteOpen = true;
	}

	async function deleteWallpaper() {
		confirmDeleteOpen = false;
		if (!customPath || uploading || deleting) return;
		deleting = true;
		const previousPath = customPath;
		const previousMode = mode;
		try {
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
					onclick={requestDeleteWallpaper}
				>
					{t("settings.wallpaper.remove")}
				</button>
				<div class="palette-switch">
					<input
						id="wallpaper-palette-theme"
						type="checkbox"
						role="switch"
						checked={launcherStore.settings.wallpaper_palette_theme}
						aria-describedby="wallpaper-palette-theme-hint"
						onchange={togglePaletteTheme}
					/>
					<label for="wallpaper-palette-theme">
						{t("settings.wallpaper.paletteTheme")}
					</label>
				</div>
				<p id="wallpaper-palette-theme-hint" class="qm-ram-hint">
					{t("settings.wallpaper.paletteThemeHint")}
				</p>
			{/if}
		</div>
	{/if}
	<p class="qm-ram-hint">{t("settings.wallpaper.hint")}</p>
</div>

<ModalBase
	bind:open={confirmDeleteOpen}
	title={t("settings.wallpaper.deleteConfirmTitle")}
>
	<p class="confirmation-message">
		{t("settings.wallpaper.deleteConfirmDesc")}
	</p>
	{#snippet footer()}
		<button
			type="button"
			class="btn-secondary"
			onclick={() => (confirmDeleteOpen = false)}
			>{t("common.cancel")}</button
		>
		<button type="button" class="btn-primary" onclick={deleteWallpaper}
			>{t("settings.wallpaper.remove")}</button
		>
	{/snippet}
</ModalBase>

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
	.palette-switch {
		display: flex;
		align-items: center;
		gap: 10px;
		cursor: pointer;
		user-select: none;
	}
	.palette-switch label {
		font-size: 0.85rem;
		color: var(--text-secondary);
		cursor: pointer;
		transition: color 0.2s;
	}
	.palette-switch:hover label {
		color: var(--text-primary);
	}
	.palette-switch input[type="checkbox"] {
		appearance: none;
		-webkit-appearance: none;
		position: relative;
		flex-shrink: 0;
		box-sizing: border-box;
		width: 38px;
		height: 22px;
		margin: 0;
		border-radius: 999px;
		background: var(--bg-input);
		border: 1px solid var(--border-color);
		box-shadow: var(--shadow-inset);
		cursor: pointer;
		transition:
			background 0.2s,
			border-color 0.2s;
	}
	.palette-switch input[type="checkbox"]::after {
		content: "";
		position: absolute;
		top: 2px;
		left: 2px;
		width: 14px;
		height: 14px;
		border-radius: 50%;
		background: var(--text-muted);
		transition:
			transform 0.2s,
			background 0.2s;
	}
	.palette-switch input[type="checkbox"]:checked {
		background: var(--accent);
		border-color: var(--accent);
	}
	.palette-switch input[type="checkbox"]:checked::after {
		transform: translateX(16px);
		background: var(--accent-text);
	}
	.palette-switch input[type="checkbox"]:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 3px;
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
