<script lang="ts">
	import { untrack } from "svelte";
	import {
		open as openDialog,
		save as saveDialog,
	} from "@tauri-apps/plugin-dialog";
	import ModalBase from "#lib/components/layout/ModalBase.svelte";
	import Icon from "#lib/icons/Icon.svelte";
	import { t } from "#lib/i18n/index.js";
	import { showSuccess } from "#lib/state/state.svelte.js";
	import type { InstanceDto } from "#lib/types/types.js";
	import {
		exportContainerLegacyZip,
		importContainerTransfer,
		previewContainerTransfer,
		type TransferFormat,
		type TransferPreview,
	} from "#lib/api/containerTransfer.js";

	let {
		open = $bindable(false),
		mode = $bindable<"import" | "export">("import"),
		instance,
		onchanged,
		onexportmrpack,
	}: {
		open: boolean;
		mode: "import" | "export";
		instance: InstanceDto;
		onchanged?: () => void;
		onexportmrpack?: () => void;
	} = $props();

	// Import
	let filePath = $state("");
	let preview = $state<TransferPreview | null>(null);
	let analyzing = $state(false);
	let importing = $state(false);
	let confirmReplace = $state(false);
	let importWarnings = $state<string[]>([]);

	// Export
	let exportFormat = $state<"legacy" | "mrpack">("legacy");
	let exporting = $state(false);

	let error = $state("");
	const busy = $derived(analyzing || importing || exporting);
	const importDone = $derived(importWarnings.length > 0);

	let wasOpen = false;
	$effect(() => {
		if (open && !wasOpen) {
			wasOpen = true;
			untrack(() => {
				filePath = "";
				preview = null;
				analyzing = false;
				importing = false;
				confirmReplace = false;
				importWarnings = [];
				exportFormat = "legacy";
				exporting = false;
				error = "";
			});
		}
		if (!open) wasOpen = false;
	});

	function formatLabel(format: TransferFormat): string {
		if (format === "legacy") return t("containerTransfer.formatLegacy");
		if (format === "mrpack") return t("containerTransfer.formatMrpack");
		return t("containerTransfer.formatCurseforge");
	}

	async function selectFile() {
		if (busy) return;
		try {
			const selected = await openDialog({
				multiple: false,
				filters: [
					{
						name: t("containerTransfer.fileFilter"),
						extensions: ["zip", "mrpack"],
					},
				],
			});
			if (typeof selected !== "string") return;
			filePath = selected;
			preview = null;
			confirmReplace = false;
			importWarnings = [];
			error = "";
			analyzing = true;
			try {
				preview = await previewContainerTransfer(
					instance.uuid,
					selected,
				);
			} catch (e) {
				error = String(e);
			} finally {
				analyzing = false;
			}
		} catch (e) {
			error = String(e);
		}
	}

	function changeFile() {
		if (busy) return;
		filePath = "";
		preview = null;
		confirmReplace = false;
		importWarnings = [];
		error = "";
	}

	async function doImport() {
		if (busy || !preview || !filePath) return;
		importing = true;
		error = "";
		try {
			const result = await importContainerTransfer(
				instance.uuid,
				filePath,
			);
			showSuccess(
				t("containerTransfer.importSuccessTitle"),
				t("containerTransfer.importSuccessMessage", {
					count: result.adopted,
				}),
			);
			if (result.warnings.length > 0) {
				importWarnings = result.warnings;
			} else {
				open = false;
				onchanged?.();
			}
		} catch (e) {
			error = String(e);
		} finally {
			importing = false;
		}
	}

	function closeWithRefresh() {
		open = false;
		onchanged?.();
	}

	async function doExportLegacy() {
		if (busy) return;
		const filename =
			Array.from(instance.name.trim(), (char) =>
				char.charCodeAt(0) < 32 ? "_" : char,
			)
				.join("")
				.replace(/[<>:"/\\|?*]/g, "_")
				.replace(/[. ]+$/, "") || "contenedor";
		const dest = await saveDialog({
			defaultPath: `${filename}.zip`,
			filters: [
				{
					name: t("containerTransfer.formatLegacy"),
					extensions: ["zip"],
				},
			],
		});
		if (!dest || typeof dest !== "string") return;
		exporting = true;
		error = "";
		try {
			const path = await exportContainerLegacyZip(instance.uuid, dest);
			showSuccess(
				t("notifications.exportTitle"),
				t("notifications.exportSuccess", { path }),
			);
			open = false;
		} catch (e) {
			error = String(e);
		} finally {
			exporting = false;
		}
	}

	function doExportMrpack() {
		if (busy) return;
		open = false;
		onexportmrpack?.();
	}
</script>

<ModalBase
	bind:open
	title={mode === "import"
		? t("containerTransfer.importTitle")
		: t("containerTransfer.exportTitle")}
	width="560px"
	closeDisabled={busy}
>
	{#if error}
		<div class="step-error" role="alert">{error}</div>
	{/if}

	{#if mode === "import"}
		{#if importDone}
			<p class="hint">{t("containerTransfer.importWarningsTitle")}</p>
			<ul class="warnings">
				{#each importWarnings as warning (warning)}
					<li>{warning}</li>
				{/each}
			</ul>
		{:else if !preview}
			<p class="hint">{t("containerTransfer.importHint")}</p>
			<button
				type="button"
				class="btn-secondary select-btn"
				disabled={busy}
				onclick={() => void selectFile()}
			>
				<Icon name="ui:download" size={14} />
				{analyzing
					? t("containerTransfer.analyzing")
					: t("containerTransfer.selectFile")}
			</button>
			{#if filePath}<p class="hint path" title={filePath}>
					{filePath}
				</p>{/if}
		{:else}
			<div class="summary">
				<div class="field">
					<span>{t("containerTransfer.format")}</span>
					<span class="readonly">{formatLabel(preview.format)}</span>
				</div>
				<div class="field">
					<span>{t("containerTransfer.packName")}</span>
					<span class="readonly">{preview.name}</span>
				</div>
				{#if preview.version}
					<div class="field">
						<span>{t("containerTransfer.packVersion")}</span>
						<span class="readonly">{preview.version}</span>
					</div>
				{/if}
				{#if preview.mcVersion || preview.loader}
					<div class="field">
						<span>{t("containerTransfer.packGameVersion")}</span>
						<span class="readonly">
							{[
								preview.mcVersion
									? `Minecraft ${preview.mcVersion}`
									: "",
								preview.loader ?? "",
							]
								.filter(Boolean)
								.join(" · ")}
						</span>
					</div>
				{/if}
				<div class="field">
					<span>{t("containerTransfer.containerVersion")}</span>
					<span class="readonly">{preview.containerVersion}</span>
				</div>
			</div>

			{#if preview.mismatch}
				<p class="warn-box">{t("containerTransfer.mismatchWarning")}</p>
			{/if}

			{#if preview.hasExisting}
				<div class="danger-box">
					<p class="danger-title">
						{t("containerTransfer.replaceTitle")}
					</p>
					<p>
						{t("containerTransfer.replaceText", {
							count: preview.existingFiles,
						})}
					</p>
					<label class="confirm-label">
						<input
							type="checkbox"
							bind:checked={confirmReplace}
							disabled={busy}
						/>
						{t("containerTransfer.replaceConfirm")}
					</label>
				</div>
			{/if}

			<p class="hint">{t("containerTransfer.importKeepHint")}</p>
			<button
				type="button"
				class="btn-secondary select-btn"
				disabled={busy}
				onclick={changeFile}
			>
				{t("containerTransfer.changeFile")}
			</button>
		{/if}
	{:else}
		<p class="hint">{t("containerTransfer.exportHint")}</p>
		<div
			class="formats"
			role="radiogroup"
			aria-label={t("containerTransfer.format")}
		>
			<label class="row" class:selected={exportFormat === "legacy"}>
				<input
					type="radio"
					name="transfer-export-format"
					checked={exportFormat === "legacy"}
					disabled={busy}
					aria-label={t("containerTransfer.formatLegacy")}
					onchange={() => (exportFormat = "legacy")}
				/>
				<span class="row-text">
					<span class="row-name"
						>{t("containerTransfer.formatLegacy")}</span
					>
					<span class="row-desc"
						>{t("containerTransfer.formatLegacyDesc")}</span
					>
				</span>
			</label>
			<label class="row" class:selected={exportFormat === "mrpack"}>
				<input
					type="radio"
					name="transfer-export-format"
					checked={exportFormat === "mrpack"}
					disabled={busy}
					aria-label={t("containerTransfer.formatMrpack")}
					onchange={() => (exportFormat = "mrpack")}
				/>
				<span class="row-text">
					<span class="row-name"
						>{t("containerTransfer.formatMrpack")}</span
					>
					<span class="row-desc"
						>{t("containerTransfer.formatMrpackDesc")}</span
					>
				</span>
			</label>
		</div>
	{/if}

	{#snippet footer()}
		<button
			type="button"
			disabled={busy}
			onclick={() => (importDone ? closeWithRefresh() : (open = false))}
		>
			{t("common.cancel")}
		</button>
		{#if mode === "import"}
			{#if !importDone}
				<button
					type="button"
					class={preview?.hasExisting ? "danger" : "primary"}
					disabled={busy ||
						!preview ||
						(preview.hasExisting && !confirmReplace)}
					onclick={() => void doImport()}
				>
					{importing
						? t("containerTransfer.importing")
						: preview?.hasExisting
							? t("containerTransfer.importReplace")
							: t("containerTransfer.importConfirm")}
				</button>
			{/if}
		{:else if exportFormat === "legacy"}
			<button
				type="button"
				class="primary"
				disabled={busy}
				onclick={() => void doExportLegacy()}
			>
				{exporting
					? t("containerTransfer.exporting")
					: t("containerTransfer.exportZip")}
			</button>
		{:else}
			<button
				type="button"
				class="primary"
				disabled={busy}
				onclick={doExportMrpack}
			>
				{t("containerTransfer.exportContinue")}
			</button>
		{/if}
	{/snippet}
</ModalBase>

<style>
	button,
	input {
		font: inherit;
		font-size: 0.82rem;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		color: var(--text-primary);
		background: var(--bg-card);
		padding: 9px 12px;
	}
	button {
		cursor: pointer;
	}
	button:hover:not(:disabled) {
		background: var(--bg-item-active);
		border-color: var(--accent-primary);
	}
	button:disabled {
		opacity: 0.45;
		cursor: not-allowed;
	}
	button.primary {
		background: var(--accent-primary);
		border-color: var(--accent-primary);
		color: var(--text-on-accent, #fff);
		font-weight: 600;
	}
	button.danger {
		background: var(--color-error, #c0392b);
		border-color: var(--color-error, #c0392b);
		color: #fff;
		font-weight: 600;
	}
	.hint {
		margin: 0 0 12px;
		font-size: 0.82rem;
		color: var(--text-secondary);
		line-height: 1.45;
	}
	.hint.path {
		margin-top: 8px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.select-btn {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.step-error {
		margin-bottom: 12px;
		color: var(--color-error);
		font-size: 0.8rem;
		background: rgba(var(--color-error-rgb), 0.1);
		border: 1px solid rgba(var(--color-error-rgb), 0.2);
		border-radius: 6px;
		padding: 10px;
		text-align: center;
		font-weight: 500;
		overflow-wrap: anywhere;
	}
	.summary {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin-bottom: 12px;
	}
	.field {
		display: flex;
		align-items: baseline;
		justify-content: space-between;
		gap: 12px;
		font-size: 0.82rem;
		color: var(--text-secondary);
	}
	.readonly {
		color: var(--text-primary);
		text-align: right;
		overflow-wrap: anywhere;
	}
	.warn-box,
	.danger-box {
		border-radius: var(--border-radius-sm);
		padding: 10px 12px;
		font-size: 0.82rem;
		line-height: 1.45;
		margin: 0 0 12px;
	}
	.warn-box {
		background: rgba(var(--color-warning-rgb, 230, 160, 40), 0.12);
		border: 1px solid rgba(var(--color-warning-rgb, 230, 160, 40), 0.35);
		color: var(--text-primary);
	}
	.danger-box {
		background: rgba(var(--color-error-rgb), 0.1);
		border: 1px solid rgba(var(--color-error-rgb), 0.35);
		color: var(--text-primary);
	}
	.danger-box p {
		margin: 0 0 8px;
	}
	.danger-title {
		font-weight: 700;
		color: var(--color-error);
	}
	.confirm-label {
		display: flex;
		align-items: flex-start;
		gap: 8px;
		cursor: pointer;
		font-weight: 600;
	}
	.confirm-label input {
		width: 16px;
		height: 16px;
		margin: 1px 0 0;
		padding: 0;
		accent-color: var(--accent-primary);
		flex: none;
	}
	.warnings {
		margin: 0 0 4px;
		padding-left: 18px;
		font-size: 0.8rem;
		color: var(--text-secondary);
		line-height: 1.5;
		overflow-wrap: anywhere;
	}
	.formats {
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 10px 12px;
		cursor: pointer;
		font-size: 0.82rem;
		color: var(--text-primary);
		position: relative;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		transition: background-color 0.12s ease;
	}
	.row:focus-within:has(input:focus-visible) {
		box-shadow: inset 0 0 0 1px var(--accent-primary);
	}
	.row:hover {
		background: var(--bg-item-active);
	}
	.row.selected {
		background: var(--bg-item-active);
		box-shadow: inset 0 0 0 1px var(--accent-primary);
	}
	.row.selected .row-name {
		font-weight: 600;
	}
	/* Sin circulo visible: la seleccion se marca en la fila. */
	.row input[type="radio"] {
		position: absolute;
		opacity: 0;
		width: 16px;
		height: 16px;
		margin: 0;
		padding: 0;
		cursor: pointer;
	}
	.row-text {
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 0;
	}
	.row-desc {
		font-size: 0.75rem;
		color: var(--text-secondary);
		line-height: 1.4;
	}
</style>
