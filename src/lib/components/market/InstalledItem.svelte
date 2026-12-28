<script lang="ts">
	import { t } from "#lib/i18n/index.js";
	import { launcherStore } from "#lib/state/state.svelte.js";
	import type { MarketProject } from "#lib/types/market.js";
	import CubicLogo from "./CubicLogo.svelte";
	import Icon from "#lib/icons/Icon.svelte";
	import Loading from "#lib/icons/Loading.svelte";
	import { isPackProtected } from "#lib/utils/modpackMods.js";
	import { marketIconSrc } from "#lib/utils/marketIcons.js";
	import StorageBadge from "#lib/components/instances/InstanceView/StorageBadge.svelte";
	import { scopedImage } from "#lib/state/scopedMedia.js";

	let {
		project,
		icon = project.icon,
		checked,
		compact,
		busy,
		canToggle,
		foreign = false,
		addDisabled = false,
		containerName = null,
		onCheck,
		onOpen,
		onAdd,
		onToggle,
		onDelete,
		onRedownload,
		onUpdate,
		updating = false,
	}: {
		project: MarketProject;
		icon?: string | null;
		checked: boolean;
		compact: boolean;
		busy: boolean;
		canToggle: boolean;
		foreign?: boolean;
		addDisabled?: boolean;
		containerName?: string | null;
		onCheck: () => void;
		onOpen?: () => void;
		onAdd?: () => void;
		onToggle: () => void;
		onDelete: () => void;
		onRedownload?: () => void;
		onUpdate?: () => void | Promise<void>;
		updating?: boolean;
	} = $props();

	const scopedImg = scopedImage();
	let iconError = $state(false);
	const iconSrc = $derived(marketIconSrc(icon));
	$effect(() => {
		void icon;
		iconError = false;
	});
	const source = $derived(
		project.source === "modrinth"
			? "Modrinth"
			: project.source === "curseforge"
				? "CurseForge"
				: t("market.item.local"),
	);
	function sourceContainerName(id: string): string {
		return (
			launcherStore.loadedInstances.find((i) => i.uuid === id)?.name ??
			t("containerContent.otherContainer")
		);
	}
</script>

<div
	class="installed-item"
	class:compact
	class:checked
	class:foreign
	class:broken={project.installed?.broken}
>
	{#if !foreign}
		<input
			type="checkbox"
			{checked}
			disabled={busy || isPackProtected(project.installed)}
			onchange={onCheck}
			aria-label={t("market.manage.selectItem", { name: project.title })}
		/>
	{/if}
	<button
		type="button"
		class="open-item"
		disabled={!onOpen}
		onclick={onOpen}
		title={project.installed?.filename}
	>
		<span class="item-icon">
			{#if iconSrc && !iconError}
				<img
					use:scopedImg={iconSrc}
					alt=""
					loading="lazy"
					decoding="async"
					onerror={() => (iconError = true)}
				/>
			{:else}
				<CubicLogo />
			{/if}
		</span>
		<span class="item-info">
			<strong>{project.title}</strong>
			{#if project.installed?.pack_name != null}
				<span
					class="filename"
					title={t("modpack.providedBy", {
						pack: project.installed.pack_name,
					})}
					>{t("modpack.providedBy", {
						pack: project.installed.pack_name,
					})}</span
				>
			{:else}
				<span class="filename">{project.installed?.filename}</span>
			{/if}
			<span class="metadata">
				<span
					>{project.installed?.version ||
						t("market.manage.unknownVersion")}</span
				>
				<span>{source}</span>
				{#if containerName}
					<span class="container-name"
						>{t("market.manage.containerLabel", {
							name: containerName,
						})}</span
					>
				{/if}
				<span
					class="status-badge"
					class:muted={canToggle && project.disabled}
				>
					{canToggle
						? t(
								project.disabled
									? "market.manage.disabled"
									: "market.manage.enabled",
							)
						: t("market.item.installed")}
				</span>
				{#if project.installed?.source_container_id}
					{#if !project.installed.broken && project.installed.storage}
						<StorageBadge
							mode={project.installed.storage}
							importedFrom={sourceContainerName(
								project.installed.source_container_id,
							)}
						/>
					{/if}
				{:else if project.installed?.storage}
					<StorageBadge mode={project.installed.storage} />
				{/if}
			</span>
			{#if project.installed?.broken}
				<span class="broken-message"
					>{t("containerContent.brokenUnavailable")}</span
				>
			{/if}
		</span>
	</button>
	<div class="item-actions">
		{#if foreign}
			<button
				type="button"
				class="add-foreign"
				disabled={busy || addDisabled}
				onclick={onAdd}
				title={addDisabled
					? t("containerContent.notShared")
					: undefined}
			>
				{t("market.manage.addToThisContainer")}
			</button>
		{:else}
			{#if project.installed?.broken && onRedownload}
				<button
					type="button"
					class="redownload"
					disabled={busy}
					onclick={onRedownload}
				>
					{t("containerContent.redownload")}
				</button>
			{/if}
			{#if onUpdate && !project.installed?.broken}
				<button
					type="button"
					class="update"
					disabled={busy || updating}
					onclick={onUpdate}
					title={t("market.modVersions.update")}
					aria-label={`${t("market.modVersions.update")} ${project.title}`}
					aria-busy={updating}
				>
					{#if updating}<Loading
							class="item-update-spinner"
						/>{:else}<Icon name="ui:download" size={14} />{/if}
					<span class="update-label"
						>{t(
							updating
								? "market.modVersions.updating"
								: "market.modVersions.update",
						)}</span
					>
				</button>
			{/if}
			{#if canToggle && !project.installed?.broken}
				<button
					type="button"
					class="toggle"
					disabled={busy || isPackProtected(project.installed)}
					onclick={onToggle}
					aria-label={`${t(project.disabled ? "market.detail.enable" : "market.detail.disable")} ${project.title}`}
				>
					<Icon
						name={project.disabled ? "ui:check" : "ui:close"}
						size={14}
					/>
					{t(
						project.disabled
							? "market.detail.enable"
							: "market.detail.disable",
					)}
				</button>
			{/if}
			<button
				type="button"
				class="delete"
				disabled={busy || isPackProtected(project.installed)}
				onclick={onDelete}
				title={t("market.detail.uninstall")}
				aria-label={`${t("market.detail.uninstall")} ${project.title}`}
			>
				<Icon name="ui:trash" size={16} />
			</button>
		{/if}
	</div>
</div>

<style>
	.installed-item {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		grid-template-rows: minmax(0, 1fr) auto;
		gap: var(--market-item-gap);
		height: 100%;
		box-sizing: border-box;
		padding: var(--market-card-padding);
		border: var(--border-width) solid var(--border);
		border-radius: var(--market-card-radius);
		background: var(--bg-card-gradient), var(--surface-card);
		color: var(--text-primary);
		min-width: 0;
		transition:
			border-color 120ms ease,
			background-color 120ms ease;
	}
	.installed-item:hover,
	.installed-item:focus-within {
		background: var(--surface-hover);
		border-color: var(--border-hover);
	}
	.installed-item.checked {
		border-color: var(--accent);
		background: var(--surface-selected);
	}
	.installed-item.broken {
		border-color: var(--error, #ef6464);
		background: color-mix(in srgb, var(--error, #ef6464) 10%, transparent);
	}
	.broken-message {
		color: var(--error, #ef6464);
		font-size: 0.75rem;
		line-height: 1.3;
	}
	.redownload {
		color: var(--error, #ef6464);
		border: 1px solid var(--error, #ef6464);
		border-radius: var(--border-radius-sm);
		background: transparent;
		font-size: 0.75rem;
		padding: 4px 8px;
	}
	.installed-item.foreign {
		grid-template-columns: minmax(0, 1fr);
	}
	.installed-item.compact {
		grid-template-columns: auto minmax(0, 1fr) auto;
		grid-template-rows: 1fr;
		align-items: center;
		height: calc(100% - var(--virtual-row-gap, 6px));
		padding: var(--market-installed-padding);
	}
	.installed-item.foreign.compact {
		grid-template-columns: minmax(0, 1fr) auto;
	}
	input {
		appearance: none;
		-webkit-appearance: none;
		width: 18px;
		height: 18px;
		box-sizing: border-box;
		margin: 4px 0;
		background: var(--bg-input);
		border: 1px solid var(--border-hover);
		border-radius: var(--border-radius-sm);
		position: relative;
		cursor: pointer;
		align-self: start;
	}
	.compact input {
		align-self: center;
	}
	input:hover:not(:disabled) {
		border-color: var(--accent);
	}
	input:checked {
		background: var(--accent);
		border-color: var(--accent);
	}
	input:checked::after {
		content: "";
		position: absolute;
		width: 5px;
		height: 9px;
		border: solid var(--accent-text);
		border-width: 0 2px 2px 0;
		top: 1px;
		left: 5px;
		transform: rotate(45deg);
	}
	button {
		font: inherit;
		color: inherit;
		cursor: pointer;
	}
	button:focus-visible,
	input:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	button:disabled,
	input:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.open-item {
		display: flex;
		align-items: center;
		gap: 12px;
		border: 0;
		background: transparent;
		text-align: left;
		padding: 0;
		min-width: 0;
	}
	.open-item:disabled {
		opacity: 1;
	}

	.item-actions .add-foreign:not(:disabled) {
		border-color: var(--accent);
		color: var(--accent);
	}
	.item-icon {
		width: var(--market-installed-icon-size);
		height: var(--market-installed-icon-size);
		flex-shrink: 0;
		display: grid;
		place-items: center;
		padding: 4px;
		box-sizing: border-box;
		background: var(--surface-input);
		border-radius: var(--border-radius-sm);
	}
	.item-icon img {
		width: 100%;
		height: 100%;
		object-fit: contain;
		border-radius: var(--border-radius-sm);
	}
	.item-info {
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 4px;
		flex: 1;
	}
	strong,
	.filename {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	strong {
		font-size: var(--market-title-size);
	}
	.filename {
		font-size: 0.75rem;
		color: var(--text-secondary);
	}
	.metadata {
		display: flex;
		gap: 8px;
		font-size: 0.7rem;
		align-items: center;
		color: var(--text-secondary);
		overflow: hidden;
		white-space: nowrap;
	}
	.metadata > span {
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.status-badge {
		flex-shrink: 0;
		padding: 1px 5px;
		border: 1px solid var(--border-hover);
		border-radius: var(--border-radius-sm);
		background: var(--surface-raised);
		color: var(--text-primary);
		line-height: 1.2;
	}
	.status-badge.muted {
		color: var(--text-muted);
		border-color: var(--border);
		background: transparent;
	}
	.item-actions {
		grid-column: 1 / -1;
		display: flex;
		flex-shrink: 0;
		gap: 8px;
		justify-content: flex-end;
		align-items: end;
		border-top: 1px solid var(--border);
		padding-top: 8px;
	}
	.compact .item-actions {
		grid-column: auto;
		align-items: center;
		border-top: 0;
		padding-top: 0;
	}
	.item-actions button {
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--surface-input);
		min-height: 32px;
		padding: 6px 10px;
		font-size: 0.75rem;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 6px;
		line-height: 1.2;
		transition:
			background-color 120ms ease,
			border-color 120ms ease;
	}
	.item-actions button:hover:not(:disabled) {
		border-color: var(--accent);
		background: var(--surface-hover);
	}
	.item-actions .delete {
		display: grid;
		place-items: center;
		color: var(--color-error);
	}
	.item-actions .delete:hover:not(:disabled) {
		border-color: var(--color-error);
		background: color-mix(
			in srgb,
			var(--color-error) 10%,
			var(--surface-card)
		);
	}
	@media (prefers-reduced-motion: reduce) {
		.installed-item,
		.item-actions button {
			transition: none;
		}
	}
	@container market (max-width: 550px) {
		.compact .update-label {
			display: none;
		}
		.compact .item-icon {
			display: none;
		}
		.compact {
			gap: 6px;
			padding: 8px;
		}
		.compact .item-actions {
			gap: 4px;
		}
		.compact .item-actions button {
			padding: 6px;
		}
	}
	:global(.item-update-spinner) {
		width: 14px;
		height: 14px;
	}
</style>
