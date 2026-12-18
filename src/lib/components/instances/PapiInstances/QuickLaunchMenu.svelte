<script lang="ts">
	import { matchesQuery } from "#lib/utils/fuzzySearch.js";
	import { t } from "#lib/i18n/index.js";
	import { launcherStore, showError } from "#lib/state/state.svelte.js";
	import { isLaunching } from "#lib/state/launchProgress.svelte.js";
	import { launchInstance } from "#lib/api/cubicApi.js";
	import { killInst } from "#lib/api/launcherService.js";
	import { InstState, type InstanceDto } from "#lib/types/types.js";
	import Icon from "#lib/icons/Icon.svelte";
	import Lupa from "#lib/icons/Lupa.svelte";
	import InstanceIcon from "#lib/components/instances/InstanceIcon.svelte";
	import LaunchProgress from "#lib/components/ui/LaunchProgress.svelte";

	let {
		selected = null,
		onselect,
		ondownloadversions,
		oncreatecontainer,
	}: {
		selected?: InstanceDto | null;
		onselect?: (instance: InstanceDto) => void;
		ondownloadversions?: () => void;
		oncreatecontainer?: () => void;
	} = $props();

	let open = $state(false);
	let query = $state("");
	let launching = $state(false);
	let rootEl: HTMLElement | undefined = $state();

	const instances = $derived(launcherStore.loadedInstances);
	const favoriteIds = $derived(
		new Set(launcherStore.settings.favorite_instances ?? []),
	);
	// Sin elección explícita: el último contenedor, un favorito o el primero.
	const target = $derived(
		instances.find((i) => i.uuid === selected?.uuid) ??
			instances.find((i) => favoriteIds.has(i.uuid)) ??
			instances[0] ??
			null,
	);
	const running = $derived(
		target?.status === InstState.Started ||
			target?.status === InstState.Starting,
	);
	const targetLaunching = $derived(target ? isLaunching(target.uuid) : false);

	function matches(instance: InstanceDto) {
		return matchesQuery(query, [
			instance.name,
			instance.version,
			instance.loader,
		]);
	}
	const favorites = $derived(
		instances.filter((i) => favoriteIds.has(i.uuid) && matches(i)),
	);
	const all = $derived(instances.filter(matches));

	function loaderLabel(instance: InstanceDto) {
		return (
			instance.loader.charAt(0).toUpperCase() + instance.loader.slice(1)
		);
	}

	function pick(instance: InstanceDto) {
		onselect?.(instance);
		open = false;
		query = "";
	}

	async function handlePlay() {
		if (!target || launching) return;
		open = false;
		launching = true;
		try {
			if (running) await killInst(target.uuid);
			else await launchInstance(target);
		} catch (e) {
			showError(t("errors.title"), String(e));
		} finally {
			launching = false;
		}
	}

	$effect(() => {
		if (!open) return;
		function onPointerDown(e: PointerEvent) {
			if (rootEl && !rootEl.contains(e.target as Node)) open = false;
		}
		function onKeyDown(e: KeyboardEvent) {
			if (e.key === "Escape") open = false;
		}
		window.addEventListener("pointerdown", onPointerDown);
		window.addEventListener("keydown", onKeyDown);
		return () => {
			window.removeEventListener("pointerdown", onPointerDown);
			window.removeEventListener("keydown", onKeyDown);
		};
	});
</script>

<div class="quick-launch" bind:this={rootEl}>
	<div class="trigger-wrap">
		{#if open}
			<div
				class="quick-list"
				role="listbox"
				aria-label={t("quickLaunch.selectContainer")}
			>
				<div class="search-row">
					<div class="quick-search">
						<Lupa width={14} height={14} />
						<input
							type="search"
							bind:value={query}
							placeholder={t("papiInstances.search")}
							aria-label={t("papiInstances.search")}
						/>
					</div>
					<button
						type="button"
						class="quick-download"
						onclick={() => {
							open = false;
							ondownloadversions?.();
						}}
						aria-label={t("versionDownloader.title")}
						title={t("versionDownloader.title")}
					>
						<Icon name="ui:download" size={16} />
					</button>
					<button
						type="button"
						class="quick-download"
						onclick={() => {
							open = false;
							oncreatecontainer?.();
						}}
						aria-label={t("sidebar.createInstance")}
						title={t("sidebar.createInstance")}
					>
						<Icon name="nav:create" size={16} />
					</button>
				</div>
				{#if instances.length === 0}
					<p class="quick-hint">{t("papiInstances.empty")}</p>
				{:else if all.length === 0}
					<p class="quick-hint">{t("papiInstances.noResults")}</p>
				{:else}
					{#if favorites.length > 0}
						<p class="group-label">
							★ {t("papiInstances.favorites")}
						</p>
						{#each favorites as instance (instance.uuid)}
							<button
								type="button"
								class="quick-row"
								class:active={target?.uuid === instance.uuid}
								role="option"
								aria-selected={target?.uuid === instance.uuid}
								onclick={() => pick(instance)}
							>
								<InstanceIcon {instance} size={24} />
								<span class="row-copy">
									<span class="row-name">{instance.name}</span
									>
									<span class="row-sub">
										{instance.version} · {loaderLabel(
											instance,
										)}
									</span>
								</span>
							</button>
						{/each}
					{/if}
					<p class="group-label">{t("quickLaunch.allContainers")}</p>
					{#each all as instance (instance.uuid)}
						<button
							type="button"
							class="quick-row"
							class:active={target?.uuid === instance.uuid}
							role="option"
							aria-selected={target?.uuid === instance.uuid}
							onclick={() => pick(instance)}
						>
							<InstanceIcon {instance} size={24} />
							<span class="row-copy">
								<span class="row-name">{instance.name}</span>
								<span class="row-sub">
									{instance.version} · {loaderLabel(instance)}
								</span>
							</span>
						</button>
					{/each}
				{/if}
			</div>
		{/if}
		<button
			type="button"
			class="quick-trigger"
			aria-expanded={open}
			aria-haspopup="listbox"
			onclick={() => (open = !open)}
		>
			<span class="trigger-name">
				{target?.name ?? t("quickLaunch.selectContainer")}
			</span>
			<Icon name="ui:chevron-down" size={16} />
		</button>
	</div>
	<button
		type="button"
		class="btn-primary quick-play"
		disabled={!target || (!running && (launching || targetLaunching))}
		onclick={() => void handlePlay()}
	>
		<Icon
			name={running || targetLaunching ? "ui:stop" : "ui:play"}
			size={14}
		/>
		{running ? t("papiInstances.stop") : t("papiInstances.play")}
	</button>
	<LaunchProgress instanceId={target?.uuid ?? ""} />
</div>

<style>
	.quick-launch {
		position: absolute;
		right: 24px;
		bottom: 24px;
		z-index: 6;
		width: min(320px, calc(100% - 48px));
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.trigger-wrap {
		position: relative;
	}
	.quick-trigger {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		width: 100%;
		min-height: 44px;
		padding: 0 12px;
		font: inherit;
		font-size: 0.85rem;
		color: var(--text-primary);
		background: var(--bg-card);
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		cursor: pointer;
	}
	.quick-trigger:hover {
		background: var(--bg-item-active);
	}
	.quick-trigger:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.trigger-name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.quick-list {
		position: absolute;
		left: 0;
		right: 0;
		bottom: calc(100% + 10px);
		max-height: min(380px, 60vh);
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		gap: 6px;
		padding: 10px;
		background: var(--bg-card);
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		box-shadow: var(--shadow-floating);
	}
	.search-row {
		display: flex;
		gap: 8px;
	}
	.quick-search {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		gap: 8px;
		min-height: 38px;
		padding: 0 10px;
		background: var(--surface-input);
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		color: var(--text-tertiary);
	}
	.quick-search input {
		flex: 1;
		min-width: 0;
		padding: 8px 0;
		border: none;
		background: transparent;
		outline: none;
		font: inherit;
		font-size: 0.82rem;
		color: var(--text-primary);
	}
	.quick-download {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		flex-shrink: 0;
		width: 38px;
		height: 38px;
		padding: 0;
		font: inherit;
		color: var(--text-secondary);
		background: var(--surface-input);
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		cursor: pointer;
	}
	.quick-download:hover {
		background: var(--surface-hover);
		color: var(--text-primary);
	}
	.quick-download:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 1px;
	}
	.group-label {
		margin: 4px 2px 0;
		font-size: 0.72rem;
		font-weight: 600;
		letter-spacing: 0.08em;
		text-transform: uppercase;
		color: var(--text-secondary);
	}
	.quick-hint {
		margin: 4px 2px;
		font-size: 0.82rem;
		color: var(--text-secondary);
	}
	.quick-row {
		display: flex;
		align-items: center;
		gap: 10px;
		width: 100%;
		padding: 8px;
		font: inherit;
		text-align: left;
		color: var(--text-primary);
		background: transparent;
		border: 1px solid transparent;
		border-radius: var(--border-radius-sm);
		cursor: pointer;
	}
	.quick-row:hover {
		background: var(--surface-hover);
	}
	.quick-row.active {
		background: var(--bg-item-active);
		border-color: var(--border);
	}
	.row-copy {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.row-name {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		font-size: 0.85rem;
		font-weight: 600;
	}
	.row-sub {
		font-size: 0.75rem;
		color: var(--text-secondary);
	}
	.quick-play {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 8px;
		min-height: 44px;
		font: inherit;
		font-size: 0.9rem;
		font-weight: 600;
	}
</style>
