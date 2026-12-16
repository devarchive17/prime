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
	import ModpackUpdateModal from "./ModpackUpdateModal.svelte";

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

	const chipTitle = $derived(
		pack
			? `${pack.name} · ${pack.version} · ${t("modpack.installationVersion")}: ${pack.game_version} · ${pack.source}`
			: "",
	);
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
		<h3>
			<Icon name="instance:puzzle" size={16} />
			{t("modpack.title")}
		</h3>
		{#if loading && !pack}
			<span class="pack-spinner" aria-hidden="true"></span>
		{/if}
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
			<div class="pack-info" title={chipTitle}>
				<strong class="pack-name">{pack.name}</strong>
				<span class="pack-meta">
					{pack.version} · {t("modpack.installationVersion")}: {pack.game_version}
					·
					{pack.source}
				</span>
				<span class="lock-state">
					<span class="lock-dot" class:locked={pack.locked}></span>
					{t(pack.locked ? "modpack.locked" : "modpack.unlocked")}
				</span>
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
					class="btn-secondary pack-btn"
					title={lockLabel}
					aria-label={lockLabel}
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
						disabled={busy || changing || restoring || loading}
						onclick={restoreInventory}
					>
						<Icon name="ui:download" size={14} />
						{t("modpack.restoreInventory")}
					</button>
				{/if}
			</div>
			{#if changingStatus}
				<p class="pack-status" role="status">{changingStatus}</p>
			{/if}
		{/if}
	</section>
{/if}
{#if updateOpen && pack}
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
	.pack-block h3 {
		margin: 0 0 8px;
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 0.95rem;
	}
	.pack-row {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.pack-info {
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 0;
		margin-bottom: 8px;
		font-size: 0.8rem;
		color: var(--text-secondary);
	}
	.pack-meta {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.pack-hint {
		margin: 0;
		font-size: 0.75rem;
		color: var(--text-tertiary);
	}
	.pack-status {
		margin: 8px 0 0;
		font-size: 0.8rem;
		color: var(--text-secondary);
	}
	.lock-state {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.pack-actions {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.pack-btn {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.pack-btn.warn {
		color: var(--color-error);
	}
	.pack-name {
		min-width: 0;
		color: var(--text-primary);
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.lock-dot {
		width: 6px;
		height: 6px;
		flex-shrink: 0;
		border-radius: 50%;
		background: var(--text-tertiary);
	}
	.lock-dot.locked {
		background: var(--accent);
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
	@keyframes pack-spin {
		to {
			transform: rotate(360deg);
		}
	}
</style>
