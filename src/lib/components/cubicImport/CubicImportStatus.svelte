<script lang="ts">
	import { t } from "#lib/i18n/index.js";
	import Icon from "#lib/icons/Icon.svelte";
	import {
		importErrorText,
		type CubicImport,
	} from "#lib/state/cubicImport.svelte.js";

	let { job }: { job: CubicImport } = $props();

	const progress = $derived(job.progress);
	const report = $derived(job.report);
	const percent = $derived(
		progress && progress.total > 0
			? Math.min(
					100,
					Math.round((progress.copied / progress.total) * 100),
				)
			: undefined,
	);
	const complete = $derived(
		!!report && !report.cancelled && report.issues.length === 0,
	);
</script>

{#if job.running}
	<div class="progress" role="status" aria-live="polite">
		<strong>
			{t(`cubicImport.phase.${progress?.phase ?? "checking"}`)}
			{#if progress?.phase === "copying" && percent !== undefined}
				· {percent}%
			{/if}
		</strong>
		<progress
			max="100"
			value={progress?.phase === "copying" ? percent : undefined}
			aria-label={t("cubicImport.phase.copying")}
		></progress>
		{#if progress?.item}
			<small title={progress.item}>{progress.item}</small>
		{/if}
	</div>
{:else if job.error}
	<p class="message error" role="alert">
		<Icon name="ui:error" size={15} class="cubic-import-icon" />
		<span>{job.error}</span>
	</p>
{:else if report}
	<div class="message" class:warning={!complete} role="status">
		<Icon
			name={complete ? "ui:check-circle" : "ui:error"}
			size={15}
			class="cubic-import-icon"
		/>
		<div class="body">
			<strong>
				{report.cancelled
					? t("cubicImport.result.cancelled")
					: complete
						? t("cubicImport.result.done")
						: t("cubicImport.result.partial")}
			</strong>
			<span>
				{t("cubicImport.result.summary", {
					instances: report.instances.length,
					accounts: report.accounts,
				})}
			</span>
			{#if report.unchanged > 0}
				<span>
					{t("cubicImport.result.unchanged", {
						count: report.unchanged,
					})}
				</span>
			{/if}
			{#if report.issues.length > 0}
				<ul>
					{#each report.issues as issue, index (index)}
						<li>{issue.item}: {importErrorText(issue.error)}</li>
					{/each}
				</ul>
			{/if}
			{#if report.archive}
				<span>
					{t("cubicImport.result.archive", { path: report.archive })}
				</span>
			{/if}
			{#if report.trash?.moved}
				<span>{t("cubicImport.result.trashed")}</span>
			{:else if report.trash}
				<span>
					{t("cubicImport.result.kept")}
					{t(`cubicImport.kept.${report.trash.reason}`, {
						detail: report.trash.detail ?? "",
					})}
				</span>
			{/if}
			{#if !report.cancelled}
				<span>{t("cubicImport.downloads")}</span>
			{/if}
		</div>
	</div>
{/if}

<style>
	.progress {
		display: flex;
		flex-direction: column;
		gap: 8px;
		min-width: 0;
		color: var(--text-primary);
		font-size: 0.8rem;
	}

	.progress small {
		overflow: hidden;
		color: var(--text-muted);
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	progress {
		width: 100%;
		height: 5px;
		overflow: hidden;
		border: none;
		border-radius: var(--border-radius-pill);
		background: var(--bg-input);
		accent-color: var(--accent);
	}

	progress::-webkit-progress-bar {
		background: var(--bg-input);
	}

	progress::-webkit-progress-value {
		border-radius: var(--border-radius-pill);
		background: var(--accent);
	}

	.message {
		display: flex;
		align-items: flex-start;
		gap: 7px;
		margin: 0;
		color: var(--text-secondary);
		font-size: 0.78rem;
		line-height: 1.45;
	}

	.message strong {
		color: var(--accent);
	}

	.message.warning strong {
		color: var(--color-warning);
	}

	.message.error {
		color: var(--color-error);
	}

	:global(.cubic-import-icon) {
		flex-shrink: 0;
		margin-top: 2px;
	}

	.body {
		display: flex;
		flex-direction: column;
		gap: 5px;
		min-width: 0;
		overflow-wrap: anywhere;
	}

	ul {
		max-height: 160px;
		margin: 0;
		padding-left: 16px;
		overflow-y: auto;
	}
</style>
