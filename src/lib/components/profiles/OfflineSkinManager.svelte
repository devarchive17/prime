<script lang="ts">
	import { onMount } from "svelte";
	import { fly } from "svelte/transition";
	import { convertFileSrc } from "@tauri-apps/api/core";
	import { open as openDialog } from "@tauri-apps/plugin-dialog";
	import { t } from "#lib/i18n/index.js";
	import Icon from "#lib/icons/Icon.svelte";
	import {
		getSkinPreviewData,
		setOfflineCape,
		setOfflineSkin,
		setOfflineSkinUrl,
	} from "#lib/api/cubicApi.js";
	import {
		catalogViewUrl,
		type CatalogSkin,
	} from "#lib/api/mosaicarySkins.js";
	import { showError, showSuccess } from "#lib/state/state.svelte.js";
	import { bumpAvatarVersion } from "#lib/state/avatarCache.svelte.js";
	import {
		canUseSkinModel,
		detectSkinModelFromUrl,
		type SkinModel,
	} from "#lib/utils/skinModel.js";
	import SkinPreview from "./SkinPreview.svelte";
	import { lazyComponent } from "#lib/utils/lazyComponent.svelte.js";
	import SkinCloset from "./SkinCloset.svelte";

	interface Props {
		/** Sin uuid (alta de cuenta) solo reporta la elección; con uuid persiste al guardar. */
		uuid?: string;
		skinPath?: string | null;
		skinModel?: SkinModel;
		capePath?: string | null;
		/** En el alta de cuenta la tarjeta va compacta para no estirar el modal. */
		compact?: boolean;
		onChange?: (
			path: string | null,
			model: SkinModel,
			cape: string | null,
		) => void;
	}

	let {
		uuid,
		skinPath = null,
		skinModel = "classic",
		capePath = null,
		compact = false,
		onChange,
	}: Props = $props();

	interface PendingSkin {
		filePath: string | null;
		sourceUrl: string | null;
		previewUrl: string;
		variant: SkinModel;
	}

	let pendingSkin = $state<PendingSkin | null>(null);
	let modelOverride = $state<SkinModel | null>(null);
	let detectedModel = $state<SkinModel | null>(null);
	let capeDraft = $state<{
		path: string | null;
		previewUrl: string | null;
	} | null>(null);
	let processing = $state(false);
	let catalogOpen = $state(false);
	const catalogPanel = lazyComponent(
		() => import("./SkinCatalogModal.svelte"),
		() => catalogOpen,
		(error) => {
			catalogOpen = false;
			showError(t("errors.title"), String(error));
		},
	);
	const SkinCatalogModal = $derived(catalogPanel.component);

	function preloadCatalog() {
		void import("./SkinCatalogModal.svelte").catch(() => {});
	}

	let draggingPng = $state(false);
	let dropTargetActive = $state(false);
	let closetRefresh = $state(0);
	let currentSkinPreview = $state("");
	let currentCapePreview = $state<string | null>(null);

	const currentModel: SkinModel = $derived(
		pendingSkin?.variant ??
			modelOverride ??
			(skinModel === "slim" ? "slim" : "classic"),
	);
	const classicLocked = $derived(detectedModel === "slim");
	const hasPending = $derived(
		pendingSkin !== null || modelOverride !== null || capeDraft !== null,
	);
	const previewSkinUrl = $derived(
		pendingSkin?.previewUrl ?? currentSkinPreview,
	);
	const previewCapeUrl = $derived(
		capeDraft ? capeDraft.previewUrl : currentCapePreview,
	);
	const effectiveCapePath = $derived(
		capeDraft ? capeDraft.path : (capePath ?? null),
	);

	async function loadCurrentPreview(
		path: string | null | undefined,
		kind: "skin" | "cape",
	) {
		if (!path) {
			if (kind === "skin") {
				currentSkinPreview = "";
				if (!pendingSkin) detectedModel = null;
			} else {
				currentCapePreview = null;
			}
			return;
		}
		try {
			const previewUrl = convertFileSrc(await getSkinPreviewData(path));
			if (kind === "skin") {
				currentSkinPreview = previewUrl;
				if (!pendingSkin) {
					detectedModel = await detectSkinModelFromUrl(previewUrl);
				}
			} else {
				currentCapePreview = previewUrl;
			}
		} catch {
			// Sin preview la tarjeta muestra el estado vacío, igual que sin skin.
		}
	}

	$effect(() => {
		void loadCurrentPreview(skinPath, "skin");
	});
	$effect(() => {
		void loadCurrentPreview(capePath, "cape");
	});

	function discardChanges() {
		pendingSkin = null;
		modelOverride = null;
		capeDraft = null;
		detectedModel = null;
		if (skinPath) void loadCurrentPreview(skinPath, "skin");
		if (capePath) void loadCurrentPreview(capePath, "cape");
	}

	async function pickPng(): Promise<string | null> {
		const dialogResult = await openDialog({
			multiple: false,
			filters: [{ name: "Minecraft Skin", extensions: ["png"] }],
		});
		if (!dialogResult || Array.isArray(dialogResult)) return null;
		return dialogResult;
	}

	async function handleFileUpload(filePath?: string) {
		const selected = filePath ?? (await pickPng());
		if (!selected) return;
		let previewUrl: string;
		try {
			previewUrl = convertFileSrc(await getSkinPreviewData(selected));
		} catch (err) {
			showError(t("errors.title"), String(err));
			return;
		}
		const detected = await detectSkinModelFromUrl(previewUrl);
		detectedModel = detected;
		const variant: SkinModel = detected === "slim" ? "slim" : currentModel;
		pendingSkin = {
			filePath: selected,
			sourceUrl: null,
			previewUrl,
			variant,
		};
		modelOverride = null;
	}

	async function handleCatalogPick(skin: CatalogSkin) {
		const view = catalogViewUrl(skin.png);
		const detected = await detectSkinModelFromUrl(view);
		detectedModel = detected;
		pendingSkin = {
			filePath: null,
			sourceUrl: skin.png,
			previewUrl: view,
			variant: detected === "slim" ? "slim" : skin.model,
		};
		modelOverride = null;
	}

	async function handleDroppedSkinFile(paths: string[]) {
		const png = paths.find((p) => p.toLowerCase().endsWith(".png"));
		if (!png) {
			showError(
				t("errors.title"),
				t("userMenu.skinCape.invalidSkinFile"),
			);
			return;
		}
		await handleFileUpload(png);
	}

	function handleModelChange(model: SkinModel) {
		if (!canUseSkinModel(detectedModel, model)) return;
		if (pendingSkin) {
			pendingSkin.variant = model;
		} else {
			modelOverride = model;
		}
	}

	async function handleCapePick() {
		const selected = await pickPng();
		if (!selected) return;
		let previewUrl: string | null;
		try {
			previewUrl = convertFileSrc(await getSkinPreviewData(selected));
		} catch {
			previewUrl = null;
		}
		capeDraft = { path: selected, previewUrl };
	}

	async function handleSaveChanges() {
		if (!canUseSkinModel(detectedModel, currentModel)) {
			showError(
				t("errors.title"),
				t("userMenu.skinCape.modelLockedSlim"),
			);
			return;
		}
		processing = true;
		try {
			const nextCape = capeDraft ? capeDraft.path : (capePath ?? null);
			if (!uuid) {
				onChange?.(
					pendingSkin?.filePath ?? skinPath ?? null,
					currentModel,
					nextCape,
				);
				discardChanges();
				return;
			}

			let nextPath = skinPath ?? null;
			let nextModel = currentModel;
			if (pendingSkin?.sourceUrl) {
				const user = await setOfflineSkinUrl(
					uuid,
					pendingSkin.sourceUrl,
					pendingSkin.variant,
				);
				nextPath = user.offline_skin_path ?? nextPath;
				nextModel = pendingSkin.variant;
			} else if (pendingSkin?.filePath) {
				const user = await setOfflineSkin(
					uuid,
					pendingSkin.filePath,
					pendingSkin.variant,
				);
				nextPath = user.offline_skin_path ?? nextPath;
				nextModel = pendingSkin.variant;
			} else if (modelOverride && skinPath) {
				await setOfflineSkin(uuid, skinPath, modelOverride);
				nextModel = modelOverride;
			}
			if (capeDraft) {
				await setOfflineCape(uuid, capeDraft.path);
			}
			onChange?.(nextPath, nextModel, nextCape);
			bumpAvatarVersion(uuid);
			closetRefresh += 1;
			showSuccess(
				t("userMenu.skinCape.changesSaved"),
				t("userMenu.skinCape.changesSavedDesc"),
			);
			discardChanges();
		} catch (err) {
			showError(t("errors.title"), String(err));
		} finally {
			processing = false;
		}
	}

	onMount(() => {
		let mounted = true;
		let unlisten: (() => void) | null = null;

		async function setupDragDrop() {
			try {
				const { getCurrentWebview } =
					await import("@tauri-apps/api/webview");
				unlisten = await getCurrentWebview().onDragDropEvent(
					(event) => {
						if (!mounted) return;
						const payload = event.payload as {
							type: string;
							paths?: string[];
						};
						if (
							payload.type === "enter" ||
							payload.type === "over"
						) {
							draggingPng = (payload.paths ?? []).some((p) =>
								p.toLowerCase().endsWith(".png"),
							);
						} else if (payload.type === "leave") {
							draggingPng = false;
							dropTargetActive = false;
						} else if (payload.type === "drop") {
							if (dropTargetActive) {
								void handleDroppedSkinFile(payload.paths ?? []);
							}
							draggingPng = false;
							dropTargetActive = false;
						}
					},
				);
			} catch (e) {
				console.warn("Drag-drop not available:", e);
			}
		}

		void setupDragDrop();
		return () => {
			mounted = false;
			unlisten?.();
		};
	});
</script>

<div class="skin-cape-manager" class:compact>
	<div class="section-header">
		<h4 class="section-title">{t("userMenu.skinCape.title")}</h4>
		<button
			type="button"
			class="icon-btn"
			onclick={discardChanges}
			disabled={processing}
			aria-label={t("userMenu.skinCape.discardChanges")}
			title={t("userMenu.skinCape.discardChanges")}
		>
			<Icon name="ui:refresh" size={14} />
		</button>
	</div>

	{#if !uuid}
		<p class="hint">{t("userMenu.accountSetup.offlineSkinHint")}</p>
	{/if}

	<div class="preview-card">
		<div class="model-controls">
			<div class="model-selector">
				<button
					type="button"
					class="model-btn"
					class:active={currentModel === "classic"}
					onclick={() => handleModelChange("classic")}
					disabled={processing || classicLocked}
					title={classicLocked
						? t("userMenu.skinCape.classicLocked")
						: undefined}
				>
					{t("userMenu.skinCape.classic")}
				</button>
				<button
					type="button"
					class="model-btn"
					class:active={currentModel === "slim"}
					onclick={() => handleModelChange("slim")}
					disabled={processing}
				>
					{t("userMenu.skinCape.slim")}
				</button>
			</div>
		</div>

		<SkinPreview
			skinUrl={previewSkinUrl}
			capeUrl={previewCapeUrl}
			model={currentModel === "slim" ? "slim" : "default"}
			variant={previewSkinUrl
				? currentModel === "slim"
					? "SLIM"
					: "CLASSIC"
				: undefined}
			{draggingPng}
			{dropTargetActive}
			onDragEnter={(e) => {
				e.preventDefault();
				dropTargetActive = true;
			}}
			onDragLeave={(e) => {
				e.preventDefault();
				dropTargetActive = false;
			}}
			onDragOver={(e) => e.preventDefault()}
			onDrop={(e) => e.preventDefault()}
		/>

		<div class="preview-actions">
			{#if hasPending}
				<div
					class="save-actions-float"
					in:fly={{ y: 10, duration: 200 }}
				>
					<button
						type="button"
						class="btn-secondary save-btn"
						onclick={discardChanges}
						disabled={processing}
					>
						<Icon name="ui:close" size={16} />
						<span>{t("userMenu.skinCape.discardChanges")}</span>
					</button>
					<button
						type="button"
						class="btn-primary save-btn save-primary"
						onclick={() => void handleSaveChanges()}
						disabled={processing}
					>
						{#if processing}
							<span class="spinner"></span>
						{:else}
							<Icon name="ui:check" size={16} />
						{/if}
						<span>{t("userMenu.accountSetup.offlineSkinSave")}</span
						>
					</button>
				</div>
			{/if}

			<div class="preview-ctas">
				<button
					type="button"
					class="upload-cta"
					class:drop-active={draggingPng && dropTargetActive}
					onclick={() => void handleFileUpload()}
					disabled={processing}
					title={t("userMenu.skinCape.uploadHint")}
				>
					<Icon name="ui:upload" size={17} />
					<span>
						{draggingPng && dropTargetActive
							? t("userMenu.skinCape.dropSkinHere")
							: t("userMenu.skinCape.uploadSkin")}
					</span>
				</button>
				{#if uuid}
					<button
						type="button"
						class="upload-cta catalog-cta"
						onpointerenter={preloadCatalog}
						onfocus={preloadCatalog}
						onclick={() => (catalogOpen = true)}
						disabled={processing}
						title={t("userMenu.skinCape.catalog.open")}
					>
						<Icon name="ui:search" size={15} />
						<span>{t("userMenu.skinCape.catalog.open")}</span>
					</button>
				{/if}
			</div>
		</div>
	</div>

	{#if classicLocked || (pendingSkin && detectedModel)}
		<div class="model-notice" class:locked={classicLocked} role="note">
			<Icon
				name={classicLocked ? "ui:lock" : "ui:check-circle"}
				size={14}
				color={classicLocked ? "var(--accent)" : "var(--text-muted)"}
			/>
			<span>
				{classicLocked
					? t("userMenu.skinCape.modelLockedSlim")
					: t("userMenu.skinCape.modelDetected")}
			</span>
		</div>
	{/if}

	<div
		class="cape-strip"
		role="radiogroup"
		aria-label={t("userMenu.skinCape.capes")}
	>
		<span class="strip-label">{t("userMenu.skinCape.capes")}</span>
		<div class="strip-scroll">
			{#if effectiveCapePath}
				<button
					type="button"
					class="cape-btn"
					class:selected={true}
					class:active={!!capePath && !capeDraft}
					onclick={() => (capeDraft = null)}
					disabled={processing}
					aria-label={t("userMenu.skinCape.cape")}
					title={t("userMenu.skinCape.cape")}
				>
					<div class="cape-thumb">
						{#if previewCapeUrl}
							<img src={previewCapeUrl} alt="" />
						{/if}
					</div>
				</button>
			{/if}

			<button
				type="button"
				class="cape-btn unequip-btn"
				class:selected={!effectiveCapePath}
				class:active={!capePath && !capeDraft}
				onclick={() => (capeDraft = { path: null, previewUrl: null })}
				disabled={processing}
				aria-label={t("userMenu.skinCape.unequip")}
				title={t("userMenu.skinCape.unequip")}
			>
				<span class="unequip-label">{t("userMenu.skinCape.none")}</span>
			</button>

			<button
				type="button"
				class="cape-btn add-btn"
				onclick={() => void handleCapePick()}
				disabled={processing}
				aria-label={t("userMenu.skinCape.uploadSkin")}
				title={t("userMenu.skinCape.uploadSkin")}
			>
				<Icon name="ui:upload" size={18} />
			</button>
		</div>
	</div>

	{#if uuid}
		<SkinCloset
			{uuid}
			activeSkinId={null}
			{processing}
			refreshTrigger={closetRefresh}
			offline
			onEquipped={(entry) => {
				onChange?.(
					entry.local_path,
					entry.variant.toLowerCase() === "slim" ? "slim" : "classic",
					capePath ?? null,
				);
				bumpAvatarVersion(uuid);
				discardChanges();
			}}
		/>
		{#if SkinCatalogModal}
			<SkinCatalogModal
				bind:open={catalogOpen}
				onPick={handleCatalogPick}
			/>
		{/if}
	{/if}
</div>

<style>
	.skin-cape-manager {
		display: flex;
		flex-direction: column;
		gap: 12px;
		width: 100%;
		min-height: 0;
		flex: 1;
	}

	.section-header {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		padding-bottom: 8px;
		border-bottom: 1px solid var(--border);
	}

	.section-title {
		margin: 0;
		font-size: 0.75rem;
		font-weight: 700;
		color: var(--text-primary);
		text-transform: uppercase;
		letter-spacing: 0.6px;
	}

	.icon-btn {
		background: transparent;
		border: 1px solid var(--border);
		color: var(--text-secondary);
		border-radius: var(--border-radius-sm);
		width: 24px;
		height: 24px;
		display: flex;
		align-items: center;
		justify-content: center;
		cursor: pointer;
		transition:
			background 0.15s ease,
			color 0.15s ease;
	}

	.icon-btn:hover:not(:disabled) {
		background: var(--surface-selected);
		color: var(--text-primary);
	}

	.icon-btn:disabled {
		opacity: 0.5;
		cursor: not-allowed;
	}

	.hint {
		margin: 0;
		font-size: 0.8rem;
		color: var(--text-muted);
	}

	.preview-card {
		flex: 1;
		min-height: 0;
		background: var(--bg-card);
		border: 1px solid var(--border);
		border-radius: var(--border-radius);
		overflow: hidden;
		position: relative;
		display: flex;
		flex-direction: column;
	}

	.preview-card :global(.preview-zone) {
		flex: 1;
		min-height: auto;
		border: none;
		border-radius: 0;
		height: 100%;
	}

	.compact .preview-card {
		flex: none;
		height: 260px;
	}

	.model-controls {
		position: absolute;
		top: 12px;
		right: 12px;
		z-index: 5;
	}

	.model-selector {
		display: inline-flex;
		gap: 4px;
		background: rgba(var(--bg-card-rgb, 0, 0, 0), 0.6);
		backdrop-filter: blur(4px);
		border-radius: var(--border-radius-sm);
		padding: 3px;
		border: var(--border-width) solid var(--border);
	}

	.model-btn {
		background: transparent;
		border: 1px solid transparent;
		color: var(--text-secondary);
		padding: 4px 10px;
		border-radius: var(--border-radius-sm);
		font-family: inherit;
		font-size: 0.65rem;
		font-weight: 700;
		text-transform: uppercase;
		letter-spacing: 0.4px;
		cursor: pointer;
		transition:
			background 0.15s ease,
			border-color 0.15s ease,
			color 0.15s ease;
	}

	.model-btn:hover:not(:disabled, .active) {
		background: var(--surface-hover);
		color: var(--text-primary);
	}

	.model-btn.active {
		background: rgba(var(--accent-rgb), 0.15);
		border-color: var(--accent);
		color: var(--accent);
	}

	.model-btn:disabled {
		opacity: 0.5;
		cursor: not-allowed;
	}

	.preview-actions {
		position: absolute;
		left: 12px;
		right: 12px;
		bottom: 12px;
		z-index: 5;
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		/* El overlay es un hermano de la zona de drop; solo los botones capturan eventos. */
		pointer-events: none;
	}

	.preview-actions > * {
		pointer-events: auto;
	}

	.preview-ctas {
		order: 1;
		display: flex;
		gap: 6px;
		min-width: 0;
	}

	.upload-cta {
		min-width: 0;
		display: inline-flex;
		align-items: center;
		gap: 8px;
		padding: 11px 18px;
		border-radius: var(--border-radius-sm);
		font-family: inherit;
		font-size: 0.8rem;
		font-weight: 700;
		cursor: pointer;
		background: var(--accent);
		border: 1px solid var(--accent);
		color: var(--accent-text);
		box-shadow: 0 4px 14px rgba(0, 0, 0, 0.35);
		transition:
			background 0.15s ease,
			border-color 0.15s ease,
			color 0.15s ease,
			transform 0.1s ease;
	}

	.upload-cta:active:not(:disabled) {
		transform: scale(0.97);
	}

	.upload-cta span {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}

	.catalog-cta {
		flex-shrink: 0;
		background: rgba(var(--bg-card-rgb, 0, 0, 0), 0.72);
		backdrop-filter: blur(4px);
		border: 1px solid var(--border);
		color: var(--text-primary);
		font-weight: 600;
		box-shadow: none;
	}

	.upload-cta:hover:not(:disabled) {
		background: var(--accent-hover);
		border-color: var(--accent-hover);
		color: var(--accent-text);
	}

	.catalog-cta:hover:not(:disabled) {
		background: var(--surface-hover);
		border-color: var(--accent);
		color: var(--accent);
	}

	.upload-cta.drop-active {
		background: var(--accent-hover);
		border-color: var(--accent-hover);
		color: var(--accent-text);
		transform: scale(1.04);
	}

	.upload-cta:disabled {
		opacity: 0.5;
		cursor: not-allowed;
	}

	.save-actions-float {
		order: 2;
		margin-left: auto;
		flex-shrink: 0;
		display: flex;
		align-items: center;
		gap: 6px;
	}

	.save-btn {
		display: inline-flex;
		align-items: center;
		gap: 7px;
		padding: 11px 18px;
		font-size: 0.8rem;
		font-weight: 700;
		border-radius: var(--border-radius-sm);
		box-shadow: 0 4px 14px rgba(0, 0, 0, 0.35);
		transition:
			background 0.15s ease,
			border-color 0.15s ease,
			color 0.15s ease,
			transform 0.1s ease;
	}

	.save-btn:active:not(:disabled) {
		transform: scale(0.97);
	}

	.save-btn:disabled {
		opacity: 0.6;
		cursor: not-allowed;
	}

	.save-primary {
		background: var(--accent);
		border: 1px solid var(--accent);
		color: var(--accent-text);
	}

	.save-primary:hover:not(:disabled) {
		background: var(--accent-hover);
		border-color: var(--accent-hover);
	}

	.save-actions-float .spinner {
		width: 14px;
		height: 14px;
		border: 2px solid var(--border);
		border-top-color: var(--accent);
		border-radius: 50%;
		animation: spin 0.8s linear infinite;
	}

	.model-notice {
		display: flex;
		align-items: flex-start;
		gap: 8px;
		padding: 8px 10px;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--bg-card);
		color: var(--text-secondary);
		font-size: 0.72rem;
		line-height: 1.4;
	}

	.model-notice span {
		min-width: 0;
	}

	.model-notice.locked {
		border-color: rgba(var(--accent-rgb), 0.35);
		background: rgba(var(--accent-rgb), 0.08);
		color: var(--text-primary);
	}

	.cape-strip {
		display: flex;
		align-items: center;
		gap: 12px;
		width: 100%;
	}

	.strip-label {
		font-size: 0.7rem;
		font-weight: 700;
		color: var(--text-secondary);
		text-transform: uppercase;
		letter-spacing: 0.5px;
		white-space: nowrap;
		flex-shrink: 0;
	}

	.strip-scroll {
		display: flex;
		align-items: center;
		gap: 10px;
		overflow-x: auto;
		overflow-y: hidden;
		scrollbar-width: thin;
		padding-bottom: 4px;
	}

	.cape-btn {
		position: relative;
		flex-shrink: 0;
		width: 56px;
		height: 86px;
		padding: 3px;
		background: var(--bg-input);
		border: 2px solid var(--border);
		border-radius: var(--border-radius);
		cursor: pointer;
		transition:
			border-color 0.15s ease,
			background 0.15s ease,
			transform 0.1s ease;
		overflow: hidden;
	}

	.cape-btn:hover:not(:disabled, .selected) {
		background: var(--surface-hover);
	}

	.cape-btn.selected {
		border-color: var(--accent);
		background: rgba(var(--accent-rgb), 0.1);
		box-shadow: 0 0 0 2px rgba(var(--accent-rgb), 0.2);
	}

	.cape-btn.active::after {
		content: "";
		position: absolute;
		top: 5px;
		left: 5px;
		width: 7px;
		height: 7px;
		background: var(--accent);
		border-radius: 50%;
		box-shadow: 0 0 0 2px var(--bg-input);
	}

	.cape-btn:disabled {
		opacity: 0.5;
		cursor: not-allowed;
	}

	.cape-btn:active:not(:disabled) {
		transform: scale(0.96);
	}

	.cape-thumb {
		width: 100%;
		height: 100%;
		position: relative;
		overflow: hidden;
		background: var(--bg-card);
		border-radius: var(--border-radius-sm);
	}

	.cape-thumb img {
		position: absolute;
		left: -5px;
		top: -5px;
		width: 320px;
		height: 160px;
		max-width: none;
		image-rendering: pixelated;
	}

	.unequip-btn {
		display: flex;
		align-items: center;
		justify-content: center;
	}

	.unequip-label {
		font-size: 0.65rem;
		font-weight: 700;
		color: var(--text-secondary);
		text-transform: uppercase;
		letter-spacing: 0.5px;
	}

	.add-btn {
		display: flex;
		align-items: center;
		justify-content: center;
		color: var(--text-secondary);
	}

	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}

	@media (max-width: 520px) {
		.preview-card :global(.preview-zone) {
			min-height: 260px;
			height: 260px;
		}

		.model-controls {
			top: 8px;
			right: 8px;
		}

		.preview-actions {
			left: 8px;
			right: 8px;
			bottom: 8px;
		}
	}
</style>
