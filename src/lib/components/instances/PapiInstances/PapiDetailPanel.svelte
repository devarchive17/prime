<script lang="ts">
	import { onDestroy, untrack } from "svelte";
	import { invoke } from "@tauri-apps/api/core";
	import { t } from "#lib/i18n/index.js";
	import { InstState, type InstanceDto } from "#lib/types/types.js";
	import { launcherStore, showError } from "#lib/state/state.svelte.js";
	import { isLaunching } from "#lib/state/launchProgress.svelte.js";
	import { launchInstance, openInstanceDir } from "#lib/api/cubicApi.js";
	import {
		deleteInst,
		killInst,
		renameInst,
		saveSettings,
	} from "#lib/api/launcherService.js";
	import {
		setInstanceDescription,
		type ContainerCard,
	} from "#lib/api/papiInstances.js";
	import Icon from "#lib/icons/Icon.svelte";
	import { getLoaderLogo } from "#lib/icons/logos.js";
	import ImageIcon from "#lib/icons/ImageIcon.svelte";
	import ChevronRightIcon from "#lib/icons/ChevronRightIcon.svelte";
	import InstanceIcon from "#lib/components/instances/InstanceIcon.svelte";
	import DeleteInstanceModal from "#lib/components/layout/Sidebar/DeleteInstanceModal.svelte";
	import ContentTab from "#lib/components/instances/InstanceView/ContentTab.svelte";
	import InstanceModpack from "#lib/components/instances/InstanceView/InstanceModpack.svelte";
	import LaunchProgress from "#lib/components/ui/LaunchProgress.svelte";
	import ChangeVersionDialog from "./ChangeVersionDialog.svelte";
	import ContainerTransferDialog from "./ContainerTransferDialog.svelte";
	import { lazyComponent } from "#lib/utils/lazyComponent.svelte.js";
	import {
		formatDate,
		minecraftVersion,
		withoutInstance,
	} from "#lib/utils/papiInstances.js";
	import { formatPlaytime, hasPlaytime } from "#lib/utils/playtime.js";

	let {
		instance,
		card,
		onclose,
		onedit,
		onopenfull,
		onrefresh,
	}: {
		instance: InstanceDto;
		card: ContainerCard | null;
		onclose: () => void;
		onedit: (instance: InstanceDto) => void;
		onopenfull: (
			instance: InstanceDto,
			target?: { section: string; source: "local" },
		) => void;
		onrefresh: () => void;
	} = $props();

	let closing = $state(false);
	let closeTimer: ReturnType<typeof setTimeout> | undefined;
	let deleteOpen = $state(false);
	let changeVersionOpen = $state(false);
	let transferOpen = $state(false);
	let transferMode = $state<"import" | "export">("import");
	let mrpackOpen = $state(false);
	// Al montarse recorre los archivos del contenedor: solo si se va a exportar.
	const mrpackPanel = lazyComponent(
		() => import("#lib/components/layout/Sidebar/MrpackExportModal.svelte"),
		() => mrpackOpen,
		(error) => {
			mrpackOpen = false;
			showError(t("errors.title"), String(error));
		},
	);
	const MrpackExportModal = $derived(mrpackPanel.component);
	let contentRefresh = $state(0);
	let packLocked = $state(false);
	let draftName = $state(untrack(() => instance.name));
	let draftDescription = $state(untrack(() => card?.description ?? ""));
	let syncedFor = "";

	const running = $derived(
		instance.status === InstState.Started ||
			instance.status === InstState.Starting,
	);
	const launching = $derived(isLaunching(instance.uuid));
	const sectionByKind: Record<string, string> = {
		mod: "market",
		resourcepack: "resources",
		shaderpack: "shaderpacks",
		world: "worlds",
		unknown: "detalles",
	};
	const loaderLabel = $derived(
		instance.loader.charAt(0).toUpperCase() + instance.loader.slice(1),
	);
	const loaderIcon = $derived(getLoaderLogo(instance.loader));
	const playtimeLabel = $derived(
		formatPlaytime(instance.playtime_seconds, t),
	);

	$effect(() => {
		if (card && card.id !== syncedFor) {
			syncedFor = card.id;
			draftDescription = card.description;
		}
	});

	onDestroy(() => clearTimeout(closeTimer));

	function close() {
		if (closing) return;
		closing = true;
		closeTimer = setTimeout(onclose, 150);
	}

	async function handlePlay() {
		if (running) {
			await killInst(instance.uuid);
		} else {
			await launchInstance(instance);
		}
	}

	async function handleOpenLogs() {
		try {
			await invoke("open_log_window", {
				instanceId: instance.uuid,
				instanceName: instance.name,
			});
		} catch (e) {
			showError(t("errors.title"), String(e));
		}
	}

	async function handleOpenFolder() {
		try {
			await openInstanceDir(instance.uuid);
		} catch (e) {
			showError(t("errors.title"), String(e));
		}
	}

	async function confirmDelete() {
		const ok = await deleteInst(instance.uuid);
		deleteOpen = false;
		if (ok) {
			launcherStore.settings.favorite_instances = withoutInstance(
				launcherStore.settings.favorite_instances ?? [],
				instance.uuid,
			);
			void saveSettings();
			onclose();
			onrefresh();
		}
	}

	async function saveName() {
		const name = draftName.trim();
		if (!name || name === instance.name) return;
		await renameInst(instance.uuid, name);
		onrefresh();
	}

	async function saveDescription() {
		try {
			await setInstanceDescription(instance.uuid, draftDescription);
			onrefresh();
		} catch (e) {
			showError(t("errors.title"), String(e));
		}
	}
</script>

<aside class="detail-panel" class:closing aria-label={instance.name}>
	<div class="panel-head">
		<InstanceIcon {instance} size={32} />
		<h2 class="panel-name" title={instance.name}>{instance.name}</h2>
		<button
			type="button"
			class="panel-close"
			onclick={close}
			aria-label={t("papiInstances.closePanel")}
			title={t("common.close")}
		>
			<Icon name="ui:close" size={16} />
		</button>
	</div>

	<LaunchProgress instanceId={instance.uuid} />

	<div class="panel-actions">
		<button
			type="button"
			class="btn-primary"
			disabled={launching && !running}
			onclick={() => void handlePlay()}
		>
			<Icon
				name={running || launching ? "ui:stop" : "ui:play"}
				size={14}
			/>
			{running ? t("papiInstances.stop") : t("papiInstances.play")}
		</button>
		<button
			type="button"
			class="btn-secondary"
			onclick={() => void handleOpenFolder()}
		>
			<Icon name="instance:folder" size={14} />
			{t("papiInstances.openFolder")}
		</button>
		<button
			type="button"
			class="btn-danger"
			onclick={() => (deleteOpen = true)}
		>
			{t("papiInstances.delete")}
		</button>
		<button
			type="button"
			class="btn-secondary advance-btn"
			onclick={() => onedit(instance)}
		>
			<Icon name="nav:sliders" size={14} />
			{t("papiInstances.advancedOptions")}
		</button>
	</div>

	<section class="panel-block">
		<h3>
			<Icon name="instance:box" size={16} />
			{t("papiInstances.minecraft")}
		</h3>
		<div class="mc-row">
			<span class="mc-version">
				<img
					src={loaderIcon}
					alt={instance.loader}
					class="loader-icon"
				/>
				Minecraft {minecraftVersion(instance.version)} · {loaderLabel}
			</span>
			<button
				type="button"
				class="btn-secondary"
				disabled={running}
				onclick={() => (changeVersionOpen = true)}
			>
				{t("papiInstances.modify")}
			</button>
		</div>
	</section>

	<InstanceModpack
		id={instance.uuid}
		busy={running}
		oncontentrefresh={() => contentRefresh++}
		onlockedchange={(locked) => (packLocked = locked)}
	/>

	<ContentTab
		{instance}
		withWorlds
		locked={packLocked}
		refreshToken={contentRefresh}
		onchanged={onrefresh}
		onmanageworlds={() =>
			onopenfull(instance, { section: "worlds", source: "local" })}
		onviewinstalled={(kind) =>
			onopenfull(instance, {
				section: sectionByKind[kind] ?? "detalles",
				source: "local",
			})}
	/>

	<section class="panel-block">
		<h3>
			<Icon name="ui:download" size={16} />
			{t("containerTransfer.title")}
		</h3>
		<div class="transfer-actions">
			<button
				type="button"
				class="btn-secondary"
				disabled={running}
				onclick={() => {
					transferMode = "import";
					transferOpen = true;
				}}
			>
				<Icon name="ui:download" size={14} />
				{t("containerTransfer.importBtn")}
			</button>
			<button
				type="button"
				class="btn-secondary"
				disabled={running}
				onclick={() => {
					transferMode = "export";
					transferOpen = true;
				}}
			>
				<Icon name="ui:upload" size={14} />
				{t("containerTransfer.exportBtn")}
			</button>
		</div>
	</section>

	<section class="panel-block general">
		<h3>{t("papiInstances.generalDetails")}</h3>
		<div class="field">
			<span>{t("papiInstances.date")}</span>
			<span class="readonly">{formatDate(card?.createdAt ?? 0)}</span>
		</div>
		<label>
			<span>{t("papiInstances.name")}</span>
			<span class="inline-edit">
				<input
					type="text"
					bind:value={draftName}
					maxlength="24"
					aria-label={t("papiInstances.name")}
				/>
				<button
					type="button"
					class="btn-secondary"
					onclick={() => void saveName()}>{t("common.save")}</button
				>
			</span>
		</label>
		<label>
			<span>{t("papiInstances.description")}</span>
			<span class="inline-edit desc">
				<textarea
					bind:value={draftDescription}
					rows="3"
					placeholder={t("papiInstances.descriptionPlaceholder")}
					aria-label={t("papiInstances.description")}></textarea>
				<button
					type="button"
					class="btn-secondary"
					onclick={() => void saveDescription()}
					>{t("common.save")}</button
				>
			</span>
		</label>
		<div class="field">
			<span>{t("papiInstances.containerPath")}</span>
			<div class="path-row">
				<Icon name="instance:folder" size={14} />
				<span class="path-text" title={instance.path}
					>{instance.path}</span
				>
				<button
					type="button"
					class="icon-btn"
					onclick={() => void handleOpenFolder()}
					title={t("instanceView.details.location")}
					aria-label={t("instanceView.details.location")}
				>
					<Icon name="instance:external-link" size={14} />
				</button>
			</div>
		</div>
		{#if hasPlaytime(instance.playtime_seconds)}
			<div class="playtime">
				<Icon name="instance:clock" size={14} />
				<span>
					{t("instanceView.playtime", { time: playtimeLabel })}
				</span>
			</div>
		{/if}
	</section>

	<section class="panel-block">
		<h3>{t("servers.title")}</h3>
		<button
			type="button"
			class="btn-secondary section-link"
			onclick={() =>
				onopenfull(instance, { section: "servers", source: "local" })}
		>
			<Icon
				name="instance:multiplayer"
				fallbackName="instance:servers"
				size={16}
			/>
			<span class="section-link-label"
				>{t("papiInstances.viewServers")}</span
			>
			<ChevronRightIcon size={14} />
		</button>
	</section>

	<section class="panel-block">
		<h3>{t("instanceView.tabs.screenshots")}</h3>
		<button
			type="button"
			class="btn-secondary section-link"
			onclick={() =>
				onopenfull(instance, {
					section: "screenshots",
					source: "local",
				})}
		>
			<ImageIcon size={16} />
			<span class="section-link-label"
				>{t("papiInstances.viewScreenshots")}</span
			>
			<ChevronRightIcon size={14} />
		</button>
	</section>

	<section class="panel-block">
		<h3>{t("diagnostics.title")}</h3>
		<button
			type="button"
			class="btn-secondary section-link"
			onclick={() =>
				onopenfull(instance, {
					section: "diagnostics",
					source: "local",
				})}
		>
			<Icon
				name="instance:check-square"
				fallbackName="instance:grid"
				size={16}
			/>
			<span class="section-link-label"
				>{t("papiInstances.viewDiagnostics")}</span
			>
			<ChevronRightIcon size={14} />
		</button>
	</section>

	<section class="panel-block">
		<h3>{t("instanceView.tabs.logs")}</h3>
		<button
			type="button"
			class="btn-secondary section-link"
			onclick={() => void handleOpenLogs()}
		>
			<Icon name="instance:code" size={16} />
			<span class="section-link-label">{t("papiInstances.viewLogs")}</span
			>
			<ChevronRightIcon size={14} />
		</button>
	</section>
</aside>

<ChangeVersionDialog
	bind:open={changeVersionOpen}
	{instance}
	onchanged={onrefresh}
/>

<ContainerTransferDialog
	bind:open={transferOpen}
	bind:mode={transferMode}
	{instance}
	onchanged={() => {
		contentRefresh++;
		onrefresh();
	}}
	onexportmrpack={() => (mrpackOpen = true)}
/>

{#if MrpackExportModal}
	<MrpackExportModal bind:open={mrpackOpen} id={instance.uuid} />
{/if}

<DeleteInstanceModal
	bind:open={deleteOpen}
	instanceId={instance.uuid}
	instanceName={instance.name}
	onconfirm={() => void confirmDelete()}
/>

<style>
	.detail-panel {
		width: 400px;
		min-width: 350px;
		max-width: 500px;
		flex: none;
		height: 100%;
		overflow-y: auto;
		resize: horizontal;
		padding: 16px;
		box-sizing: border-box;
		display: flex;
		flex-direction: column;
		gap: 18px;
		background: var(--bg-card);
		border-left: 1px solid var(--border);
		animation: panel-in 0.18s ease-out;
		transition: opacity 0.15s ease;
	}
	.detail-panel.closing {
		opacity: 0;
	}
	@keyframes panel-in {
		from {
			opacity: 0;
			transform: translateX(12px);
		}
		to {
			opacity: 1;
			transform: none;
		}
	}
	.panel-head {
		display: flex;
		align-items: center;
		gap: 10px;
	}
	.panel-name {
		flex: 1;
		min-width: 0;
		margin: 0;
		font-size: 1.05rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.panel-close {
		display: grid;
		place-items: center;
		width: 28px;
		height: 28px;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--bg-card);
		color: var(--text-primary);
		cursor: pointer;
	}
	.panel-close:hover {
		background: var(--bg-item-active);
	}
	.panel-actions {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.panel-actions button {
		flex-grow: 1;
		justify-content: center;
		white-space: nowrap;
	}
	.panel-actions .advance-btn {
		flex: 1 1 100%;
	}
	.panel-actions button,
	.mc-row button,
	.inline-edit button {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.panel-block h3 {
		margin: 0 0 8px;
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font-size: 0.95rem;
	}
	.mc-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		font-size: 0.85rem;
		color: var(--text-secondary);
	}
	.mc-version {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
	}
	.loader-icon {
		width: 14px;
		height: 14px;
		object-fit: contain;
		flex-shrink: 0;
		border-radius: 2px;
	}
	.general {
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.general label,
	.general .field {
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: 0.8rem;
		color: var(--text-secondary);
	}
	.readonly {
		color: var(--text-primary);
		font-size: 0.85rem;
	}
	.inline-edit {
		display: flex;
		gap: 8px;
		align-items: flex-start;
	}
	.inline-edit input,
	.inline-edit textarea {
		flex: 1;
		min-width: 0;
		font: inherit;
		font-size: 0.85rem;
		color: var(--text-primary);
		background: var(--surface-input);
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		padding: 8px 10px;
	}
	.inline-edit textarea {
		resize: vertical;
	}
	.path-row {
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
		color: var(--text-tertiary);
		font-size: 0.8rem;
	}
	.path-text {
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		max-width: 300px;
	}
	.icon-btn {
		background: transparent;
		border: none;
		color: var(--text-tertiary);
		cursor: pointer;
		padding: 2px;
		display: flex;
		align-items: center;
		transition: color 0.15s;
		flex-shrink: 0;
	}
	.icon-btn:hover {
		color: var(--text-primary);
	}
	.playtime {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: 0.8rem;
		color: var(--text-tertiary);
		white-space: nowrap;
	}
	.playtime :global(.icon-svg) {
		flex-shrink: 0;
	}
	.transfer-actions {
		display: flex;
		gap: 8px;
	}
	.transfer-actions button {
		flex: 1;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 6px;
		white-space: nowrap;
	}
	.section-link {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		width: 100%;
	}
	.section-link-label {
		flex: 1;
		text-align: left;
	}
	button:focus-visible,
	input:focus-visible,
	textarea:focus-visible {
		outline: 2px solid var(--accent-primary);
		outline-offset: 2px;
	}
</style>
