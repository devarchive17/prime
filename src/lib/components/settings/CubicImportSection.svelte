<script lang="ts">
	import { onDestroy } from "svelte";
	import { open } from "@tauri-apps/plugin-dialog";
	import {
		detectCubicData,
		type CubicDetection,
		type CubicSelection,
	} from "#lib/api/cubicImport.js";
	import { t } from "#lib/i18n/index.js";
	import Icon from "#lib/icons/Icon.svelte";
	import {
		completeSelection,
		createCubicImport,
		importErrorText,
	} from "#lib/state/cubicImport.svelte.js";
	import CubicImportStatus from "#lib/components/cubicImport/CubicImportStatus.svelte";

	let { onimported }: { onimported?: () => void } = $props();

	const job = createCubicImport();
	const kinds: (keyof CubicSelection)[] = [
		"instances",
		"settings",
		"accounts",
		"skins",
		"themes",
		"others",
	];
	let detection = $state.raw<CubicDetection | null>(null);
	let loading = $state(true);
	let error = $state("");
	let selection = $state(completeSelection());
	let trashOriginal = $state(false);
	let destroyed = false;

	const available = $derived<CubicSelection>({
		instances: !!detection?.instances.length,
		settings: !!detection?.settings,
		accounts: !!detection?.accounts.length,
		skins: !!detection?.skins,
		themes: !!detection?.themes.length,
		others: !!detection?.others,
	});
	const complete = $derived(
		kinds.every((kind) => selection[kind] || !available[kind]),
	);
	const chosen = $derived(
		kinds.some((kind) => selection[kind] && available[kind]),
	);

	function detail(kind: keyof CubicSelection, data: CubicDetection): string {
		switch (kind) {
			case "instances":
				return data.instances.join(", ");
			case "accounts":
				return data.accounts.join(", ");
			case "themes":
				return data.themes.join(", ");
			case "skins":
				return String(data.skins);
			default:
				return t("cubicImport.section.detected");
		}
	}

	async function detect(root: string | null) {
		loading = true;
		error = "";
		try {
			const found = await detectCubicData(root);
			if (destroyed) return;
			if (found || root === null) detection = found;
			else error = t("errors.CUBIC_IMPORT_NOT_FOUND");
		} catch (cause) {
			error = importErrorText(cause);
		} finally {
			loading = false;
		}
	}

	async function pick() {
		const path = await open({
			directory: true,
			multiple: false,
			title: t("cubicImport.section.pickTitle"),
		});
		if (typeof path !== "string" || destroyed) return;
		job.reset();
		await detect(path);
	}

	async function start() {
		if (!detection) return;
		const root = detection.root;
		// What does not exist counts as selected: there is nothing to leave out.
		const wanted = Object.fromEntries(
			kinds.map((kind) => [kind, selection[kind] || !available[kind]]),
		) as unknown as CubicSelection;
		const started = await job.run(
			detection,
			wanted,
			trashOriginal && complete,
		);
		if (!started || destroyed) return;
		onimported?.();
		await detect(job.report?.trash?.moved ? null : root);
	}

	onDestroy(() => {
		destroyed = true;
	});

	void detect(null);
</script>

<div class="cubic-import" aria-busy={loading || job.running}>
	<p class="hint">{t("cubicImport.section.description")}</p>

	{#if detection}
		<code class="path" title={detection.root}>{detection.root}</code>
		<div class="kinds">
			{#each kinds as kind (kind)}
				<div class="qm-field-checkbox">
					<input
						type="checkbox"
						id={`cubic-import-${kind}`}
						checked={selection[kind] && available[kind]}
						disabled={!available[kind] || job.running}
						onchange={(e) =>
							(selection[kind] = e.currentTarget.checked)}
					/>
					<label for={`cubic-import-${kind}`}>
						{t(`cubicImport.kinds.${kind}`)}
						<small>
							{available[kind]
								? detail(kind, detection)
								: t("cubicImport.section.none")}
						</small>
					</label>
				</div>
			{/each}
		</div>
		<div class="qm-field-checkbox">
			<input
				type="checkbox"
				id="cubic-import-trash"
				checked={trashOriginal && complete}
				disabled={!complete || job.running}
				onchange={(e) => (trashOriginal = e.currentTarget.checked)}
			/>
			<label for="cubic-import-trash">
				{t("cubicImport.section.trash")}
				<small>{t("cubicImport.section.trashHint")}</small>
			</label>
		</div>
		<p class="hint">{t("cubicImport.downloads")}</p>
	{:else if !loading && !error}
		<p class="hint">{t("cubicImport.section.notFound")}</p>
	{/if}

	{#if error}
		<p class="error" role="alert">
			<Icon name="ui:error" size={15} />
			<span>{error}</span>
		</p>
	{/if}

	<CubicImportStatus {job} />

	<div class="actions">
		{#if job.running}
			<button
				type="button"
				class="btn"
				disabled={job.cancelling}
				onclick={job.cancel}
			>
				{job.cancelling
					? t("cubicImport.cancelling")
					: t("common.cancel")}
			</button>
		{:else}
			{#if detection}
				<button
					type="button"
					class="btn primary"
					disabled={loading || !chosen}
					onclick={start}
				>
					{t("cubicImport.section.import")}
				</button>
			{/if}
			<button type="button" class="btn" disabled={loading} onclick={pick}>
				<Icon name="instance:folder" size={15} />
				{t("cubicImport.section.pick")}
			</button>
		{/if}
	</div>
</div>

<style>
	.cubic-import {
		display: flex;
		flex-direction: column;
		gap: calc(11px * var(--cubic-interface-gap-factor, 1));
		min-width: 0;
	}

	.hint {
		margin: 0;
		color: var(--text-muted);
		font-size: 0.75rem;
		line-height: 1.45;
	}

	.path {
		overflow: hidden;
		color: var(--text-secondary);
		font-size: 0.72rem;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.kinds {
		display: flex;
		flex-direction: column;
		gap: 2px;
	}

	label {
		min-width: 0;
		overflow-wrap: anywhere;
	}

	small {
		display: block;
		color: var(--text-muted);
		font-size: 0.68rem;
	}

	.error {
		display: flex;
		gap: 7px;
		margin: 0;
		color: var(--color-error);
		font-size: 0.75rem;
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}

	.btn {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 7px;
		padding: 7px 12px;
		border: 1px solid var(--border-color);
		border-radius: var(--border-radius-sm);
		background: transparent;
		color: var(--text-primary);
		font: inherit;
		font-size: 0.75rem;
		font-weight: 600;
		cursor: pointer;
	}

	.btn:hover:not(:disabled) {
		border-color: var(--text-muted);
		background: var(--surface-hover);
	}

	.btn.primary {
		border-color: rgba(var(--accent-rgb), 0.3);
		color: var(--accent);
	}

	.btn:disabled {
		opacity: var(--disabled-opacity, 0.5);
		cursor: not-allowed;
	}

	.btn:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
</style>
