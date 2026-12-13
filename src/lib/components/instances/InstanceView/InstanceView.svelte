<script lang="ts">
	import type MarketComponent from "../Market/Market.svelte";
	import { InstState, type InstanceDto } from "#lib/types/types.js";
	import { launchInstance } from "#lib/api/cubicApi.js";
	import { t } from "#lib/i18n/index.js";
	import { launcherStore, showError } from "#lib/state/state.svelte.js";
	import { lazyComponent } from "#lib/utils/lazyComponent.svelte.js";
	import { untrack } from "svelte";
	import { fade } from "svelte/transition";
	import { killInst } from "#lib/api/launcherService.js";
	import ContentWarningsModal from "./ContentWarningsModal.svelte";
	import { isVersionDownloading } from "#lib/state/downloadState.svelte.js";
	import {
		downloads,
		getOverallPct,
	} from "#lib/state/downloadQueueState.svelte.js";
	import InstanceHeader from "./InstanceHeader.svelte";
	import InstanceModpack from "./InstanceModpack.svelte";
	import ListSkeleton from "#lib/components/ui/ListSkeleton.svelte";
	import PanelSkeleton from "#lib/components/ui/PanelSkeleton.svelte";
	import MarketCatalogSkeleton from "#lib/components/market/MarketCatalogSkeleton.svelte";

	let {
		selectedInstance,
		initialSection = "detalles",
		compatibleWithName = null,
		oncreatecontainer,
		onback = undefined,
		initialMarketSource = null,
	}: {
		selectedInstance: InstanceDto;
		initialSection?: string;
		compatibleWithName?: string | null;
		oncreatecontainer?: () => void;
		onback?: () => void;
		initialMarketSource?: string | null;
	} = $props();
	// The store entry is the live copy; the prop can be a snapshot taken before
	// a launch (stale status, playtime and icon).
	const instance = $derived(
		launcherStore.loadedInstances.find(
			(i) => i.uuid === selectedInstance.uuid,
		) ?? selectedInstance,
	);
	let activeSection = $state(untrack(() => initialSection));
	let tabContentEl: HTMLDivElement | undefined = $state();

	$effect.pre(() => {
		if (activeSection === "detalles" && tabContentEl) {
			tabContentEl.scrollTop = 0;
		}
	});
	let bannerState = $derived.by(() => {
		if (instance.status === InstState.Started) return "Started";
		if (instance.status === InstState.Off) return "Idle";
		if (instance.status === InstState.Error) return "Error";
		if (instance.status === InstState.Starting) return "Starting";
		return "Idle";
	});
	const loaderLower = $derived(instance.loader.toLowerCase());
	// Disable Market (mods browser) for Vanilla and OptiFine; allow for others.
	const supportsMods = $derived(
		loaderLower !== "vanilla" && loaderLower !== "optifine",
	);
	// Shaders/resources are allowed for all non-Vanilla loaders, including OptiFine.
	const supportsShaders = $derived(loaderLower !== "vanilla");
	const modpackDownloadId = $derived(`modpack-${instance.uuid}`);
	const downloadKind = $derived(
		isVersionDownloading(modpackDownloadId)
			? "mods"
			: isVersionDownloading(instance.version)
				? "version"
				: null,
	);
	const downloadProgress = $derived.by(() => {
		const item = downloads.get(
			downloadKind === "mods" ? modpackDownloadId : instance.version,
		);
		return item ? Math.min(100, Math.max(0, getOverallPct(item))) : 0;
	});

	$effect(() => {
		if (activeSection === "market" && !supportsMods) {
			activeSection = "detalles";
		}
		if (activeSection === "shaderpacks" && !supportsShaders) {
			activeSection = "detalles";
		}
	});

	const marketContentType = $derived(
		activeSection === "market"
			? "mods"
			: activeSection === "resources"
				? "resourcepacks"
				: activeSection === "shaderpacks"
					? "shaderpacks"
					: null,
	);

	function handlePanelError(error: unknown) {
		activeSection = "detalles";
		showError(t("errors.title"), String(error));
	}

	const worldsPanel = lazyComponent(
		() => import("../WorldsTab.svelte"),
		() => activeSection === "worlds",
		handlePanelError,
	);
	const WorldsTab = $derived(worldsPanel.component);

	const serversPanel = lazyComponent(
		() => import("../ServersTab.svelte"),
		() => activeSection === "servers",
		handlePanelError,
	);
	const ServersTab = $derived(serversPanel.component);

	const screenshotsPanel = lazyComponent(
		() => import("../ScreenshotsTab.svelte"),
		() => activeSection === "screenshots",
		handlePanelError,
	);
	const ScreenshotsTab = $derived(screenshotsPanel.component);

	// Lazily loaded panels keep their loaded module across instances, but a new
	// callback per instance would remount every view on each sidebar click.
	let marketComponent = $state.raw<typeof MarketComponent | null>(null);
	let marketRequested = false;
	const Market = $derived.by(() => {
		if (!marketRequested && marketContentType !== null) {
			marketRequested = true;
			void import("../Market/Market.svelte").then(
				(module) => {
					marketComponent = module.default;
				},
				(error: unknown) => {
					marketRequested = false;
					handlePanelError(error);
				},
			);
		}
		return marketComponent;
	});

	const diagnosticsPanel = lazyComponent(
		() => import("./InstanceDiagnostics.svelte"),
		() => activeSection === "diagnostics",
		handlePanelError,
	);
	const InstanceDiagnostics = $derived(diagnosticsPanel.component);

	function openMods() {
		activeSection = supportsMods ? "market" : "screenshots";
	}

	function openWorlds() {
		activeSection = "worlds";
	}

	function handlePlay() {
		if (bannerState === "Started") {
			killInst(instance.uuid);
		} else if (!downloadKind) {
			launchInstance(instance);
		}
	}
</script>

<div class="instance-view">
	<InstanceHeader
		{instance}
		{bannerState}
		{downloadKind}
		{downloadProgress}
		bind:activeSection
		onPlay={handlePlay}
		{onback}
	>
		{#snippet modpack()}
			{#key instance.uuid}
				<InstanceModpack
					id={instance.uuid}
					busy={bannerState === "Started" ||
						bannerState === "Starting" ||
						!!downloadKind}
				/>
			{/key}
		{/snippet}
	</InstanceHeader>

	<div
		class="tab-content"
		class:gallery={activeSection === "screenshots"}
		bind:this={tabContentEl}
	>
		{#if activeSection === "detalles"}
			<div class="details-section" in:fade={{ duration: 400 }}></div>
		{:else}
			<div class="subview-section" in:fade={{ duration: 400 }}>
				{#if marketContentType}
					{#if compatibleWithName}
						<p class="compatible-with" role="status">
							{t("sidebar.compatibleWith", {
								name: compatibleWithName,
							})}
						</p>
					{/if}
					{#key `${instance.uuid}:${marketContentType}`}
						{#if Market}
							<Market
								{instance}
								contentType={marketContentType}
								{oncreatecontainer}
								initialSource={initialMarketSource}
							/>
						{:else}
							<div class="fallback-panel">
								<MarketCatalogSkeleton />
							</div>
						{/if}
					{/key}
				{:else if activeSection === "worlds"}
					{#key instance.uuid}
						{#if WorldsTab}<WorldsTab {instance} />{:else}
							<div class="fallback-panel">
								<ListSkeleton
									rows={6}
									label={t("worlds.loading")}
									actionCount={8}
								/>
							</div>
						{/if}
					{/key}
				{:else if activeSection === "servers"}
					{#key instance.uuid}
						{#if ServersTab}<ServersTab {instance} />{:else}
							<div class="fallback-panel">
								<ListSkeleton
									rows={6}
									label={t("servers.loading")}
									actionCount={5}
									wideFirstAction
								/>
							</div>
						{/if}
					{/key}
				{:else if activeSection === "diagnostics"}
					{#key instance.uuid}
						{#if InstanceDiagnostics}
							<InstanceDiagnostics
								{instance}
								active={activeSection === "diagnostics"}
								onopenmods={openMods}
								onopenworlds={openWorlds}
							/>
						{:else}
							<div class="fallback-panel">
								<ListSkeleton
									rows={4}
									label={t("diagnostics.loading")}
								/>
							</div>
						{/if}
					{/key}
				{:else if activeSection === "screenshots"}
					{#if ScreenshotsTab}
						<ScreenshotsTab {instance} />
					{:else}
						<div class="fallback-panel">
							<PanelSkeleton
								variant="tiles"
								rows={9}
								label={t("common.loading")}
							/>
						</div>
					{/if}
				{/if}
			</div>
		{/if}
	</div>
</div>

<ContentWarningsModal instanceId={instance.uuid} />

<style>
	.instance-view {
		position: relative;
		display: flex;
		flex-direction: column;
		flex: 1;
		min-height: 0;
	}

	.tab-content {
		flex: 1;
		padding: 24px;
		overflow-y: auto;
		scrollbar-gutter: stable;
		position: relative;
	}

	.compatible-with {
		margin: 0 0 12px;
		font-size: 0.82rem;
		color: var(--text-secondary);
	}

	.tab-content.gallery {
		display: flex;
		flex-direction: column;
		min-height: 0;
		overflow: hidden;
	}
	.gallery .subview-section {
		display: flex;
		flex: 1;
		min-height: 0;
	}

	.fallback-panel {
		flex: 1;
		min-width: 0;
		min-height: 0;
		overflow: hidden;
	}

	@media (max-width: 700px) {
		.tab-content {
			padding: 16px;
		}
	}

	@media (max-width: 400px) {
		.tab-content {
			padding: 12px;
		}
	}
</style>
