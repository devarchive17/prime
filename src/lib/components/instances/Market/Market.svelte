<script lang="ts">
	import { onDestroy } from "svelte";
	import { fade } from "svelte/transition";
	import { ask } from "@tauri-apps/plugin-dialog";
	import {
		launcherStore,
		showErrorParsed,
		showSuccess,
	} from "#lib/state/state.svelte.js";
	import { t } from "#lib/i18n/index.js";
	import type { InstanceDto } from "#lib/types/types.js";
	import { createMarketState } from "#lib/state/marketState.svelte.js";
	import type { ContentType, MarketProject } from "#lib/types/market.js";
	import type {
		InstallConflict,
		ResolvedDependency,
	} from "#lib/types/dependency.js";
	import type { ModDownloadInfo } from "#lib/api/cubicApi.js";
	import MarketFilterPanel from "#lib/components/market/MarketFilterPanel.svelte";
	import MarketDependenciesModal from "#lib/components/market/MarketDependenciesModal.svelte";
	import MarketItem from "#lib/components/market/MarketItem.svelte";
	import ModalBase from "#lib/components/layout/ModalBase.svelte";
	import {
		addContainerContent,
		listAvailableContent,
	} from "#lib/api/containerContent.js";
	import MarketDetail from "#lib/components/market/MarketDetail.svelte";
	import MarketEmptyState from "#lib/components/market/MarketEmptyState.svelte";
	import MarketLayout from "#lib/components/market/MarketLayout.svelte";
	import InstalledToolbar from "#lib/components/market/InstalledToolbar.svelte";
	import InstalledItem from "#lib/components/market/InstalledItem.svelte";
	import { animDuration } from "#lib/utils/animations.js";

	interface Props {
		instance: InstanceDto;
		contentType?: ContentType;
		oncreatecontainer?: () => void;
		initialSource?: string | null;
	}

	let {
		instance,
		contentType = "mods",
		oncreatecontainer,
		initialSource,
	}: Props = $props();
	const entryDuration = $derived(animDuration(150));

	function init() {
		return createMarketState(
			instance,
			contentType,
			() => instance.status,
			initialSource,
		);
	}
	const market = init();
	let installedView = $state<"list" | "cards">("list");
	let confirmingDelete = $state(false);
	let disposed = false;

	interface InstallMenu {
		project: MarketProject;
		open: boolean;
		tree: ResolvedDependency[];
		conflicts: InstallConflict[];
		installedProjectIds: Set<string>;
		resolving: boolean;
		downloading: boolean;
		error: string | null;
	}

	let installMenu = $state<InstallMenu | null>(null);
	let chooserOpen = $state(false);
	let addingToContainer = $state(false);

	$effect(() => {
		if (market.storeDownloadNotice) chooserOpen = true;
	});

	function closeChooser() {
		chooserOpen = false;
		market.closeStoreDownloadNotice();
	}

	function downloadKind(): "mod" | "resourcepack" | "shaderpack" {
		return contentType === "mods"
			? "mod"
			: contentType === "resourcepacks"
				? "resourcepack"
				: "shaderpack";
	}

	async function resolveDownloadBlobs() {
		const available = await listAvailableContent();
		const byId = new Map(
			available
				.filter((i) => i.origin === "store" && i.kind !== "world")
				.map((i) => [i.id, i]),
		);
		const out: { path: string; fileName: string }[] = [];
		for (const item of market.lastDownloaded) {
			const found =
				(item.sha1 ? byId.get(item.sha1.toLowerCase()) : undefined) ??
				available.find(
					(i) =>
						i.origin === "store" &&
						i.kind !== "world" &&
						i.fileName === item.filename,
				);
			if (!found || out.some((o) => o.path === found.path)) continue;
			out.push({ path: found.path, fileName: found.fileName });
		}
		return out;
	}

	async function installIntoContainer(inst: InstanceDto) {
		if (addingToContainer) return;
		addingToContainer = true;
		try {
			const blobs = await resolveDownloadBlobs();
			const failures: string[] = [];
			for (const b of blobs) {
				try {
					await addContainerContent(
						inst.uuid,
						b.path,
						downloadKind(),
						b.fileName,
					);
				} catch (e) {
					failures.push(`${b.fileName}: ${String(e)}`);
				}
			}
			if (failures.length > 0) {
				showErrorParsed(new Error(failures.join("\n")));
				return;
			}
			closeChooser();
			showSuccess(
				t("containerContent.installedInContainer", { name: inst.name }),
				t("containerContent.downloadedToStore"),
			);
			if (inst.uuid === instance.uuid) void market.refresh();
		} catch (e) {
			showErrorParsed(e);
		} finally {
			addingToContainer = false;
		}
	}

	async function createAndInstall() {
		if (addingToContainer) return;
		addingToContainer = true;
		try {
			const blobs = await resolveDownloadBlobs();
			launcherStore.pendingContainerInstall = {
				kind: downloadKind(),
				items: blobs,
			};
			closeChooser();
			oncreatecontainer?.();
		} catch (e) {
			showErrorParsed(e);
		} finally {
			addingToContainer = false;
		}
	}
	let installMenuGeneration = 0;
	const installMenuBusy = $derived(
		installMenu !== null &&
			(installMenu.resolving || installMenu.downloading),
	);
	const localBusy = $derived(
		market.localOperationBusy ||
			market.quickInstallBusy ||
			market.instanceBusy ||
			confirmingDelete ||
			installMenuBusy,
	);

	function requestInstall(project: MarketProject) {
		// Mods preview their dependencies in the install menu; other content
		// types install straight away because their menu has nothing to show.
		if (contentType === "mods") return openInstallMenu(project);
		return market.installQuick(project).catch(() => {
			/* The card retains the error and offers retry. */
		});
	}

	async function openInstallMenu(project: MarketProject) {
		const generation = ++installMenuGeneration;
		installMenu = {
			project,
			open: true,
			tree: [],
			conflicts: [],
			installedProjectIds: new Set(),
			resolving: true,
			downloading: false,
			error: null,
		};
		try {
			const result = await market.resolveInstallPreview(project);
			if (generation !== installMenuGeneration || !installMenu) return;
			installMenu = {
				...installMenu,
				tree: result.tree,
				conflicts: result.conflicts,
				installedProjectIds: result.installedProjectIds,
				resolving: false,
			};
		} catch (error) {
			if (generation !== installMenuGeneration || !installMenu) return;
			installMenu = {
				...installMenu,
				resolving: false,
				error: error instanceof Error ? error.message : String(error),
			};
		}
	}

	async function confirmInstallMenu(queue: ModDownloadInfo[], force = false) {
		const current = installMenu;
		if (!current || current.downloading) return;
		// El diálogo se cierra mientras descarga; si falla se reabre con el error.
		installMenu = {
			...current,
			downloading: true,
			error: null,
			open: false,
		};
		try {
			await market.confirmInstall(current.project, queue, force);
			if (installMenu?.project.id === current.project.id)
				installMenu = null;
		} catch (error) {
			if (installMenu?.project.id !== current.project.id) return;
			if (error instanceof DOMException && error.name === "AbortError") {
				installMenu = null;
				return;
			}
			installMenu = {
				...installMenu,
				downloading: false,
				open: true,
				error: error instanceof Error ? error.message : String(error),
			};
		}
	}

	function closeInstallMenu() {
		installMenuGeneration++;
		installMenu = null;
	}

	async function requestDelete(filenames: string[]) {
		if (localBusy || !filenames.length) return;
		confirmingDelete = true;
		try {
			const confirmed = await ask(
				t("market.manage.deleteConfirm", { count: filenames.length }) +
					"\n\n" +
					filenames.slice(0, 5).join("\n") +
					(filenames.length > 5 ? "\n…" : ""),
				{
					title: t("market.manage.deleteSelected"),
					kind: "warning",
					okLabel: t("market.detail.uninstall"),
					cancelLabel: t("market.detail.dependencies.cancel"),
				},
			);
			if (!disposed && confirmed)
				await market.manageLocal("delete", filenames);
		} catch (error) {
			if (!disposed) showErrorParsed(error);
		} finally {
			confirmingDelete = false;
		}
	}

	onDestroy(() => {
		disposed = true;
		installMenuGeneration++;
		try {
			market.destroy();
		} catch (e) {
			console.error("[Market] destroy error:", e);
		}
	});

	const emptyState = $derived.by(() => {
		if (
			market.filters.query.trim() ||
			(market.filters.source === "local"
				? market.filters.localSource !== "all" ||
					market.filters.localStatus !== "all" ||
					market.filters.localStorage !== "all" ||
					(contentType === "mods" &&
						market.hasModpack &&
						market.filters.localOwnership !== "all")
				: market.filters.category !== null)
		) {
			return {
				title: t("market.empty.searchTitle"),
				subtitle: t("market.empty.searchSubtitle"),
			};
		}
		if (market.filters.source === "local") {
			return {
				title: t("market.empty.localTitle"),
				subtitle: t("market.empty.localSubtitle"),
			};
		}
		return {
			title: t("market.empty.marketTitle"),
			subtitle: t("market.empty.marketSubtitle"),
		};
	});
</script>

<div class="market-root" in:fade={{ duration: entryDuration }}>
	<ModalBase
		bind:open={chooserOpen}
		title={t("containerContent.putInContainer")}
		width="440px"
		onclose={closeChooser}
	>
		<p class="chooser-hint">{t("containerContent.downloadedToStore")}</p>
		{#if launcherStore.loadedInstances.length === 0}
			<p class="chooser-hint">{t("containerContent.noContainers")}</p>
			<button
				type="button"
				class="primary chooser-create"
				disabled={addingToContainer}
				onclick={createAndInstall}
			>
				{t("containerContent.createAndInstall")}
			</button>
		{:else}
			<div
				class="chooser-list"
				role="group"
				aria-label={t("containerContent.putInContainer")}
			>
				{#each launcherStore.loadedInstances as inst (inst.uuid)}
					<button
						type="button"
						class="chooser-row"
						disabled={addingToContainer}
						onclick={() => installIntoContainer(inst)}
					>
						<span class="chooser-name" title={inst.name}
							>{inst.name}</span
						>
						<span class="chooser-sub"
							>{inst.version} · {inst.loader}</span
						>
					</button>
				{/each}
			</div>
		{/if}
		{#snippet footer()}
			<button
				type="button"
				class="chooser-cancel"
				disabled={addingToContainer}
				onclick={closeChooser}
			>
				{t("containerContent.uploadOnly")}
			</button>
		{/snippet}
	</ModalBase>
	<MarketLayout
		listView={market.filters.source === "local" && installedView === "list"}
		items={market.items}
		itemCount={market.itemCount}
		getItem={market.getItem}
		onRangeNeeded={market.ensureRange}
		total={market.total}
		resultsRevision={market.resultsRevision}
		selectedId={market.selectedProject?.id ?? null}
		detailTitle={market.selectedProject?.title ?? ""}
		loading={market.loading}
		loadingMore={market.loadingMore}
		hasMore={market.hasMore}
		error={market.error}
		onClose={() => market.selectProject(null)}
		onRetry={market.retry}
		onLoadMore={market.loadMore}
	>
		{#snippet filterPanel()}
			<div inert={market.localOperationBusy || confirmingDelete}>
				<MarketFilterPanel
					filters={market.filters}
					{contentType}
					active={market.selectedProject === null &&
						!market.localOperationBusy}
					onSourceChange={market.setSource}
					onQueryChange={market.setQuery}
					onSearch={market.refresh}
					onSortChange={market.setSort}
					onCategoryChange={market.setCategory}
					onLocalSortChange={market.setLocalSort}
					onLocalSourceChange={market.setLocalSource}
					onClearFilters={market.clearFilters}
				/>
			</div>
			{#if market.filters.source === "local"}
				<InstalledToolbar
					{market}
					instanceId={instance.uuid}
					{contentType}
					bind:view={installedView}
					onDelete={requestDelete}
				/>
			{/if}
		{/snippet}

		{#snippet emptySnippet()}
			<MarketEmptyState
				title={emptyState.title}
				subtitle={emptyState.subtitle}
			/>
			<div class="empty-actions">
				{#if market.filters.source === "local" && contentType === "mods" && market.hasModpack && market.filters.localOwnership !== "all"}
					<button
						type="button"
						onclick={() => market.setLocalOwnership("all")}
						>{t("modpack.showAll")}</button
					>
				{/if}
				{#if market.filters.query}
					<button type="button" onclick={() => market.setQuery("")}
						>{t("market.filter.clearSearch")}</button
					>
				{/if}
				{#if market.filters.source === "local" ? market.filters.localSource !== "all" || market.filters.localStatus !== "all" || market.filters.localStorage !== "all" : market.filters.category !== null}
					<button type="button" onclick={market.clearFilters}
						>{t("market.browse.clearFilters")}</button
					>
				{/if}
			</div>
		{/snippet}

		{#snippet itemSnippet(project)}
			{#if market.filters.source === "local" && project.installed}
				{@const installed = project.installed}
				{@const filename = installed.filename}
				{@const foreign =
					!!installed.container_id &&
					installed.container_id !== instance.uuid}
				{@const addDisabled =
					(installed.storage === "exclusive" && !installed.shared) ||
					!installed.source_path}
				<InstalledItem
					{project}
					icon={foreign ? null : market.getLocalIcon(project)}
					checked={!foreign && market.checkedFiles.has(filename)}
					compact={installedView === "list"}
					busy={localBusy}
					canToggle={!foreign && contentType === "mods"}
					{foreign}
					{addDisabled}
					containerName={foreign
						? installed.container_name
						: instance.name}
					onUpdate={!foreign && market.canUpdateMod(project)
						? () => market.updateOwnMods([filename])
						: undefined}
					updating={!foreign &&
						market.modUpdateBusy &&
						market.modUpdateReport?.currentFile === filename}
					onCheck={() => market.toggleChecked(filename)}
					onOpen={foreign
						? undefined
						: () => market.selectProject(project.id)}
					onAdd={foreign
						? () => market.addFromOther(project)
						: undefined}
					onToggle={() =>
						market.manageLocal(
							project.disabled ? "enable" : "disable",
							[filename],
						)}
					onDelete={() => requestDelete([filename])}
					onRedownload={() => market.redownloadLocal(filename)}
				/>
			{:else}
				<MarketItem
					{project}
					installing={market.quickInstallStatus(project) ===
						"preparing" ||
						market.quickInstallStatus(project) === "installing" ||
						(installMenu?.project.id === project.id &&
							installMenu.resolving)}
					installError={installMenu?.project.id === project.id
						? installMenu.error
						: market.quickInstallError(project)}
					installDisabled={localBusy}
					selected={project.id === market.selectedId}
					onSelect={() => market.selectProject(project.id)}
					onInstall={market.filters.source !== "local"
						? () => requestInstall(project)
						: undefined}
				/>
			{/if}
		{/snippet}

		{#snippet detailSnippet(closeDetail)}
			{#if market.selectedProject}
				{@const project = market.selectedProject}
				<MarketDetail
					{project}
					icon={market.getLocalIcon(project)}
					source={market.filters.source}
					{contentType}
					detail={market.detail}
					selectedVersion={market.selectedVersion}
					isVersionCompatible={market.isVersionCompatible}
					onVersionSelect={market.setSelectedVersion}
					onRefreshVersions={() => market.selectProject(project.id)}
					onOpenProject={market.openRemoteProject}
					onPrepareInstall={() => {
						const version = market.selectedVersion;
						if (!version) throw new Error("No version selected");
						return market.prepareInstall(project, version);
					}}
					onInstallQueue={(queue, force) =>
						market.confirmInstall(project, queue, force)}
					localActionsDisabled={localBusy}
					localActionError={market.localOperationReport?.failures[0]
						?.error}
					onUninstall={() =>
						project.installed &&
						requestDelete([project.installed.filename])}
					onToggleEnabled={() =>
						project.installed &&
						market.manageLocal(
							project.disabled ? "enable" : "disable",
							[project.installed.filename],
						)}
					onClose={closeDetail}
				/>
			{/if}
		{/snippet}
	</MarketLayout>

	{#if installMenu}
		<MarketDependenciesModal
			bind:open={installMenu.open}
			projectTitle={installMenu.project.title}
			replacing={false}
			tree={installMenu.tree}
			conflicts={installMenu.conflicts}
			installedProjectIds={installMenu.installedProjectIds}
			resolving={installMenu.resolving}
			downloading={installMenu.downloading}
			error={installMenu.error}
			onConfirm={confirmInstallMenu}
			onForce={(queue) => confirmInstallMenu(queue, true)}
			onOpenDependency={(dep) => {
				closeInstallMenu();
				market.openRemoteProject(dep.source, dep.project_id);
			}}
			onCancel={closeInstallMenu}
			onclose={closeInstallMenu}
		/>
	{/if}
</div>

<style>
	.empty-actions {
		display: flex;
		gap: 10px;
		flex-wrap: wrap;
		justify-content: center;
	}
	.empty-actions button {
		padding: 8px 14px;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--surface-card);
		color: var(--text-primary);
		font: inherit;
		font-size: 0.8rem;
		cursor: pointer;
	}
	.empty-actions button:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.empty-actions button:hover {
		border-color: var(--accent);
	}
	.chooser-hint {
		margin: 0 0 12px;
		color: var(--text-secondary);
		font-size: 0.85rem;
	}
	.chooser-list {
		display: flex;
		flex-direction: column;
		max-height: 260px;
		overflow-y: auto;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--bg-card);
	}
	.chooser-row {
		display: flex;
		align-items: baseline;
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
	.chooser-row:last-child {
		border-bottom: none;
	}
	.chooser-row:hover {
		background: var(--bg-item-active);
	}
	.chooser-name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.chooser-sub {
		color: var(--text-secondary);
		font-size: 0.78rem;
		white-space: nowrap;
	}
	.chooser-create,
	.chooser-cancel {
		font: inherit;
		font-size: 0.82rem;
		padding: 9px 12px;
		cursor: pointer;
	}
	.chooser-cancel {
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		color: var(--text-primary);
		background: var(--bg-card);
	}
	.chooser-row:focus-visible,
	.chooser-create:focus-visible,
	.chooser-cancel:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.market-root {
		position: absolute;
		inset: 0;
		display: flex;
		flex-direction: column;
		overflow: hidden;
		background: var(--bg-main);
	}
</style>
