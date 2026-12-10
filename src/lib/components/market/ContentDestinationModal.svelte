<script lang="ts">
	import ModalBase from "#lib/components/layout/ModalBase.svelte";
	import { t } from "#lib/i18n/index.js";
	import type { ContentDestination } from "#lib/state/marketState.svelte.js";

	let {
		open = $bindable(false),
		onchoose,
		oncancel,
	}: {
		open: boolean;
		onchoose: (destination: ContentDestination, remember: boolean) => void;
		oncancel: () => void;
	} = $props();

	let remember = $state(false);

	$effect(() => {
		if (open) remember = false;
	});

	function pick(destination: ContentDestination) {
		open = false;
		onchoose(destination, remember);
	}

	function cancel() {
		open = false;
		oncancel();
	}
</script>

<ModalBase
	bind:open
	onclose={cancel}
	title={t("containerContent.destination.title")}
	width="440px"
>
	<div class="options">
		<button type="button" class="option" onclick={() => pick("local")}>
			<span class="option-title"
				>{t("containerContent.destination.local")}</span
			>
			<span class="option-hint"
				>{t("containerContent.destination.localHint")}</span
			>
		</button>
		<button type="button" class="option" onclick={() => pick("global")}>
			<span class="option-title"
				>{t("containerContent.destination.global")}</span
			>
			<span class="option-hint"
				>{t("containerContent.destination.globalHint")}</span
			>
		</button>
	</div>
	<label class="remember">
		<input type="checkbox" bind:checked={remember} />
		{t("containerContent.destination.remember")}
	</label>

	{#snippet footer()}
		<button type="button" class="cancel-btn" onclick={cancel}>
			{t("common.cancel")}
		</button>
	{/snippet}
</ModalBase>

<style>
	.options {
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.option {
		display: flex;
		flex-direction: column;
		gap: 4px;
		align-items: flex-start;
		text-align: left;
		padding: 12px 14px;
		font: inherit;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--bg-card);
		color: var(--text-primary);
		cursor: pointer;
	}
	.option:hover {
		border-color: var(--accent-primary);
		background: var(--bg-item-active);
	}
	.option:focus-visible,
	.cancel-btn:focus-visible {
		outline: 2px solid var(--accent-primary);
		outline-offset: 2px;
	}
	.option-title {
		font-weight: var(--font-weight-bold);
		font-size: 0.9rem;
	}
	.option-hint {
		color: var(--text-secondary);
		font-size: 0.8rem;
	}
	.remember {
		display: flex;
		align-items: center;
		gap: 8px;
		font-size: 0.85rem;
		color: var(--text-primary);
		cursor: pointer;
	}
	.cancel-btn {
		font: inherit;
		font-size: 0.82rem;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		color: var(--text-primary);
		background: var(--bg-card);
		padding: 9px 12px;
		cursor: pointer;
	}
	.cancel-btn:hover {
		background: var(--bg-item-active);
		border-color: var(--accent-primary);
	}
</style>
