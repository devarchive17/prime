<script lang="ts">
	import { SvelteSet } from "svelte/reactivity";
	import ModalBase from "#lib/components/layout/ModalBase.svelte";
	import VirtualList from "#lib/components/layout/VirtualList.svelte";
	import Lupa from "#lib/icons/Lupa.svelte";
	import { t } from "#lib/i18n/index.js";
	import { launcherStore, showError } from "#lib/state/state.svelte.js";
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
		availableKey,
		availableMode,
		dedupeAvailable,
		filterAvailable,
		isAlreadyAdded,
		type AvailableScope,
	} from "#lib/utils/contentList.js";
	import StorageBadge from "./StorageBadge.svelte";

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
	let loadRequest = 0;
	let adding = $state(false);
	let search = $state("");
	let kind = $state<ContentKind>("mod");
	let scope = $state<AvailableScope>("all");
	const selected = new SvelteSet<string>();
	const scopes = [
		{ value: "all", label: "containerContent.filterAll" },
		{ value: "global", label: "containerContent.filterGlobal" },
		{ value: "exclusive", label: "containerContent.filterExclusive" },
	] as const;

	const unique = $derived(dedupeAvailable(available));
	const filtered = $derived.by(() => {
		const rows = filterAvailable(unique, kind, search, "all");
		if (scope === "all") return rows;
		return rows.filter(
			(i) => availableMode(i, entries, contentStorage) === scope,
		);
	});
	const selectedItems = $derived(
		unique.filter((i) => selected.has(availableKey(i))),
	);

	$effect(() => {
		if (!open) {
			loadRequest++;
			return;
		}
		const request = ++loadRequest;
		loading = true;
		selected.clear();
		search = "";
		scope = "all";
		void listAvailableContent()
			.then((items) => {
				if (request === loadRequest) available = items;
			})
			.catch((e) => {
				if (request === loadRequest)
					showError(t("errors.title"), String(e));
			})
			.finally(() => {
				if (request === loadRequest) loading = false;
			});
	});

	function toggle(item: AvailableContent, checked: boolean) {
		const key = availableKey(item);
		if (checked) selected.add(key);
		else selected.delete(key);
	}

	async function confirm() {
		if (adding || selectedItems.length === 0) return;
		adding = true;
		const failures: string[] = [];
		const addedIds = new SvelteSet<string>();
		for (const item of selectedItems) {
			const idKey = `${item.kind}:${item.id}`;
			if (addedIds.has(idKey)) continue;
			addedIds.add(idKey);
			try {
				await addContainerContent(
					instanceId,
					item.path,
					item.kind,
					item.fileName,
					item.exclusive && item.shared ? item.instanceId : null,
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

	function badgeLabel(item: AvailableContent) {
		const mode = availableMode(item, entries, contentStorage);
		if (isAlreadyAdded(item, entries)) {
			return mode === "exclusive"
				? t("containerContent.badgeExclusive")
				: t("containerContent.badgeGlobal");
		}
		if (mode === "exclusive" && item.instanceName) {
			return item.shared
				? t("containerContent.originExclusiveShared", {
						name: item.instanceName,
					})
				: t("containerContent.originExclusive", {
						name: item.instanceName,
					});
		}
		return t("containerContent.originStore");
	}

	function unavailable(item: AvailableContent) {
		return item.exclusive && !item.shared;
	}

	function exclusiveWarning(item: AvailableContent, added: boolean) {
		if (added || !item.exclusive || !item.shared || !item.instanceName)
			return "";
		return t("containerContent.exclusiveCopyWarning", {
			name: item.instanceName,
		});
	}

	function containerName(id: string): string {
		return (
			launcherStore.loadedInstances.find((i) => i.uuid === id)?.name ??
			t("containerContent.otherContainer")
		);
	}

	function addedEntry(item: AvailableContent) {
		return entries.find((e) => e.kind === item.kind && e.id === item.id);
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
	<div class="filters" role="group" aria-label={t("containerContent.filter")}>
		{#each scopes as option (option.value)}
			<button
				type="button"
				class:active={scope === option.value}
				aria-pressed={scope === option.value}
				onclick={() => (scope = option.value)}
			>
				{t(option.label)}
			</button>
		{/each}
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
				itemHeight={58}
				keyFn={(item: AvailableContent) => availableKey(item)}
			>
				{#snippet children(item: AvailableContent)}
					{@const added = isAlreadyAdded(item, entries)}
					{@const own = addedEntry(item)}
					{@const mode = availableMode(item, entries, contentStorage)}
					{@const warning = exclusiveWarning(item, added)}
					{@const blocked = unavailable(item)}
					<label
						class="row"
						class:added
						class:unavailable={blocked && !added}
						class:selected={selected.has(availableKey(item))}
						title={blocked
							? t("containerContent.notShared")
							: undefined}
					>
						<input
							type="checkbox"
							disabled={added || blocked}
							checked={selected.has(availableKey(item))}
							onchange={(e) =>
								toggle(
									item,
									(e.currentTarget as HTMLInputElement)
										.checked,
								)}
						/>
						<Icon name={KIND_ICONS[item.kind]} size={16} />
						<span class="row-main">
							<span class="row-name" title={item.fileName}
								>{item.fileName}</span
							>
							{#if warning}
								<span class="row-warning" title={warning}
									>{warning}</span
								>
							{/if}
						</span>
						{#if item.legacy}
							<span class="badge"
								>{t("containerContent.dialog.legacy")}</span
							>
						{/if}
						{#if own?.sourceContainerId}
							{#if !own.broken}
								<StorageBadge
									{mode}
									importedFrom={containerName(
										own.sourceContainerId,
									)}
								/>
							{/if}
						{:else}
							<StorageBadge {mode} label={badgeLabel(item)} />
						{/if}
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
	.filters {
		display: flex;
		gap: 6px;
		flex-wrap: wrap;
	}
	.filters button {
		padding: 5px 10px;
		font-size: 0.75rem;
	}
	.filters button.active {
		border-color: var(--accent-primary);
		background: var(--bg-item-active);
		color: var(--accent-primary);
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
		height: 58px;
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
	.row.added,
	.row.unavailable {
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
	.row-main {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.row-name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.row-warning {
		color: var(--text-secondary);
		font-size: 0.68rem;
		overflow: hidden;
		text-overflow: ellipsis;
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
