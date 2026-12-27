<script lang="ts">
	import { tick, type Component } from "svelte";
	import {
		deleteInst,
		getActiveUser,
		saveSettings,
	} from "#lib/api/launcherService.js";
	import {
		visibleFavorites,
		withoutInstance,
	} from "#lib/utils/papiInstances.js";
	import { pinInstance } from "#lib/api/cubicApi.js";
	import { launcherStore, showError } from "#lib/state/state.svelte.js";
	import {
		fetchAvatarSrc,
		EMPTY_AVATAR,
	} from "#lib/state/avatarCache.svelte.js";
	import type { DownloadContentKind } from "#lib/utils/downloadTarget.js";
	import type { InstanceDto } from "#lib/types/types.js";
	import { t } from "#lib/i18n/index.js";
	import Icon from "#lib/icons/Icon.svelte";
	import CollapsibleSection from "#lib/components/settings/CollapsibleSection.svelte";
	import DownloadQueue from "../DownloadQueue/DownloadQueue.svelte";
	import VirtualList from "#lib/components/layout/VirtualList.svelte";
	import InstanceItem from "./InstanceItem.svelte";
	import UserProfile from "./UserProfile.svelte";
	import DeleteInstanceModal from "./DeleteInstanceModal.svelte";

	interface Props {
		selectedInstance: InstanceDto | null;
		onopenquickmenu?: () => void;
		onopenprofileview?: () => void;
		onopeneditinstance: (instance: InstanceDto) => void;
		onopencreateinstance?: () => void;
		onopenversiondownloader?: () => void;
		oncollapse?: () => void;
		onselectinstance?: () => void;
		onviewinstances?: () => void;
		papiActive?: boolean;
		ondownloadcontent?: (kind: DownloadContentKind) => void;
		onrefreshpapi?: () => void;
		refreshing?: boolean;
	}

	let {
		selectedInstance = $bindable(),
		onopenquickmenu,
		onopenprofileview,
		onopeneditinstance,
		onopencreateinstance,
		onopenversiondownloader,
		oncollapse,
		onselectinstance,
		onviewinstances,
		papiActive = false,
		ondownloadcontent,
		onrefreshpapi,
		refreshing = false,
	}: Props = $props();

	type SidebarContextMenuProps = {
		onedit: (instance: InstanceDto) => void;
		ondelete: (instance: InstanceDto) => void;
		onpin: (instance: InstanceDto, pinned: boolean) => Promise<void>;
	};

	type SidebarContextMenuExports = {
		openContextMenu: (e: MouseEvent) => Promise<void>;
	};

	let showDeleteModal = $state(false);
	let instanceToActOn = $state<InstanceDto | null>(null);
	let ctxMenu = $state<SidebarContextMenuExports | undefined>();
	let ContextMenuComponent = $state.raw<Component<
		SidebarContextMenuProps,
		SidebarContextMenuExports
	> | null>(null);
	let contextMenuPromise: Promise<void> | null = null;

	async function loadContextMenu(): Promise<boolean> {
		if (ContextMenuComponent) return true;
		contextMenuPromise ??= import("./SidebarContextMenu.svelte")
			.then((module) => {
				ContextMenuComponent = module.default;
			})
			.catch((error) => {
				contextMenuPromise = null;
				throw error;
			});
		try {
			await contextMenuPromise;
			await tick();
			return true;
		} catch (error) {
			showError(t("errors.title"), String(error));
			return false;
		}
	}

	async function openContextMenu(e: MouseEvent) {
		if (!(e.target as HTMLElement).closest("[data-instance-uuid]")) return;
		// La carga es asíncrona: para entonces ya no se puede evitar el menú nativo.
		e.preventDefault();
		if (await loadContextMenu()) await ctxMenu?.openContextMenu(e);
	}

	// `getActiveUser` only returns the settings entry as is; deriving over the
	// function would produce a new snapshot on every render pass.
	let activeUser = $derived.by(() => getActiveUser());
	let username = $derived(activeUser?.username ?? "Steve");
	let isPremium = $derived(activeUser?.user_type === "Microsoft");
	let isYggdrasil = $derived(activeUser?.user_type === "Yggdrasil");
	let userTypeLabel = $derived(
		isPremium
			? t("userMenu.premium")
			: isYggdrasil
				? t("userMenu.authInjector")
				: t("userMenu.offline"),
	);

	let avatarUrl = $state<string | null>(null);
	let avatarUuid = "";

	$effect(() => {
		const user = activeUser;
		if (!user) {
			avatarUrl = EMPTY_AVATAR;
			avatarUuid = "";
			return;
		}

		let cancelled = false;
		// El efecto también corre al sincronizar ajustes; el skeleton solo
		// corresponde cuando cambia la cuenta.
		if (user.uuid !== avatarUuid) {
			avatarUuid = user.uuid;
			avatarUrl = null;
		}
		fetchAvatarSrc(user.uuid, user.user_type).then((url) => {
			if (!cancelled) avatarUrl = url;
		});

		return () => {
			cancelled = true;
		};
	});

	function openDeleteModal(instance: InstanceDto) {
		instanceToActOn = instance;
		showDeleteModal = true;
	}

	let favoriteInstances = $derived.by(() => {
		const existing = new Set(
			launcherStore.loadedInstances.map((i) => i.uuid),
		);
		const favIds = new Set(
			visibleFavorites(
				launcherStore.settings.favorite_instances ?? [],
				existing,
			),
		);
		const byId = new Map(
			launcherStore.loadedInstances.map((i) => [i.uuid, i]),
		);
		return (launcherStore.settings.favorite_instances ?? [])
			.filter((id) => favIds.has(id))
			.map((id) => byId.get(id))
			.filter((i): i is InstanceDto => i != null);
	});

	async function handleDelete() {
		if (!instanceToActOn) return;
		const target = instanceToActOn;
		const ok = await deleteInst(target.uuid);
		if (ok) {
			launcherStore.settings.favorite_instances = withoutInstance(
				launcherStore.settings.favorite_instances ?? [],
				target.uuid,
			);
			void saveSettings();
		}
		if (ok && selectedInstance?.uuid === target.uuid) {
			selectedInstance = null;
		}
		showDeleteModal = false;
	}

	function selectInstance(instance: InstanceDto) {
		selectedInstance =
			selectedInstance?.uuid === instance.uuid ? null : instance;
		onselectinstance?.();
	}

	let lineY = $state<number | null>(null);
	let lineTransition = $state(false);
	let draggingOwnFav = $state(false);
	let lastIndex = $state<number | null>(null);
	let favZone: HTMLElement | null = null;
	let favLabel: HTMLElement | null = null;
	let favList: HTMLElement | null = null;
	let moveRafId = 0;
	let transitionRafId = 0;

	function startFavDrag(id: string, own = false) {
		launcherStore.favDragId = id;
		draggingOwnFav = own;
	}

	function commitInsert() {
		const id = launcherStore.favDragId;
		if (!id || lastIndex === null) return cancelInsert();
		const ids = [...(launcherStore.settings.favorite_instances ?? [])];
		const from = ids.indexOf(id);
		const insertAt = Math.min(lastIndex, ids.length);
		const to = from < insertAt ? insertAt - 1 : insertAt;
		if (draggingOwnFav && from >= 0) ids.splice(from, 1);
		if (!draggingOwnFav || from < 0 || !ids.includes(id)) {
			if (!ids.includes(id)) ids.splice(to, 0, id);
			else {
				const i = ids.indexOf(id);
				if (i >= 0) ids.splice(i, 1);
				ids.splice(to, 0, id);
			}
		} else {
			ids.splice(to, 0, id);
		}
		launcherStore.settings.favorite_instances = ids;
		void saveSettings();
		cancelInsert();
	}

	function setLine(y: number | null) {
		if (y === lineY) return;
		const wasHidden = lineY === null;
		lineY = y;
		cancelAnimationFrame(transitionRafId);
		if (wasHidden && y !== null) {
			lineTransition = false;
			transitionRafId = requestAnimationFrame(
				() => (lineTransition = true),
			);
		} else if (y === null) {
			lineTransition = false;
		}
	}

	function cancelInsert() {
		launcherStore.favDragId = null;
		draggingOwnFav = false;
		lastIndex = null;
		setLine(null);
		cancelAnimationFrame(moveRafId);
		cancelAnimationFrame(transitionRafId);
		moveRafId = 0;
		transitionRafId = 0;
	}

	function updateInsert(e: PointerEvent) {
		if (!favList || !favZone) {
			lastIndex = null;
			setLine(null);
			return;
		}
		const zoneRect = favZone.getBoundingClientRect();
		const cursorY = e.clientY - zoneRect.top;
		const labelBottom = favLabel
			? favLabel.getBoundingClientRect().bottom - zoneRect.top
			: 0;
		const items = Array.from(
			favList.querySelectorAll<HTMLElement>(".instance-item"),
		);
		const HALF_GAP = 4;
		let idx = 0;
		for (const item of items) {
			const rect = item.getBoundingClientRect();
			if (rect.top + rect.height / 2 - zoneRect.top < cursorY) idx++;
		}
		if (idx === lastIndex) return;
		lastIndex = idx;
		let newTop: number;
		if (items.length === 0 || idx === 0) {
			newTop = labelBottom;
		} else if (idx >= items.length) {
			const last = items[items.length - 1];
			newTop =
				last.getBoundingClientRect().bottom - zoneRect.top + HALF_GAP;
		} else {
			const prev = items[idx - 1];
			const next = items[idx];
			newTop =
				(prev.getBoundingClientRect().bottom +
					next.getBoundingClientRect().top) /
					2 -
				zoneRect.top;
		}
		setLine(newTop);
	}

	$effect(() => {
		if (!launcherStore.favDragId) {
			lastIndex = null;
			setLine(null);
			return;
		}
		const onMove = (e: PointerEvent) => {
			cancelAnimationFrame(moveRafId);
			moveRafId = requestAnimationFrame(() => updateInsert(e));
		};
		const onUp = () => commitInsert();
		const onCancel = () => cancelInsert();
		const onKey = (e: KeyboardEvent) => {
			if (e.key === "Escape") cancelInsert();
		};
		window.addEventListener("pointermove", onMove);
		window.addEventListener("pointerup", onUp);
		window.addEventListener("pointercancel", onCancel);
		window.addEventListener("keydown", onKey);
		return () => {
			window.removeEventListener("pointermove", onMove);
			window.removeEventListener("pointerup", onUp);
			window.removeEventListener("pointercancel", onCancel);
			window.removeEventListener("keydown", onKey);
			cancelAnimationFrame(moveRafId);
			cancelAnimationFrame(transitionRafId);
			if (launcherStore.favDragId) cancelInsert();
		};
	});
</script>

<aside class="sidebar" data-part="sidebar-panel">
	<div
		class="sidebar-header"
		data-tutorial="sidebar-header"
		data-part="sidebar-header"
	>
		<h1 class="sidebar-title">PAPI LAUNCHER PRIME</h1>
	</div>

	<div class="sidebar-content" data-part="sidebar-content">
		<div
			class="instances-section"
			role="region"
			aria-label={t("sidebar.yourInstances")}
			aria-busy={launcherStore.instancesLoading}
			oncontextmenu={(e) => void openContextMenu(e)}
		>
			<span class="section-label">{t("sidebar.yourInstances")}</span>
			<button
				type="button"
				class="view-instances-btn"
				data-tutorial="view-instances"
				class:active={papiActive}
				aria-current={papiActive || undefined}
				onclick={onviewinstances}
			>
				<Icon name="instance:grid" size={16} />
				{t("papiInstances.viewInstances")}
			</button>
			<div class="favorites-zone" data-favorites-zone bind:this={favZone}>
				<span class="section-label favorites-label" bind:this={favLabel}
					>★ {t("papiInstances.favorites")}</span
				>
				{#if lineY !== null}
					<div
						class="fav-insert-line"
						class:line-no-transition={!lineTransition}
						style:transform={"translateY(" + lineY + "px)"}
						aria-hidden="true"
					></div>
				{/if}
				<div
					class="instance-list"
					data-tutorial="instance-list"
					bind:this={favList}
				>
					{#if launcherStore.instancesLoading && launcherStore.loadedInstances.length === 0}
						<div
							class="instance-skeleton sk-delayed"
							aria-hidden="true"
						>
							{#each { length: 6 } as _, index (index)}
								<div class="instance-skeleton-row">
									<span
										class="sk-block instance-skeleton-icon"
										style="width: 24px; height: 24px;"
									></span>
									<div
										class="sk-stack instance-skeleton-text"
									>
										<span class="sk-block sk-line"></span>
										<span
											class="sk-block sk-line sk-line-sm"
										></span>
									</div>
								</div>
							{/each}
						</div>
						<span class="sk-sr-only" role="status"
							>{t("common.loading")}</span
						>
					{:else if favoriteInstances.length === 0}
						<div class="empty-instances">
							{t("papiInstances.favoritesEmpty")}
						</div>
					{:else}
						<VirtualList
							items={favoriteInstances}
							itemHeight={52}
							itemHeightVar="--sidebar-row-height"
							keyFn={(i) => i.uuid}
							hideScrollbar={true}
						>
							{#snippet children(instance)}
								<InstanceItem
									{instance}
									selected={selectedInstance?.uuid ===
										instance.uuid}
									onselect={() => selectInstance(instance)}
									onedit={() =>
										onopeneditinstance?.(instance)}
									ondelete={() => openDeleteModal(instance)}
									ondragstart={(e) => {
										const target = e.target as HTMLElement;
										if (target.closest(".action-btn"))
											return;
										e.stopPropagation();
										startFavDrag(instance.uuid, true);
									}}
								/>
							{/snippet}
						</VirtualList>
					{/if}
				</div>
			</div>
		</div>
	</div>

	<div class="sidebar-sections" data-part="sidebar-sections">
		<DownloadQueue />

		<div class="section-full" data-tutorial="download-content">
			<CollapsibleSection
				title={t("sidebar.downloadContent")}
				iconName="instance:box"
				storageKey="sidebar-download-content"
			>
				<div class="tools-group">
					<button
						type="button"
						class="tools-btn"
						onclick={() => ondownloadcontent?.("market")}
					>
						<Icon name="instance:market" size={14} />
						{t("instanceView.tabs.market")}
					</button>
					<button
						type="button"
						class="tools-btn"
						onclick={() => ondownloadcontent?.("resources")}
					>
						<Icon name="ui:resources" size={14} />
						{t("instanceView.tabs.resources")}
					</button>
					<button
						type="button"
						class="tools-btn"
						onclick={() => ondownloadcontent?.("shaderpacks")}
					>
						<Icon name="ui:shaders" size={14} />
						{t("instanceView.tabs.shaderpacks")}
					</button>
				</div>
			</CollapsibleSection>
		</div>

		<div class="section-full">
			<CollapsibleSection
				title={t("sidebar.tools")}
				iconName="nav:sliders"
				storageKey="sidebar-tools"
			>
				<div class="tools-group" data-tutorial="tools-group">
					<button
						type="button"
						class="tools-btn"
						onclick={onopencreateinstance}
						data-tutorial="create-instance"
					>
						<Icon name="nav:create" size={14} />
						{t("sidebar.createInstance")}
					</button>
					<button
						type="button"
						class="tools-btn"
						disabled={refreshing}
						onclick={onrefreshpapi}
					>
						<span class="refresh-icon" class:spinning={refreshing}>
							<Icon name="ui:refresh" size={14} />
						</span>
						{t("papiInstances.refresh")}
					</button>
					<button
						type="button"
						class="tools-btn"
						onclick={onopenversiondownloader}
						data-tutorial="download-versions"
					>
						<Icon name="ui:download" size={14} />
						{t("sidebar.downloadVersions")}
					</button>
					<button
						type="button"
						class="tools-btn"
						onclick={onopenquickmenu}
						data-tutorial="settings"
					>
						<Icon name="nav:settings" size={14} />
						{t("sidebar.settings")}
					</button>
				</div>
			</CollapsibleSection>
		</div>

		<div data-tutorial="user-profile">
			<UserProfile
				{username}
				{avatarUrl}
				{isPremium}
				{userTypeLabel}
				onclick={() => onopenprofileview?.()}
			/>
		</div>
	</div>

	<button
		type="button"
		class="collapse-btn"
		onclick={oncollapse}
		title={t("sidebar.collapse")}
	>
		<Icon name="ui:chevron-left" size={14} />
	</button>
</aside>

<DeleteInstanceModal
	bind:open={showDeleteModal}
	instanceId={instanceToActOn?.uuid ?? null}
	instanceName={instanceToActOn?.name ?? ""}
	onconfirm={handleDelete}
/>

{#if ContextMenuComponent}
	<ContextMenuComponent
		bind:this={ctxMenu}
		onedit={(instance) => onopeneditinstance?.(instance)}
		ondelete={(instance) => openDeleteModal(instance)}
		onpin={async (instance, pinned) =>
			await pinInstance(instance.uuid, pinned)}
	/>
{/if}

<style>
	.sidebar-title {
		font-size: var(--sidebar-title-size, 0.9rem);
		font-weight: var(--font-weight-bold);
	}

	.sidebar {
		width: var(--sidebar-width);
		flex-shrink: 0;
		background: var(--bg-sidebar-gradient, var(--bg-sidebar));
		border-right: 1px solid var(--border);
		display: flex;
		flex-direction: column;
		padding: var(--sidebar-padding-top, 14px) var(--sidebar-padding-x, 12px)
			0;
		z-index: 10;
		user-select: none;
		position: relative;
	}

	.sidebar-header {
		padding-bottom: 10px;
		margin-bottom: 6px;
		border-bottom: 1px solid var(--border);
		display: flex;
		align-items: center;
		justify-content: space-between;
	}

	.sidebar-header h1 {
		font-size: 0.65rem;
		font-weight: 700;
		letter-spacing: 2px;
		text-transform: uppercase;
		color: var(--text-secondary);
	}

	.collapse-btn {
		position: absolute;
		right: -12px;
		top: 50%;
		transform: translateY(-50%);
		z-index: 11;
		background: var(--bg-sidebar);
		border: 1px solid var(--border);
		color: var(--text-secondary);
		border-radius: var(--border-radius-sm);
		box-shadow: var(--shadow-indicator);
		cursor: pointer;
		display: flex;
		align-items: center;
		justify-content: center;
		width: 24px;
		height: 28px;
		padding: 0;
		transition:
			background 0.15s ease,
			color 0.15s ease;
	}

	.collapse-btn:hover {
		background: var(--bg-item-active);
		color: var(--text-primary);
	}

	.view-instances-btn {
		width: 100%;
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 8px;
		padding: 11px 8px;
		margin-bottom: 10px;
		background: var(--accent);
		color: var(--accent-text);
		border: 1px solid transparent;
		border-radius: var(--border-radius-sm);
		font: inherit;
		font-size: 0.8rem;
		font-weight: 800;
		letter-spacing: 0.5px;
		text-transform: uppercase;
		cursor: pointer;
		box-shadow: var(--play-button-shadow, var(--shadow-md));
		transition:
			background 0.12s ease,
			transform 0.12s ease;
	}
	.view-instances-btn:hover {
		background: var(--accent-hover);
	}
	.view-instances-btn:active {
		background: color-mix(in srgb, var(--accent-hover) 86%, black);
		transform: scale(0.98);
	}
	.view-instances-btn.active {
		background: color-mix(in srgb, var(--accent) 80%, black);
	}
	.view-instances-btn.active:active {
		background: color-mix(in srgb, var(--accent) 68%, black);
	}
	.view-instances-btn:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.favorites-zone {
		flex: 1;
		display: flex;
		flex-direction: column;
		min-height: 0;
		border-radius: var(--border-radius-sm);
		position: relative;
	}
	.favorites-label {
		margin-top: 2px;
	}
	.fav-insert-line {
		position: absolute;
		left: 0;
		right: 0;
		height: 2px;
		border-radius: 1px;
		background: var(--accent-primary);
		pointer-events: none;
		z-index: 4;
		will-change: transform;
		transition: transform 120ms ease-out;
	}
	.fav-insert-line.line-no-transition {
		transition: none !important;
	}
	.section-label {
		font-size: 0.65rem;
		font-weight: 700;
		color: var(--text-secondary);
		text-transform: uppercase;
		letter-spacing: 1.5px;
		margin-bottom: 6px;
		display: block;
	}

	.sidebar-content {
		flex: 1;
		overflow: hidden;
		min-height: 0;
		padding: 4px 0;
		display: flex;
		flex-direction: column;
	}

	.instances-section {
		flex: 1;
		display: flex;
		flex-direction: column;
		min-height: 0;
	}

	.empty-instances {
		padding: 10px;
		font-size: 0.8rem;
		color: var(--text-muted);
		text-align: center;
		border: 1px dashed var(--border);
		border-radius: var(--border-radius);
		margin-top: 4px;
		flex: 1;
		display: flex;
		align-items: center;
		justify-content: center;
	}

	.instance-list {
		flex: 1;
		min-height: 0;
		display: flex;
		flex-direction: column;
		padding: 2px;
		overflow: hidden;
	}

	.instance-skeleton {
		display: flex;
		flex-direction: column;
		gap: 8px;
		padding: 2px;
	}

	.instance-skeleton-row {
		display: flex;
		align-items: center;
		gap: 12px;
		height: calc(
			var(--sidebar-row-height, 52px) - var(--sidebar-row-gap, 8px)
		);
		flex-shrink: 0;
	}

	.instance-skeleton-icon {
		margin-left: 12px;
		border-radius: var(--border-radius-sm);
	}

	.instance-skeleton-text {
		flex: 1;
		padding-right: 10px;
	}

	.sidebar-sections {
		border: 1px solid var(--border-color);
		border-radius: var(--border-radius-sm);
		overflow: hidden;
		width: calc(100% + 2 * var(--sidebar-padding-x, 12px));
		margin-left: calc(-1 * var(--sidebar-padding-x, 12px));
		margin-right: calc(-1 * var(--sidebar-padding-x, 12px));
	}

	.sidebar-sections .section-full {
		margin: 0;
		width: auto;
	}

	.sidebar-sections .section-full :global(.cs-root) {
		background: transparent;
		border: none;
		border-bottom: 1px solid var(--border);
	}

	:global(.tools-group) {
		display: flex;
		flex-direction: column;
		gap: 4px;
		width: 100%;
	}

	.tools-btn {
		background: transparent;
		border: 1px solid var(--border);
		color: var(--text-secondary);
		padding: 5px 8px;
		border-radius: var(--border-radius-sm);
		font-size: 0.7rem;
		font-weight: 500;
		cursor: pointer;
		display: flex;
		align-items: center;
		gap: 6px;
		width: 100%;
		transition:
			background 0.15s ease,
			color 0.15s ease;
	}

	.tools-btn:hover {
		background: var(--bg-item-active);
		color: var(--text-primary);
	}

	.tools-btn :global(.icon-svg) {
		flex-shrink: 0;
	}
	.refresh-icon {
		display: inline-flex;
	}
	.refresh-icon.spinning {
		animation: papi-spin 0.8s linear infinite;
	}
	@keyframes papi-spin {
		to {
			transform: rotate(360deg);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.refresh-icon.spinning {
			animation: none;
		}
	}

	@media (max-width: 650px) {
		.sidebar {
			width: var(--sidebar-compact-width);
			padding: 15px 10px;
		}

		.sidebar-header h1,
		.tools-btn {
			display: none;
		}

		.sidebar-sections {
			margin-left: -10px;
			margin-right: -10px;
			width: calc(100% + 20px);
		}
	}
</style>
