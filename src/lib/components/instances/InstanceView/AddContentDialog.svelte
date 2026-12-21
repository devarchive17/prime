<script lang="ts">
	import { SvelteSet } from "svelte/reactivity";
	import ModalBase from "#lib/components/layout/ModalBase.svelte";
	import VirtualList from "#lib/components/layout/VirtualList.svelte";
	import Lupa from "#lib/icons/Lupa.svelte";
	import { t } from "#lib/i18n/index.js";
	import { showError } from "#lib/state/state.svelte.js";
	import {
		addContainerContent,
		listAvailableContent,
		type AvailableContent,
		type ContainerContentEntry,
		type ContentKind,
		type ContentStorage,
	} from "#lib/api/containerContent.js";
	import Icon from "#lib/icons/Icon.svelte";
	import {
		CONTENT_KINDS,
		KIND_ICONS,
		filterAvailable,
		isAlreadyAdded,
		selectAvailableForContainer,
	} from "#lib/utils/contentList.js";

	let {
		open = $bindable(false),
		instanceId,
		contentStorage,
		entries,
		onadded,
		onviewinstalled,
	}: {
		open: boolean;
		instanceId: string;
		contentStorage: ContentStorage;
		entries: ContainerContentEntry[];
		onadded: () => void;
		onviewinstalled?: (kind: ContentKind) => void;
	} = $props();

	let available = $state<AvailableContent[]>([]);
	let loading = $state(false);
	let adding = $state(false);
	let search = $state("");
	let kind = $state<ContentKind>("mod");
	const selected = new SvelteSet<string>();

	const visible = $derived(
		selectAvailableForContainer(available, instanceId, contentStorage),
	);
	const filtered = $derived(filterAvailable(visible, kind, search));
	const selectedItems = $derived(
		visible.filter((i) => selected.has(`${i.kind}:${i.id}`)),
	);

	$effect(() => {
		if (!open) return;
		loading = true;
		selected.clear();
		search = "";
		void listAvailableContent()
			.then((items) => (available = items))
			.catch((e) => showError(t("errors.title"), String(e)))
			.finally(() => (loading = false));
	});

	function itemKey(item: AvailableContent) {
		return `${item.kind}:${item.id}`;
	}

	function toggle(item: AvailableContent, checked: boolean) {
		const key = itemKey(item);
		if (checked) selected.add(key);
		else selected.delete(key);
	}

	async function confirm() {
		if (adding || selectedItems.length === 0) return;
		adding = true;
		const failures: string[] = [];
		for (const item of selectedItems) {
			try {
				await addContainerContent(
					instanceId,
					item.path,
					item.kind,
					item.fileName,
				);
			} catch (e) {
				failures.push(`${item.fileName}: ${String(e)}`);
			}
		}
		adding = false;
		onadded();
		if (failures.length > 0) {
			showError(t("errors.title"), failures.join("\n"));
		} else {
			open = false;
		}
	}

	function originLabel(item: AvailableContent) {
		if (item.exclusive && item.instanceName) {
			return t("containerContent.originExclusive", {
				name: item.instanceName,
			});
		}
		return item.instanceName
			? t("containerContent.originInstance", {
					name: item.instanceName,
				})
			: t("containerContent.originStore");
	}
</script>

<ModalBase
	bind:open
	title={t("containerContent.dialog.title")}
	width="640px"
	closeDisabled={adding}
>
	<div
		class="dialog-tabs"
		role="tablist"
		aria-label={t("containerContent.title")}
	>
		{#each CONTENT_KINDS as k (k)}
			<button
				type="button"
				role="tab"
				aria-selected={kind === k}
				class:active={kind === k}
				onclick={() => (kind = k)}
			>
				<Icon name={KIND_ICONS[k]} size={14} />
				{t(`containerContent.kinds.${k}`)}
			</button>
		{/each}
	</div>
	<div class="search-field">
		<Lupa width={16} height={16} />
		<input
			type="search"
			bind:value={search}
			placeholder={t("containerContent.search")}
			aria-label={t("containerContent.search")}
		/>
	</div>
	{#if kind === "world"}
		<p class="hint">{t("containerContent.worldCopyNotice")}</p>
	{/if}
	{#if loading}
		<p class="hint" role="status">{t("common.loading")}</p>
	{:else if filtered.length === 0}
		<p class="hint">{t("containerContent.dialog.empty")}</p>
	{:else}
		<div class="list-box">
			<VirtualList
				items={filtered}
				itemHeight={44}
				keyFn={(item: AvailableContent) => itemKey(item)}
			>
				{#snippet children(item: AvailableContent)}
					{@const added = isAlreadyAdded(item, entries)}
					<label
						class="row"
						class:added
						class:selected={selected.has(itemKey(item))}
					>
						<input
							type="checkbox"
							disabled={added}
							checked={selected.has(itemKey(item))}
							onchange={(e) =>
								toggle(
									item,
									(e.currentTarget as HTMLInputElement)
										.checked,
								)}
						/>
						<Icon name={KIND_ICONS[item.kind]} size={16} />
						<span class="row-name" title={item.fileName}
							>{item.fileName}</span
						>
						{#if item.legacy}
							<span class="badge"
								>{t("containerContent.dialog.legacy")}</span
							>
						{/if}
						<span class="origin">{originLabel(item)}</span>
						{#if added}
							<span class="badge"
								>{t("containerContent.dialog.added")}</span
							>
						{/if}
					</label>
				{/snippet}
			</VirtualList>
		</div>
	{/if}
	{#snippet footer()}
		<button type="button" disabled={adding} onclick={() => (open = false)}>
			{t("common.cancel")}
		</button>
		<button
			type="button"
			disabled={adding}
			onclick={() => {
				open = false;
				onviewinstalled?.(kind);
			}}
		>
			{t("containerContent.dialog.viewInstalled")}
		</button>
		<button
			type="button"
			class="primary"
			disabled={adding || selectedItems.length === 0}
			onclick={confirm}
		>
			{t("containerContent.dialog.addSelected", {
				count: selectedItems.length,
			})}
		</button>
	{/snippet}
</ModalBase>

<style>
	.dialog-tabs {
		display: flex;
		gap: 8px;
		flex-wrap: wrap;
	}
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
	.dialog-tabs button {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.dialog-tabs button.active {
		border-color: var(--accent-primary);
		background: var(--bg-item-active);
	}
	.search-field {
		display: flex;
		align-items: center;
		gap: 10px;
		min-height: 40px;
		padding: 0 10px 0 12px;
		background: var(--surface-input);
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		color: var(--text-tertiary);
	}
	.search-field input {
		flex: 1;
		min-width: 0;
		padding: 10px 0;
		border: none;
		background: transparent;
		outline: none;
	}
	.list-box {
		height: 320px;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--bg-card);
	}
	.row {
		display: flex;
		align-items: center;
		gap: 10px;
		height: 44px;
		padding: 0 12px;
		cursor: pointer;
		font-size: 0.82rem;
		color: var(--text-primary);
		position: relative;
		transition: background-color 0.12s ease;
	}
	.row:focus-within:has(input:focus-visible) {
		box-shadow: inset 0 0 0 1px var(--accent-primary);
	}
	.row:hover:not(.added) {
		background: var(--bg-item-active);
	}
	.row.selected {
		background: var(--bg-item-active);
		box-shadow: inset 0 0 0 1px var(--accent-primary);
	}
	.row.selected .row-name {
		font-weight: 600;
	}
	.row.added {
		opacity: 0.5;
		cursor: not-allowed;
	}
	/* Sin cuadrado visible: la seleccion se marca en la fila; el input queda
	   para el clic en la fila y el foco por teclado. */
	input[type="checkbox"] {
		position: absolute;
		opacity: 0;
		width: 16px;
		height: 16px;
		margin: 0;
		padding: 0;
		cursor: pointer;
	}
	input[type="checkbox"]:disabled {
		cursor: not-allowed;
	}
	.row-name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.origin {
		color: var(--text-secondary);
		font-size: 0.75rem;
		white-space: nowrap;
	}
	.badge {
		color: var(--text-secondary);
		border: 1px solid var(--border);
		padding: 2px 7px;
		border-radius: var(--border-radius-sm);
		font-size: 0.7rem;
		white-space: nowrap;
	}
	.hint {
		margin: 0;
		color: var(--text-secondary);
		font-size: 0.82rem;
	}
	.primary {
		border-color: var(--accent-primary);
	}
</style>
