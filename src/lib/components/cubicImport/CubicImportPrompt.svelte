<script lang="ts">
	import type { CubicDetection } from "#lib/api/cubicImport.js";
	import ModalBase from "#lib/components/layout/ModalBase.svelte";
	import { t } from "#lib/i18n/index.js";
	import {
		completeSelection,
		createCubicImport,
	} from "#lib/state/cubicImport.svelte.js";
	import CubicImportStatus from "./CubicImportStatus.svelte";

	let {
		detection,
		onclose,
	}: { detection: CubicDetection; onclose: () => void } = $props();

	const job = createCubicImport();
	const finished = $derived(!!job.report || !!job.error);

	const start = (trashOriginal: boolean) =>
		void job.run(detection, completeSelection(), trashOriginal);
	const focus = (node: HTMLElement) => node.focus();
</script>

<ModalBase
	open={true}
	title={t("cubicImport.title")}
	width="520px"
	closeDisabled={job.running}
	{onclose}
>
	<div class="prompt">
		{#if job.running || finished}
			<CubicImportStatus {job} />
		{:else}
			<p class="question">{t("cubicImport.question")}</p>
			<p>
				{t("cubicImport.found", {
					instances: detection.instances.length,
					accounts: detection.accounts.length,
					skins: detection.skins,
					themes: detection.themes.length,
				})}
			</p>
			<p>{t("cubicImport.explanation")}</p>
			<p class="notice">{t("cubicImport.downloads")}</p>
		{/if}

		<div class="actions">
			{#if job.running}
				<button
					type="button"
					disabled={job.cancelling}
					onclick={job.cancel}
				>
					{job.cancelling
						? t("cubicImport.cancelling")
						: t("common.cancel")}
				</button>
			{:else if finished}
				<button type="button" class="primary" onclick={onclose}>
					{t("common.close")}
				</button>
			{:else}
				<button type="button" onclick={() => start(true)}>
					{t("cubicImport.moveAndTrash")}
				</button>
				<button
					type="button"
					class="primary"
					use:focus
					onclick={() => start(false)}
				>
					{t("cubicImport.copyOnly")}
				</button>
				<button type="button" onclick={onclose}>
					{t("cubicImport.later")}
				</button>
			{/if}
		</div>
	</div>
</ModalBase>

<style>
	.prompt {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}

	p {
		margin: 0;
		color: var(--text-secondary);
		font-size: 0.85rem;
		line-height: 1.5;
	}

	.question {
		color: var(--text-primary);
		font-size: 0.95rem;
		font-weight: 600;
	}

	.notice {
		color: var(--text-muted);
		font-size: 0.78rem;
	}

	.actions {
		display: flex;
		flex-direction: column;
		gap: 8px;
		margin-top: 4px;
	}

	button {
		padding: 10px 16px;
		border: 1px solid var(--border-color);
		border-radius: var(--border-radius-sm);
		background: var(--bg-input);
		color: var(--text-primary);
		font: inherit;
		font-size: 0.85rem;
		font-weight: 600;
		cursor: pointer;
		transition: opacity 0.15s;
	}

	button:hover:not(:disabled) {
		opacity: 0.85;
	}

	button:disabled {
		opacity: var(--disabled-opacity, 0.5);
		cursor: not-allowed;
	}

	button:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}

	.primary {
		border-color: var(--accent);
		background: var(--accent);
		color: var(--accent-text, #fff);
	}
</style>
