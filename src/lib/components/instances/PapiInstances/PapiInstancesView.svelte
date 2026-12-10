<script lang="ts">
	import { onDestroy } from "svelte";
	import { t } from "#lib/i18n/index.js";
	import { launcherStore, showError } from "#lib/state/state.svelte.js";
	import { getVersions, saveSettings } from "#lib/api/launcherService.js";
	import {
		listContainerCards,
		type ContainerCard,
	} from "#lib/api/papiInstances.js";
	import type { InstanceDto } from "#lib/types/types.js";
	import { createDebounce } from "#lib/utils/debounce.js";
	import {
		filterCards,
		moveItem,
		sortCards,
		toggleFavorite,
		type PapiSortMode,
	} from "#lib/utils/papiInstances.js";
	import Select from "#lib/components/layout/Select.svelte";
	import ListSkeleton from "#lib/components/ui/ListSkeleton.svelte";
	import Lupa from "#lib/icons/Lupa.svelte";
	import Icon from "#lib/icons/Icon.svelte";
	import ContentWarningsModal from "#lib/components/instances/InstanceView/ContentWarningsModal.svelte";
	import PapiCard from "./PapiCard.svelte";
	import PapiDetailPanel from "./PapiDetailPanel.svelte";

	let {
		selectedInstance = $bindable(null),
		refreshTick = 0,
		onrefreshingchange,
		onedit,
		onopenfull,
		oncloseview,
	}: {
		selectedInstance: InstanceDto | null;
		refreshTick?: number;
		onrefreshingchange?: (refreshing: boolean) => void;
		onedit: (instance: InstanceDto) => void;
		onopenfull: (
			instance: InstanceDto,
			target?: { section: string; source: "local" },
		) => void;
		oncloseview?: () => void;
	} = $props();

	let cards = $state<ContainerCard[]>([]);
	let loading = $state(true);
	let refreshing = $state(false);
	let loadError = $state("");
	let queryInput = $state("");
	let query = $state("");
	let sortMode = $state<PapiSortMode>("manual");
	let dragCard = $state<ContainerCard | null>(null);
	let overId = $state<string | null>(null);
	let pendingDrag: {
		id: string;
		x: number;
		y: number;
		el: HTMLElement;
	} | null = null;
	let ghostEl: HTMLElement | null = null;
	let favZoneEl: HTMLElement | null = null;
	let suppressClick = false;
	let alive = true;
	let request = 0;

	const dto = $derived.by(() => {
		const sel = selectedInstance;
		if (!sel) return null;
		return (
			launcherStore.loadedInstances.find((i) => i.uuid === sel.uuid) ??
			sel
		);
	});
	const dtoById = $derived(
		new Map(launcherStore.loadedInstances.map((i) => [i.uuid, i])),
	);
	const visible = $derived(
		sortCards(
			filterCards(cards, query),
			sortMode,
			launcherStore.settings.instance_order ?? [],
		),
	);

	const favoriteIds = $derived(
		new Set(launcherStore.settings.favorite_instances ?? []),
	);
	const applyQuery = createDebounce(() => (query = queryInput), 100, 400);
	$effect(() => {
		void queryInput;
		applyQuery();
	});
	onDestroy(() => {
		alive = false;
		request++;
		applyQuery.cancel();
		clearDrag();
		onrefreshingchange?.(false);
	});

	async function loadCards() {
		const token = ++request;
		loading = true;
		loadError = "";
		try {
			const result = await listContainerCards();
			if (alive && token === request) cards = result;
		} catch (e) {
			if (alive && token === request) loadError = String(e);
		} finally {
			if (alive && token === request) loading = false;
		}
	}

	async function refresh() {
		if (refreshing) return;
		refreshing = true;
		onrefreshingchange?.(true);
		try {
			await getVersions();
			await loadCards();
		} catch (e) {
			showError(t("errors.title"), String(e));
		} finally {
			if (alive) {
				refreshing = false;
				onrefreshingchange?.(false);
			}
		}
	}

	let seenRefreshTick = 0;
	$effect(() => {
		if (refreshTick === seenRefreshTick) return;
		seenRefreshTick = refreshTick;
		void refresh();
	});

	$effect(() => {
		// Recarga las tarjetas cuando cambia el conjunto de instancias.
		void launcherStore.loadedInstances.map((i) => i.uuid).join(",");
		void loadCards();
	});

	function selectCard(card: ContainerCard, toggle = true) {
		if (suppressClick) {
			suppressClick = false;
			return;
		}
		const found = dtoById.get(card.id);
		if (!found) return;
		selectedInstance =
			toggle && selectedInstance?.uuid === found.uuid ? null : found;
	}

	function toggleFavAt(id: string, forceAdd = false) {
		const ids = launcherStore.settings.favorite_instances ?? [];
		launcherStore.settings.favorite_instances = forceAdd
			? [...new Set([...ids, id])]
			: toggleFavorite(ids, id);
		void saveSettings();
	}

	function setFavHover(el: Element | null) {
		const zone = el instanceof HTMLElement ? el : null;
		if (zone === favZoneEl) return;
		favZoneEl?.classList.remove("fav-drop-hover");
		favZoneEl = zone;
		favZoneEl?.classList.add("fav-drop-hover");
	}

	function clearDrag() {
		window.removeEventListener("pointermove", onDragMove);
		window.removeEventListener("pointerup", onDragUp);
		window.removeEventListener("pointercancel", cancelDrag);
		window.removeEventListener("keydown", onDragKey);
		setFavHover(null);
		ghostEl?.remove();
		ghostEl = null;
		pendingDrag = null;
		dragCard = null;
		overId = null;
	}

	function cancelDrag() {
		if (dragCard) suppressClick = true;
		clearDrag();
	}

	function onDragKey(e: KeyboardEvent) {
		if (e.key === "Escape") cancelDrag();
	}

	function onDragMove(e: PointerEvent) {
		if (!pendingDrag) return;
		if (!dragCard) {
			if (
				Math.hypot(
					e.clientX - pendingDrag.x,
					e.clientY - pendingDrag.y,
				) < 6
			)
				return;
			dragCard = cards.find((c) => c.id === pendingDrag?.id) ?? null;
			if (!dragCard) return;
			const rect = pendingDrag.el.getBoundingClientRect();
			ghostEl = pendingDrag.el.cloneNode(true) as HTMLElement;
			ghostEl.setAttribute("aria-hidden", "true");
			Object.assign(ghostEl.style, {
				position: "fixed",
				left: `${e.clientX}px`,
				top: `${e.clientY}px`,
				width: `${rect.width}px`,
				margin: "0",
				zIndex: "999",
				opacity: "0.8",
				pointerEvents: "none",
				transform: "translate(-50%, -50%) scale(0.6)",
			});
			document.body.append(ghostEl);
		}
		if (ghostEl) {
			ghostEl.style.left = `${e.clientX}px`;
			ghostEl.style.top = `${e.clientY}px`;
		}
		const under = document.elementFromPoint(e.clientX, e.clientY);
		const cardEl = under?.closest<HTMLElement>("[data-card-id]");
		overId =
			cardEl && cardEl.dataset.cardId !== dragCard.id
				? (cardEl.dataset.cardId ?? null)
				: null;
		setFavHover(under?.closest("[data-favorites-zone]") ?? null);
	}

	function onDragUp() {
		const dragged = dragCard;
		const target = overId;
		const onFavorites = !!favZoneEl;
		clearDrag();
		if (!dragged) return;
		suppressClick = true;
		setTimeout(() => (suppressClick = false), 0);
		if (onFavorites) {
			toggleFavAt(dragged.id, true);
			return;
		}
		if (target && sortMode === "manual") {
			launcherStore.settings.instance_order = moveItem(
				visible.map((c) => c.id),
				dragged.id,
				target,
			);
			void saveSettings();
		}
	}

	function handleCardPointerDown(e: PointerEvent, id: string) {
		if (e.button !== 0) return;
		if ((e.target as HTMLElement).closest(".star-btn")) return;
		const el = e.currentTarget as HTMLElement;
		pendingDrag = { id, x: e.clientX, y: e.clientY, el };
		try {
			el.setPointerCapture(e.pointerId);
		} catch {
			// Sin captura el drag sigue con los listeners de ventana.
		}
		window.addEventListener("pointermove", onDragMove);
		window.addEventListener("pointerup", onDragUp);
		window.addEventListener("pointercancel", cancelDrag);
		window.addEventListener("keydown", onDragKey);
	}
</script>

<div class="papi-view">
	<section class="center-col" aria-label={t("papiInstances.title")}>
		<div class="toolbar">
			<div class="search-field">
				<Lupa width={16} height={16} />
				<input
					type="search"
					bind:value={queryInput}
					placeholder={t("papiInstances.search")}
					aria-label={t("papiInstances.search")}
				/>
			</div>
			{#if oncloseview}
				<button
					type="button"
					class="view-close"
					onclick={() => {
						selectedInstance = null;
						oncloseview?.();
					}}
					aria-label={t("papiInstances.closeView")}
					title={t("common.close")}
				>
					<Icon name="ui:close" size={16} />
				</button>
			{/if}
			<Select
				bind:value={sortMode}
				label={t("papiInstances.sort")}
				options={[
					{ value: "manual", label: t("papiInstances.sortManual") },
					{ value: "az", label: t("papiInstances.sortAz") },
					{ value: "za", label: t("papiInstances.sortZa") },
					{ value: "recent", label: t("papiInstances.sortRecent") },
					{ value: "oldest", label: t("papiInstances.sortOldest") },
					{
						value: "mostMods",
						label: t("papiInstances.sortMostMods"),
					},
				]}
			/>
		</div>
		{#if loadError}<p class="error" role="alert">{loadError}</p>{/if}
		{#if loading && cards.length === 0}
			<ListSkeleton rows={6} label={t("common.loading")} />
		{:else if cards.length === 0}
			<div class="empty-state">
				<p>{t("papiInstances.empty")}</p>
				<p class="hint">{t("papiInstances.emptyCreateHint")}</p>
			</div>
		{:else if visible.length === 0}
			<p class="hint">{t("papiInstances.noResults")}</p>
		{:else}
			<div class="grid">
				{#each visible as card (card.id)}
					<PapiCard
						{card}
						instance={dtoById.get(card.id) ?? null}
						selected={dto?.uuid === card.id}
						favorite={favoriteIds.has(card.id)}
						dragOver={overId === card.id}
						onselect={() => selectCard(card)}
						ontogglefavorite={() => toggleFavAt(card.id)}
						onpointerdown={handleCardPointerDown}
					/>
				{/each}
			</div>
		{/if}
	</section>

	{#if dto}
		{#key dto.uuid}
			<PapiDetailPanel
				instance={dto}
				card={cards.find((c) => c.id === dto.uuid) ?? null}
				onclose={() => (selectedInstance = null)}
				{onedit}
				{onopenfull}
				onrefresh={() => void loadCards()}
			/>
		{/key}
	{/if}
</div>

{#if dto}
	<ContentWarningsModal instanceId={dto.uuid} />
{/if}

<style>
	.papi-view {
		position: relative;
		z-index: 1;
		display: flex;
		height: 100%;
		min-height: 0;
	}
	.center-col {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 14px;
		padding: 18px;
		box-sizing: border-box;
		overflow-y: auto;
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
	}
	.view-close {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex-shrink: 0;
		width: 40px;
		height: 40px;
		padding: 0;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--surface-input);
		color: var(--text-secondary);
		cursor: pointer;
	}
	.view-close:hover {
		background: var(--surface-hover);
		color: var(--text-primary);
	}
	.view-close:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 1px;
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
	.grid {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 12px;
		align-items: start;
	}
	.empty-state {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 12px;
		padding: 48px 16px;
		color: var(--text-secondary);
	}
	.hint {
		margin: 0;
		color: var(--text-secondary);
		font-size: 0.82rem;
	}
	.error {
		margin: 0;
		color: var(--error, #ef6464);
		font-size: 0.82rem;
		overflow-wrap: anywhere;
	}
</style>
