<script lang="ts">
	import { onAppEvent } from "#lib/api/launcherService.js";
	import ModalBase from "#lib/components/layout/ModalBase.svelte";
	import { t } from "#lib/i18n/index.js";

	let { instanceId }: { instanceId: string } = $props();

	let warnings = $state<string[]>([]);
	let open = $state(false);

	// Informativo: avisa sin bloquear el arranque ya en curso.
	$effect(() => {
		const id = instanceId;
		return onAppEvent("ContentWarnings", (payload) => {
			const data = payload.data as { id?: string; warnings?: string[] };
			if (data?.id !== id || !data.warnings?.length) return;
			warnings = data.warnings;
			open = true;
		});
	});
</script>

<ModalBase bind:open title={t("containerContent.warnings.title")} width="480px">
	<ul class="warnings-list">
		{#each warnings as warning (warning)}
			<li>{warning}</li>
		{/each}
	</ul>
	{#snippet footer()}
		<button
			type="button"
			class="warnings-close"
			onclick={() => (open = false)}
		>
			{t("common.close")}
		</button>
	{/snippet}
</ModalBase>

<style>
	.warnings-list {
		margin: 0;
		padding-left: 18px;
		display: flex;
		flex-direction: column;
		gap: 8px;
		color: var(--text-secondary);
		font-size: 0.85rem;
		overflow-wrap: anywhere;
	}
	.warnings-close {
		font: inherit;
		font-size: 0.82rem;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		color: var(--text-primary);
		background: var(--bg-card);
		padding: 9px 14px;
		cursor: pointer;
	}
	.warnings-close:hover {
		background: var(--bg-item-active);
		border-color: var(--accent-primary);
	}
</style>
