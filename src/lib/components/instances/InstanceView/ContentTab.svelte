<script lang="ts">
	import { matchesQuery } from "#lib/utils/fuzzySearch.js";
	import { onDestroy, untrack } from "svelte";
	import { t } from "#lib/i18n/index.js";
	import { InstState, type InstanceDto } from "#lib/types/types.js";
	import {
		launcherStore,
		showError,
		showSuccess,
	} from "#lib/state/state.svelte.js";
	import Select from "#lib/components/layout/Select.svelte";
	import ListSkeleton from "#lib/components/ui/ListSkeleton.svelte";
	import Lupa from "#lib/icons/Lupa.svelte";
	import TrashIcon from "#lib/icons/Trash.svelte";
	import Icon from "#lib/icons/Icon.svelte";
	import {
		convertContainerStorage,
		getContainerManifest,
		redownloadContainerContent,
		removeContainerContent,
		setContainerManifest,
		syncContainerContent,
		type ContainerContentEntry,
		type ContainerManifest,
		type ContentKind,
		type ContentStorage,
	} from "#lib/api/containerContent.js";
	import {
		CONTENT_KINDS,
		KIND_ICONS,
		filterEntries,
		isPackLockedEntry,
		splitPackEntries,
		type ContentSort,
	} from "#lib/utils/contentList.js";
	import AddContentDialog from "./AddContentDialog.svelte";
	import StorageBadge from "./StorageBadge.svelte";
	import StorageHelpModal from "./StorageHelpModal.svelte";
	import { getInstanceWorlds, type WorldDto } from "#lib/api/worlds.js";

	let {
		instance,
		withWorlds = false,
		locked = false,
		refreshToken = 0,
		onchanged,
		onviewinstalled,
		onmanageworlds,
	}: {
		instance: InstanceDto;
		withWorlds?: boolean;
		locked?: boolean;
		refreshToken?: number;
		onchanged?: () => void;
		onviewinstalled?: (kind: ContentKind) => void;
		onmanageworlds?: () => void;
	} = $props();

	let manifest = $state<ContainerManifest | null>(null);
	let loading = $state(true);
	let error = $state("");
	let search = $state("");
	let sort = $state<ContentSort>("az");
	let addOpen = $state(false);
	let storageHelpOpen = $state(false);
	let busy = $state(false);
	let converting = $state(false);
	let worlds = $state<WorldDto[]>([]);
	let alive = true;
	let request = 0;

	const running = $derived(
		instance.status === InstState.Started ||
			instance.status === InstState.Starting,
	);
	const entries = $derived(manifest?.entries ?? []);
	const hasCopyFallback = $derived(
		manifest?.content_storage === "global" &&
			entries.some((e) => e.kind !== "world" && e.linkKind === "copy"),
	);
	type Section = {
		kind: ContentKind;
		rows: ContainerContentEntry[];
		pack: ContainerContentEntry[];
		user: ContainerContentEntry[];
		count: number;
	};
	// Mundos sueltos en saves/ (creados jugando o anteriores a la gestión):
	// se listan solo con nombre, sin toggle; los gestionados van con toggle.
	const managedWorldNames = $derived(
		new Set(
			entries.filter((e) => e.kind === "world").map((e) => e.fileName),
		),
	);
	const looseWorlds = $derived(
		worlds.filter((w) => !managedWorldNames.has(w.folder)),
	);
	const looseWorldRows = $derived.by<WorldDto[]>(() => {
		return looseWorlds.filter((w) => matchesQuery(search, [w.name]));
	});
	const worldNameByFolder = $derived(
		new Map(worlds.map((w) => [w.folder, w.name])),
	);
	const sections = $derived.by<Section[]>(() =>
		CONTENT_KINDS.filter((kind) => withWorlds || kind !== "world").map(
			(kind) => {
				const rows = filterEntries(entries, kind, search, sort);
				const { pack, user } = splitPackEntries(rows, locked);
				return {
					kind,
					rows,
					pack,
					user,
					count:
						entries.filter((e) => e.kind === kind).length +
						(kind === "world" ? looseWorlds.length : 0),
				};
			},
		),
	);

	onDestroy(() => {
		alive = false;
		request++;
	});

	async function load() {
		const started = performance.now();
		const token = ++request;
		loading = true;
		error = "";
		try {
			const result = await getContainerManifest(instance.uuid);
			if (alive && token === request) manifest = result;
		} catch (err) {
			if (alive && token === request) error = String(err);
		}
		if (withWorlds) {
			try {
				const result = await getInstanceWorlds(instance.uuid);
				if (alive && token === request) worlds = result;
			} catch {
				// saves/ ausente o error de lectura: la sección queda en 0.
				if (alive && token === request) worlds = [];
			}
		}
		if (alive && token === request) {
			loading = false;
			console.info(
				`[content-tab] load ${instance.uuid}: ${Math.round(performance.now() - started)}ms`,
			);
		}
	}

	$effect(() => {
		const isRunning = running;
		void instance.uuid;
		void refreshToken;
		untrack(() => {
			if (!isRunning) void load();
		});
	});

	async function persist(next: ContainerContentEntry[]) {
		if (!manifest || busy) return;
		busy = true;
		error = "";
		try {
			await setContainerManifest(instance.uuid, {
				schema_version: manifest.schema_version,
				content_storage: manifest.content_storage,
				shared_with_others: manifest.shared_with_others,
				entries: next,
			});
			if (alive) await load();
			if (alive) onchanged?.();
		} catch (err) {
			if (alive) showError(t("errors.title"), String(err));
		} finally {
			if (alive) busy = false;
		}
	}

	async function toggleSharing() {
		if (
			!manifest ||
			busy ||
			running ||
			manifest.content_storage !== "exclusive"
		)
			return;
		busy = true;
		error = "";
		try {
			await setContainerManifest(instance.uuid, {
				schema_version: manifest.schema_version,
				content_storage: manifest.content_storage,
				shared_with_others: !manifest.shared_with_others,
				entries,
			});
			if (alive) await load();
			if (alive) onchanged?.();
		} catch (err) {
			if (alive) showError(t("errors.title"), String(err));
		} finally {
			if (alive) busy = false;
		}
	}

	async function convertStorage() {
		if (!manifest || busy || running) return;
		const target: ContentStorage =
			manifest.content_storage === "exclusive" ? "global" : "exclusive";
		busy = true;
		converting = true;
		error = "";
		try {
			const removed = await convertContainerStorage(
				instance.uuid,
				target,
			);
			if (alive && removed > 0) {
				showSuccess(
					t("containerContent.storageCleanedTitle"),
					t("containerContent.storageCleaned", { count: removed }),
				);
			}
			if (alive) await load();
			if (alive) onchanged?.();
		} catch (err) {
			if (alive) showError(t("errors.title"), String(err));
		} finally {
			if (alive) {
				converting = false;
				busy = false;
			}
		}
	}

	async function toggle(entry: ContainerContentEntry) {
		if (isPackLockedEntry(entry)) return;
		await persist(
			entries.map((e) =>
				e.id === entry.id && e.fileName === entry.fileName
					? { ...e, enabled: !e.enabled }
					: e,
			),
		);
		// El toggle de un mundo mueve su copia entre saves/ y la papelera
		// interna al instante, en vez de esperar al deploy del próximo lanzamiento.
		if (entry.kind === "world" && alive) {
			try {
				await syncContainerContent(instance.uuid);
				await load();
			} catch (err) {
				showError(t("errors.title"), String(err));
			}
		}
	}

	async function remove(entry: ContainerContentEntry) {
		if (busy || isPackLockedEntry(entry)) return;
		busy = true;
		try {
			await removeContainerContent(
				instance.uuid,
				entry.id,
				entry.fileName,
			);
			if (alive) await load();
			if (alive) onchanged?.();
		} catch (err) {
			if (alive) showError(t("errors.title"), String(err));
		} finally {
			if (alive) busy = false;
		}
	}

	async function redownload(entry: ContainerContentEntry) {
		if (busy || running || isPackLockedEntry(entry)) return;
		busy = true;
		error = "";
		try {
			await redownloadContainerContent(
				instance.uuid,
				entry.id,
				entry.kind,
				entry.fileName,
			);
			if (alive) await load();
			if (alive) onchanged?.();
		} catch (err) {
			if (alive) showError(t("errors.title"), String(err));
		} finally {
			if (alive) busy = false;
		}
	}

	function addedDate(entry: ContainerContentEntry): string {
		if (!entry.addedAt) return "—";
		const date = new Date(entry.addedAt * 1000);
		return Number.isNaN(date.getTime()) ? "—" : date.toLocaleDateString();
	}

	function containerName(id: string): string {
		return (
			launcherStore.loadedInstances.find((i) => i.uuid === id)?.name ??
			t("containerContent.otherContainer")
		);
	}
</script>

{#snippet contentRow(
	entry: ContainerContentEntry,
	kind: ContentKind,
	readonly: boolean,
)}
	<li
		class="row"
		class:disabled-entry={!entry.enabled}
		class:locked-entry={readonly}
		class:broken-entry={entry.broken}
	>
		<Icon name={KIND_ICONS[kind]} size={16} />
		<span
			class="row-name"
			title={kind === "world"
				? (worldNameByFolder.get(entry.fileName) ?? entry.fileName)
				: entry.fileName}
			>{kind === "world"
				? (worldNameByFolder.get(entry.fileName) ?? entry.fileName)
				: entry.fileName}</span
		>
		{#if kind !== "world"}
			{#if entry.sourceContainerId}
				{#if !entry.broken}
					<StorageBadge
						mode={manifest?.content_storage ?? "global"}
						importedFrom={containerName(entry.sourceContainerId)}
					/>
				{/if}
			{:else}
				<StorageBadge mode={manifest?.content_storage ?? "global"} />
			{/if}
		{/if}
		<span class="row-date">{addedDate(entry)}</span>
		{#if entry.broken}
			<p class="broken-message">
				{t("containerContent.brokenUnavailable")}
			</p>
		{/if}
		{#if readonly}
			<span
				class="lock-badge"
				role="img"
				title={t("modpack.protected")}
				aria-label={t("modpack.protected")}
				><Icon name="ui:lock" size={13} /></span
			>
		{:else}
			{#if entry.broken}
				{#if kind !== "world"}
					<button
						type="button"
						class="redownload-btn"
						disabled={running || busy}
						onclick={() => void redownload(entry)}
					>
						{t("containerContent.redownload")}
					</button>
				{/if}
			{:else}
				<label class="content-toggle">
					<input
						type="checkbox"
						checked={entry.enabled}
						disabled={running || busy}
						aria-label={t("containerContent.toggle", {
							name: entry.fileName,
						})}
						onchange={() => void toggle(entry)}
					/>
				</label>
			{/if}
			<button
				type="button"
				class="remove-btn"
				disabled={running || busy}
				aria-label={t("containerContent.remove", {
					name: entry.fileName,
				})}
				title={t("containerContent.remove", {
					name: entry.fileName,
				})}
				onclick={() => void remove(entry)}
			>
				<TrashIcon width={15} height={15} />
			</button>
		{/if}
	</li>
{/snippet}

<section class="content-tab" aria-label={t("containerContent.title")}>
	<div class="toolbar">
		<div class="search-field">
			<Lupa width={16} height={16} />
			<input
				type="search"
				bind:value={search}
				placeholder={t("containerContent.search")}
				aria-label={t("containerContent.search")}
			/>
		</div>
		<div class="sort-field">
			<Select
				bind:value={sort}
				label={t("containerContent.sort")}
				options={[
					{ value: "az", label: t("containerContent.sortAz") },
					{ value: "za", label: t("containerContent.sortZa") },
					{
						value: "recent",
						label: t("containerContent.sortRecent"),
					},
				]}
			/>
		</div>
		<button
			type="button"
			class="add-btn"
			disabled={running || busy}
			onclick={() => (addOpen = true)}
		>
			{t("containerContent.add")}
		</button>
		{#if manifest}
			<div class="storage-actions">
				<button
					type="button"
					class="storage-btn"
					disabled={running || busy}
					onclick={() => void convertStorage()}
				>
					{converting
						? t("containerContent.storageConverting")
						: manifest.content_storage === "exclusive"
							? t("containerContent.storageToGlobal")
							: t("containerContent.storageToExclusive")}
				</button>
				{#if manifest.content_storage === "exclusive"}
					<button
						type="button"
						class="storage-btn"
						disabled={running || busy}
						onclick={() => void toggleSharing()}
					>
						{manifest.shared_with_others
							? t("containerContent.shareDisable")
							: t("containerContent.shareEnable")}
					</button>
				{/if}
				<button
					type="button"
					class="storage-help-btn"
					aria-label={t("containerContent.storageHelp.label")}
					title={t("containerContent.storageHelp.label")}
					onclick={() => (storageHelpOpen = true)}
				>
					?
				</button>
			</div>
			{#if hasCopyFallback}
				<span
					class="storage-warning"
					role="img"
					title={t("containerContent.storageCopyFallback")}
					aria-label={t("containerContent.storageCopyFallback")}
					>!</span
				>
			{/if}
		{/if}
	</div>
	{#if running}<p class="hint">{t("containerContent.running")}</p>{/if}
	{#if error}<p class="error" role="alert">{error}</p>{/if}
	{#if loading && manifest}
		<p class="hint updating" role="status">
			<span class="list-spinner" aria-hidden="true"></span>
			{t("containerContent.updatingList")}
		</p>
	{/if}
	{#if loading && !manifest}
		<ListSkeleton rows={6} label={t("common.loading")} />
	{:else}
		{#each sections as section (section.kind)}
			{#if section.count > 0 || !search}
				<div class="section-block">
					<div class="section-head">
						<h3>
							<Icon name={KIND_ICONS[section.kind]} size={16} />
							{t(`containerContent.kinds.${section.kind}`)}
							<span>{section.count}</span>
						</h3>
						{#if section.kind === "world" && onmanageworlds}
							<button
								type="button"
								class="manage-btn"
								disabled={running}
								onclick={() => onmanageworlds?.()}
							>
								{t("papiInstances.manageWorlds")}
							</button>
						{/if}
					</div>
					{#if section.rows.length === 0 && !(section.kind === "world" && looseWorldRows.length > 0)}
						<p class="hint">
							{section.count === 0
								? t("containerContent.empty")
								: t("containerContent.noResults")}
						</p>
					{:else}
						{#if section.pack.length > 0}
							<details class="pack-group">
								<summary>
									<span
										class="pack-chevron"
										aria-hidden="true"
									>
										<Icon
											name="ui:chevron-right"
											size={15}
										/>
									</span>
									<Icon name="ui:lock" size={14} />
									{t("containerContent.packGroup", {
										count: section.pack.length,
									})}
								</summary>
								<ul class="rows pack-rows">
									{#each section.pack as entry (entry.id + ":" + entry.fileName)}
										{@render contentRow(
											entry,
											section.kind,
											true,
										)}
									{/each}
								</ul>
							</details>
						{/if}
						{#if section.user.length > 0}
							<ul class="rows">
								{#each section.user as entry (entry.id + ":" + entry.fileName)}
									{@render contentRow(
										entry,
										section.kind,
										false,
									)}
								{/each}
							</ul>
						{/if}
						{#if section.kind === "world" && looseWorldRows.length > 0}
							<ul class="rows loose-rows">
								{#each looseWorldRows as world (world.folder)}
									<li class="row">
										<Icon
											name={KIND_ICONS.world}
											size={16}
										/>
										<span
											class="row-name"
											title={world.name}
											>{world.name}</span
										>
									</li>
								{/each}
							</ul>
						{/if}
					{/if}
				</div>
			{/if}
		{/each}
	{/if}
</section>

<StorageHelpModal bind:open={storageHelpOpen} />

<svelte:boundary
	onerror={(e) => {
		console.error("AddContentDialog failed to mount", e);
	}}
>
	<AddContentDialog
		bind:open={addOpen}
		instanceId={instance.uuid}
		contentStorage={manifest?.content_storage ?? "global"}
		{entries}
		onviewinstalled={(k) => onviewinstalled?.(k)}
		onadded={async () => {
			await load();
			onchanged?.();
		}}
	/>
	{#snippet failed(error: unknown, reset: () => void)}
		<p class="error" role="alert">
			{t("containerContent.dialogError")}
			{error instanceof Error ? error.message : String(error)}
			<button type="button" class="retry-btn" onclick={reset}>
				{t("common.retry")}
			</button>
		</p>
	{/snippet}
</svelte:boundary>

<style>
	.content-tab {
		display: flex;
		flex-direction: column;
		gap: 16px;
		max-width: 860px;
	}
	.toolbar {
		display: flex;
		align-items: flex-end;
		gap: 10px;
		flex-wrap: wrap;
	}
	.search-field {
		display: flex;
		align-items: center;
		gap: 10px;
		flex: 1 1 220px;
		min-width: 0;
		min-height: 40px;
		padding: 0 10px 0 12px;
		background: var(--surface-input);
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		color: var(--text-tertiary);
		transition: border-color 0.15s ease;
	}
	.search-field:focus-within {
		border-color: var(--accent-primary);
	}
	.search-field input {
		flex: 1;
		min-width: 0;
		padding: 10px 0;
		border: none;
		background: transparent;
		outline: none;
		font: inherit;
		font-size: 0.82rem;
		color: var(--text-primary);
	}
	.search-field input:focus-visible {
		outline: none;
	}
	.sort-field {
		flex: 0 1 200px;
		min-width: 160px;
	}
	button {
		font: inherit;
		font-size: 0.82rem;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		color: var(--text-primary);
		background: var(--bg-card);
		padding: 9px 12px;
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
	button:focus-visible {
		outline: 2px solid var(--accent-primary);
		outline-offset: 2px;
	}
	.section-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		margin-bottom: 8px;
	}
	.section-head h3 {
		margin: 0;
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.loose-rows {
		margin-top: 8px;
	}
	h3 {
		margin: 0 0 8px;
		font-size: 0.95rem;
		color: var(--text-primary);
	}
	h3 span {
		color: var(--text-tertiary);
		font-size: 0.8rem;
	}
	.section-block {
		display: flex;
		flex-direction: column;
	}
	.rows {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.pack-group {
		margin-bottom: 8px;
	}
	.pack-group summary {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 6px 0;
		list-style: none;
		cursor: pointer;
		font-size: 0.85rem;
		color: var(--text-secondary);
	}
	.pack-group summary::-webkit-details-marker {
		display: none;
	}
	.pack-group summary:hover {
		color: var(--text-primary);
	}
	.pack-chevron {
		display: flex;
		transition: transform 0.15s ease;
	}
	.pack-group[open] .pack-chevron {
		transform: rotate(90deg);
	}
	.pack-rows {
		margin-top: 2px;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 10px 12px;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--bg-card);
	}
	.row.disabled-entry {
		opacity: 0.55;
	}
	.row.locked-entry {
		opacity: 0.55;
	}
	.row.broken-entry {
		flex-wrap: wrap;
		border-color: var(--error, #ef6464);
		background: color-mix(in srgb, var(--error, #ef6464) 10%, transparent);
	}
	.broken-message {
		flex-basis: 100%;
		margin: 0;
		color: var(--error, #ef6464);
		font-size: 0.78rem;
		overflow-wrap: anywhere;
	}
	.redownload-btn {
		color: var(--error, #ef6464);
		border-color: var(--error, #ef6464);
		font-size: 0.75rem;
		padding: 6px 10px;
	}
	.lock-badge {
		display: grid;
		place-items: center;
		width: 20px;
		height: 20px;
		flex-shrink: 0;
		color: var(--text-secondary);
	}
	.row-name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: 0.85rem;
		color: var(--text-primary);
	}
	.row-date {
		color: var(--text-secondary);
		font-size: 0.78rem;
		white-space: nowrap;
		flex-shrink: 0;
	}
	.storage-actions {
		display: flex;
		align-items: center;
		gap: 8px;
		flex-wrap: nowrap;
		min-width: 0;
		max-width: 100%;
		overflow-x: auto;
		scrollbar-width: none;
	}
	.storage-actions::-webkit-scrollbar {
		display: none;
	}
	.storage-actions button {
		height: 36px;
	}
	.storage-btn {
		flex-shrink: 0;
		white-space: nowrap;
	}
	.storage-help-btn {
		display: grid;
		place-items: center;
		flex-shrink: 0;
		width: 36px;
		padding: 0;
		font-weight: 700;
		color: var(--text-secondary);
		cursor: pointer;
	}
	.storage-help-btn:hover:not(:disabled) {
		color: var(--text-primary);
	}
	.storage-warning {
		display: grid;
		place-items: center;
		align-self: center;
		width: 20px;
		height: 20px;
		border-radius: 50%;
		border: 1px solid var(--warning, #f59e0b);
		color: var(--warning, #f59e0b);
		font-size: 0.75rem;
		font-weight: 700;
		flex-shrink: 0;
	}
	.remove-btn {
		display: grid;
		place-items: center;
		flex-shrink: 0;
		padding: 6px;
		color: var(--color-error);
	}
	.content-toggle {
		display: flex;
		align-items: center;
		flex-shrink: 0;
	}
	.content-toggle input[type="checkbox"] {
		appearance: none;
		width: var(--toggle-width, 32px);
		height: var(--toggle-height, 18px);
		background: rgba(var(--surface-rgb), 0.1);
		border-radius: var(--border-radius-pill);
		position: relative;
		cursor: pointer;
		outline: none;
		transition: background 0.3s;
		margin: 0;
	}
	.content-toggle input[type="checkbox"]::after {
		content: "";
		position: absolute;
		top: 2px;
		left: 2px;
		width: calc(var(--toggle-height, 18px) - 4px);
		height: calc(var(--toggle-height, 18px) - 4px);
		background: var(--toggle-thumb, var(--color-on-success));
		border-radius: 50%;
		transition: transform 0.3s;
	}
	.content-toggle input[type="checkbox"]:checked {
		background: var(--toggle-active, var(--accent));
	}
	.content-toggle input[type="checkbox"]:checked::after {
		background: var(--toggle-thumb, var(--accent-text));
		transform: translateX(
			calc(var(--toggle-width, 32px) - var(--toggle-height, 18px))
		);
	}
	.content-toggle input[type="checkbox"]:disabled {
		opacity: 0.45;
		cursor: not-allowed;
	}
	.hint {
		margin: 0;
		color: var(--text-secondary);
		font-size: 0.82rem;
	}
	.updating {
		display: inline-flex;
		align-items: center;
		gap: 8px;
	}
	.list-spinner {
		width: 12px;
		height: 12px;
		flex-shrink: 0;
		border-radius: 50%;
		border: 2px solid var(--border);
		border-top-color: var(--accent-primary);
		animation: list-spin 0.8s linear infinite;
	}
	@keyframes list-spin {
		to {
			transform: rotate(360deg);
		}
	}
	.error {
		margin: 0;
		color: var(--error, #ef6464);
		font-size: 0.82rem;
		overflow-wrap: anywhere;
	}
	.retry-btn {
		margin-left: 8px;
		padding: 4px 10px;
		font-size: 0.75rem;
	}
</style>
