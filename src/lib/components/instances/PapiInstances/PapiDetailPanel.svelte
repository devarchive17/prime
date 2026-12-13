<script lang="ts">
	import { onDestroy, untrack } from "svelte";
	import { t } from "#lib/i18n/index.js";
	import { InstState, type InstanceDto } from "#lib/types/types.js";
	import { launcherStore, showError } from "#lib/state/state.svelte.js";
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
	import InstanceIcon from "#lib/components/instances/InstanceIcon.svelte";
	import DeleteInstanceModal from "#lib/components/layout/Sidebar/DeleteInstanceModal.svelte";
	import ContentTab from "#lib/components/instances/InstanceView/ContentTab.svelte";
	import ChangeVersionDialog from "./ChangeVersionDialog.svelte";
	import {
		formatDate,
		minecraftVersion,
		withoutInstance,
	} from "#lib/utils/papiInstances.js";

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
	let draftName = $state(untrack(() => instance.name));
	let draftDescription = $state(untrack(() => card?.description ?? ""));
	let syncedFor = "";

	const running = $derived(
		instance.status === InstState.Started ||
			instance.status === InstState.Starting,
	);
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

	<div class="panel-actions">
		<button
			type="button"
			class="btn-primary"
			onclick={() => void handlePlay()}
		>
			<Icon name="ui:play" size={14} />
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
		<h3>{t("papiInstances.minecraft")}</h3>
		<div class="mc-row">
			<span>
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

	<ContentTab
		{instance}
		withWorlds
		onchanged={onrefresh}
		onmanageworlds={() =>
			onopenfull(instance, { section: "worlds", source: "local" })}
		onviewinstalled={(kind) =>
			onopenfull(instance, {
				section: sectionByKind[kind] ?? "detalles",
				source: "local",
			})}
	/>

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
	</section>

	<button
		type="button"
		class="btn-secondary simple-ui-btn"
		onclick={() => onopenfull(instance)}
	>
		<Icon name="nav:settings" size={14} />
		{t("papiInstances.openInstance")}
	</button>
</aside>

<ChangeVersionDialog
	bind:open={changeVersionOpen}
	{instance}
	onchanged={onrefresh}
/>

<DeleteInstanceModal
	bind:open={deleteOpen}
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
	.simple-ui-btn {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 6px;
		width: 100%;
	}
	button:focus-visible,
	input:focus-visible,
	textarea:focus-visible {
		outline: 2px solid var(--accent-primary);
		outline-offset: 2px;
	}
</style>
