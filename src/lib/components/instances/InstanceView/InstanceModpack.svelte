<script lang="ts">
	import { onDestroy } from "svelte";
	import {
		getInstanceModpack,
		setModpackLocked,
		restoreModpackInventory,
		type PackSummary,
	} from "#lib/api/modpackApi.js";
	import {
		onAppEvent,
		refreshInstanceMods,
		registerModsRefreshCallback,
	} from "#lib/api/launcherService.js";
	import { showErrorParsed, showSuccess } from "#lib/state/state.svelte.js";
	import { t } from "#lib/i18n/index.js";
	import Icon from "#lib/icons/Icon.svelte";
	import {
		acceptPackAdoptProgress,
		runPackLock,
		type PackLockState,
	} from "#lib/utils/packLock.js";
	import { LOADER_LABELS, parseVersionId } from "#lib/utils/versionUtils.js";
	import { lazyComponent } from "#lib/utils/lazyComponent.svelte.js";

	let {
		id,
		busy = false,
		oncontentrefresh,
		onlockedchange,
	}: {
		id: string;
		busy?: boolean;
		oncontentrefresh?: () => void;
		onlockedchange?: (locked: boolean) => void;
	} = $props();
	let pack = $state<PackSummary | null>(null);
	let loading = $state(true);
	let restoring = $state(false);
	let lock = $state<PackLockState>({ phase: "idle", progress: null });
	const changing = $derived(lock.phase !== "idle");
	let error = $state("");
	let updateOpen = $state(false);
	let reloadPending = $state(false);
	let generation = 0;
	let disposed = false;

	const updatePanel = lazyComponent(
		() => import("./ModpackUpdateModal.svelte"),
		() => updateOpen && pack !== null,
		(error) => {
			updateOpen = false;
			showErrorParsed(error);
		},
	);
	const ModpackUpdateModal = $derived(updatePanel.component);

	function preloadUpdateModal() {
		void import("./ModpackUpdateModal.svelte").catch(() => {});
	}
	onDestroy(() => {
		disposed = true;
		generation++;
	});

	function portal(el: HTMLElement) {
		document.body.appendChild(el);
		return {
			destroy() {
				el.remove();
			},
		};
	}

	async function load(instanceId: string) {
		const request = ++generation;
		loading = true;
		error = "";
		try {
			const result = await getInstanceModpack(instanceId);
			if (!disposed && request === generation) {
				pack = result;
				onlockedchange?.(result?.locked === true);
			}
		} catch (e) {
			if (!disposed && request === generation) error = String(e);
		} finally {
			if (!disposed && request === generation) loading = false;
		}
	}
	$effect(() => {
		const instanceId = id;
		pack = null;
		updateOpen = false;
		void load(instanceId);
		const unregisterRefresh = registerModsRefreshCallback(
			instanceId,
			() => {
				if (changing || restoring || updateOpen) reloadPending = true;
				else void load(instanceId);
			},
		);
		const unregisterProgress = onAppEvent(
			"PackAdoptProgress",
			(payload) => {
				acceptPackAdoptProgress(
					lock,
					instanceId,
					payload.data as
						| { id?: string; current?: number; total?: number }
						| undefined,
				);
			},
		);
		return () => {
			unregisterRefresh();
			unregisterProgress();
		};
	});
	$effect(() => {
		if (reloadPending && !changing && !restoring && !updateOpen) {
			reloadPending = false;
			void load(id);
		}
	});

	async function toggleLock() {
		if (!pack || busy || changing) return;
		const instanceId = id;
		const target = !pack.locked;
		error = "";
		const outcome = await runPackLock(lock, target, () =>
			setModpackLocked(instanceId, target),
		);
		if (disposed || instanceId !== id) return;
		if (!outcome.ok) {
			error = String(outcome.error);
			showErrorParsed(outcome.error);
			return;
		}
		pack = outcome.pack;
		onlockedchange?.(outcome.pack.locked);
		showSuccess(
			t(target ? "modpack.locked" : "modpack.unlocked"),
			t(target ? "modpack.lockDone" : "modpack.unlockDone"),
		);
		oncontentrefresh?.();
	}

	async function restoreInventory() {
		if (
			!pack?.needs_inventory ||
			busy ||
			changing ||
			restoring ||
			loading ||
			disposed
		)
			return;
		const instanceId = id;
		const request = ++generation;
		restoring = true;
		error = "";
		try {
			const result = await restoreModpackInventory(instanceId);
			refreshInstanceMods(instanceId);
			oncontentrefresh?.();
			if (!disposed && request === generation) {
				pack = result;
				onlockedchange?.(result.locked);
			}
		} catch (e) {
			if (!disposed && request === generation) error = String(e);
		} finally {
			if (!disposed && request === generation) restoring = false;
		}
	}

	const packChips = $derived.by(() => {
		if (!pack) return [];
		const parsed = parseVersionId(pack.game_version);
		const candidates = [
			pack.version.trim(),
			parsed.loaderVersion
				? `${LOADER_LABELS[parsed.loader]} ${parsed.loaderVersion}`.trim()
				: "",
			parsed.mcVersion.trim()
				? `Minecraft ${parsed.mcVersion.trim()}`
				: "",
		];
		const chips: string[] = [];
		for (const chip of candidates) {
			if (chip && !chips.includes(chip)) chips.push(chip);
		}
		return chips;
	});
	const lockLabel = $derived(
		pack ? t(pack.locked ? "modpack.unlock" : "modpack.lock") : "",
	);
	const changingStatus = $derived.by(() => {
		switch (lock.phase) {
			case "locking":
				return t("modpack.locking");
			case "unlocking":
				return lock.progress
					? `${t("modpack.preparing")} (${lock.progress.current}/${lock.progress.total})`
					: t("modpack.preparing");
			case "saving":
				return t("modpack.saving");
			default:
				return "";
		}
	});
</script>

{#if loading || error || pack}
	<section
		class="pack-block"
		aria-label={t("modpack.title")}
		aria-busy={loading || changing || restoring}
	>
		<header class="pack-head">
			<h3>
				<Icon name="instance:puzzle" size={16} />
				{t("modpack.title")}
			</h3>
			{#if pack}
				<span
					class="pack-pill"
					class:locked={pack.locked}
					aria-label={t(
						pack.locked ? "modpack.locked" : "modpack.unlocked",
					)}
				>
					<Icon
						name={pack.locked ? "ui:lock" : "nav:pencil"}
						size={12}
					/>
					{t(pack.locked ? "modpack.locked" : "modpack.unlocked")}
				</span>
			{:else if loading}
				<span class="pack-spinner" aria-hidden="true"></span>
			{/if}
		</header>
		{#if error}
			<div class="pack-row">
				<span class="pack-error" role="alert" title={error}
					>{error}</span
				>
				<button
					type="button"
					class="chip-btn warn"
					title={t("modpack.retry")}
					aria-label={t("modpack.retry")}
					disabled={loading || changing || restoring}
					onclick={() => load(id)}
				>
					<Icon name="ui:refresh" size={14} />
				</button>
			</div>
		{/if}
		{#if pack}
			<div class="pack-info">
				<strong class="pack-name" title={pack.name}>{pack.name}</strong>
				{#if packChips.length}
					<ul class="pack-chips">
						{#each packChips as chip (chip)}
							<li class="pack-chip" title={chip}>{chip}</li>
						{/each}
					</ul>
				{/if}
				<p class="pack-hint">
					{t(
						pack.locked
							? "modpack.lockedHint"
							: "modpack.unlockedHint",
					)}
				</p>
			</div>
			<div class="pack-actions">
				<button
					type="button"
					class="btn-primary pack-btn pack-btn-main"
					title={lockLabel}
					aria-label={lockLabel}
					aria-busy={changing}
					disabled={busy || changing || restoring || loading}
					onclick={toggleLock}
				>
					{#if changing}
						<span class="pack-spinner" aria-hidden="true"></span>
					{:else}
						<Icon
							name={pack.locked ? "ui:lock" : "ui:unlock"}
							size={14}
						/>
					{/if}
					{lockLabel}
				</button>
				<button
					type="button"
					class="btn-secondary pack-btn"
					title={t("modpack.update")}
					aria-label={t("modpack.update")}
					disabled={busy || changing || restoring || loading}
					onpointerenter={preloadUpdateModal}
					onfocus={preloadUpdateModal}
					onclick={() => (updateOpen = true)}
				>
					<Icon name="ui:refresh" size={14} />
					{t("modpack.update")}
				</button>
				{#if pack.needs_inventory}
					<button
						type="button"
						class="btn-secondary pack-btn warn"
						title={t("modpack.needsInventory")}
						aria-label={t("modpack.restoreInventory")}
						aria-busy={restoring}
						disabled={busy || changing || restoring || loading}
						onclick={restoreInventory}
					>
						<Icon name="ui:download" size={14} />
						{t("modpack.restoreInventory")}
					</button>
				{/if}
			</div>
			<p class="pack-status" role="status">{changingStatus}</p>
		{/if}
	</section>
{/if}
{#if updateOpen && pack && ModpackUpdateModal}
	<div use:portal>
		<ModpackUpdateModal
			bind:open={updateOpen}
			{id}
			{pack}
			{busy}
			onupdated={() => load(id)}
		/>
	</div>
{/if}

<style>
	.pack-head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: 6px 8px;
		margin-bottom: 8px;
	}
	.pack-head h3 {
		margin: 0;
		display: inline-flex;
		align-items: center;
		gap: 6px;
		flex: 0 0 auto;
		font-size: 0.95rem;
	}
	.pack-pill {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		max-width: 100%;
		padding: 2px 8px;
		border: 1px solid var(--border);
		border-radius: 999px;
		background: var(--bg-card);
		color: var(--text-secondary);
		font-size: 0.7rem;
		font-weight: var(--font-weight-medium);
		line-height: 1.5;
	}
	.pack-pill.locked {
		border-color: rgba(var(--color-success-rgb), 0.35);
		background: rgba(var(--color-success-rgb), 0.12);
		color: var(--color-success);
	}
	.pack-row {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.pack-info {
		display: flex;
		flex-direction: column;
		gap: 4px;
		min-width: 0;
		margin-bottom: 8px;
		font-size: 0.8rem;
		color: var(--text-secondary);
	}
	.pack-name {
		min-width: 0;
		color: var(--text-primary);
		font-weight: var(--font-weight-bold);
		overflow-wrap: anywhere;
	}
	.pack-chips {
		display: flex;
		flex-wrap: wrap;
		gap: 4px;
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.pack-chip {
		max-width: 100%;
		padding: 1px 8px;
		border: 1px solid var(--border);
		border-radius: 999px;
		background: var(--bg-card);
		color: var(--text-secondary);
		font-size: 0.7rem;
		line-height: 1.5;
		overflow-wrap: anywhere;
	}
	.pack-hint {
		margin: 0;
		font-size: 0.75rem;
		line-height: 1.35;
		color: var(--text-tertiary);
	}
	.pack-status {
		margin: 6px 0 0;
		min-height: 1.2rem;
		display: flex;
		align-items: center;
		font-size: 0.8rem;
		line-height: 1.2rem;
		color: var(--text-secondary);
	}
	.pack-actions {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.pack-btn {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 6px;
		flex: 1 1 150px;
		box-sizing: border-box;
		height: 36px;
		padding: 0 12px;
		font-size: 0.8rem;
		white-space: nowrap;
	}
	.pack-btn-main {
		flex-grow: 2;
		font-weight: var(--font-weight-bold);
	}
	.pack-btn.warn {
		color: var(--color-error);
	}
	.pack-error {
		min-width: 0;
		max-width: 220px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		color: var(--color-error);
		font-size: 0.7rem;
	}
	.chip-btn {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 26px;
		height: 26px;
		flex-shrink: 0;
		padding: 0;
		border: 1px solid var(--border);
		border-radius: 6px;
		background: transparent;
		color: var(--text-tertiary);
		cursor: pointer;
		transition:
			background 0.15s,
			color 0.15s,
			border-color 0.15s;
	}
	.chip-btn:hover:not(:disabled) {
		background: var(--bg-card);
		color: var(--text-primary);
		border-color: var(--text-tertiary);
	}
	.chip-btn:disabled {
		opacity: 0.5;
		cursor: not-allowed;
	}
	.chip-btn.warn {
		color: var(--color-error);
		border-color: rgba(var(--color-error-rgb), 0.35);
	}
	.pack-spinner {
		width: 14px;
		height: 14px;
		flex-shrink: 0;
		border-radius: 50%;
		border: 2px solid var(--border);
		border-top-color: var(--accent);
		animation: pack-spin 0.8s linear infinite;
	}
	.pack-btn-main .pack-spinner {
		border-color: color-mix(in srgb, currentColor 30%, transparent);
		border-top-color: currentColor;
	}
	@keyframes pack-spin {
		to {
			transform: rotate(360deg);
		}
	}
</style>
