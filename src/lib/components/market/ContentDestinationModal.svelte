<script lang="ts">
	import ModalBase from "#lib/components/layout/ModalBase.svelte";
	import { t } from "#lib/i18n/index.js";
	import type { ContentDestination } from "#lib/state/marketState.svelte.js";
	import type { InstanceDto } from "#lib/types/types.js";

	let {
		open = $bindable(false),
		instances,
		currentInstanceId,
		onchoose,
		oncancel,
	}: {
		open: boolean;
		instances: InstanceDto[];
		currentInstanceId: string;
		onchoose: (
			destination: ContentDestination,
			remember: boolean,
			instanceId: string,
		) => void;
		oncancel: () => void;
	} = $props();

	let remember = $state(false);
	let expanded = $state(false);

	$effect(() => {
		if (open) {
			remember = false;
			expanded = false;
		}
	});

	function pickLocal(instanceId: string) {
		open = false;
		onchoose("local", remember, instanceId);
	}

	function pickGlobal() {
		open = false;
		onchoose("global", remember, currentInstanceId);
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
		<button
			type="button"
			class="option"
			aria-expanded={expanded}
			onclick={() => (expanded = !expanded)}
		>
			<span class="option-title"
				>{t("containerContent.destination.local")}</span
			>
			<span class="option-hint"
				>{t("containerContent.destination.localHint")}</span
			>
		</button>
		{#if expanded}
			<div
				class="instance-picker"
				role="group"
				aria-label={t("containerContent.destination.selectContainer")}
			>
				{#each instances as inst (inst.uuid)}
					<button
						type="button"
						class="instance-row"
						onclick={() => pickLocal(inst.uuid)}
					>
						<span class="instance-name" title={inst.name}
							>{inst.name}</span
						>
						{#if inst.uuid === currentInstanceId}
							<span class="current-badge"
								>{t(
									"containerContent.destination.current",
								)}</span
							>
						{/if}
					</button>
				{/each}
			</div>
		{/if}
		<button type="button" class="option" onclick={pickGlobal}>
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
	.cancel-btn:focus-visible,
	.instance-row:focus-visible {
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
	.instance-picker {
		display: flex;
		flex-direction: column;
		max-height: 220px;
		overflow-y: auto;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--bg-card);
	}
	.instance-row {
		display: flex;
		align-items: center;
		gap: 10px;
		padding: 10px 14px;
		font: inherit;
		font-size: 0.85rem;
		text-align: left;
		border: none;
		border-bottom: 1px solid var(--border);
		background: transparent;
		color: var(--text-primary);
		cursor: pointer;
	}
	.instance-row:last-child {
		border-bottom: none;
	}
	.instance-row:hover {
		background: var(--bg-item-active);
	}
	.instance-name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.current-badge {
		color: var(--text-secondary);
		border: 1px solid var(--border);
		padding: 2px 7px;
		border-radius: var(--border-radius-sm);
		font-size: 0.7rem;
		white-space: nowrap;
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
