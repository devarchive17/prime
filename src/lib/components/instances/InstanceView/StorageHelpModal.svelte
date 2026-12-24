<script lang="ts">
	import { tick } from "svelte";
	import ModalBase from "#lib/components/layout/ModalBase.svelte";
	import Icon from "#lib/icons/Icon.svelte";
	import { t, type TranslationKey } from "#lib/i18n/index.js";

	const TABS = ["exclusive", "global", "shared"] as const;
	type StorageTab = (typeof TABS)[number];

	const TAB_LABELS: Record<StorageTab, TranslationKey> = {
		exclusive: "containerContent.storageHelp.tabExclusive",
		global: "containerContent.storageHelp.tabGlobal",
		shared: "containerContent.storageHelp.tabShared",
	};

	let { open = $bindable() }: { open: boolean } = $props();
	let activeTab = $state<StorageTab>("exclusive");

	async function onTabKeydown(event: KeyboardEvent, index: number) {
		let nextIndex: number;
		switch (event.key) {
			case "ArrowRight":
				nextIndex = (index + 1) % TABS.length;
				break;
			case "ArrowLeft":
				nextIndex = (index - 1 + TABS.length) % TABS.length;
				break;
			case "Home":
				nextIndex = 0;
				break;
			case "End":
				nextIndex = TABS.length - 1;
				break;
			default:
				return;
		}
		event.preventDefault();
		const nextTab = TABS[nextIndex];
		activeTab = nextTab;
		await tick();
		document.getElementById(`storage-tab-${nextTab}`)?.focus();
	}
</script>

<svelte:window
	onkeydowncapture={(e) => {
		if (!open || e.key !== "Escape") return;
		e.preventDefault();
		e.stopPropagation();
		open = false;
	}}
/>

<ModalBase
	bind:open
	title={t("containerContent.storageHelp.title")}
	width="580px"
>
	<div
		class="tabs"
		role="tablist"
		aria-label={t("containerContent.storageHelp.tabsLabel")}
	>
		{#each TABS as tab, index (tab)}
			<button
				type="button"
				role="tab"
				id={`storage-tab-${tab}`}
				class="tab"
				class:active={activeTab === tab}
				aria-selected={activeTab === tab}
				aria-controls={`storage-panel-${tab}`}
				tabindex={activeTab === tab ? 0 : -1}
				onclick={() => (activeTab = tab)}
				onkeydown={(e) => void onTabKeydown(e, index)}
			>
				{t(TAB_LABELS[tab])}
			</button>
		{/each}
	</div>

	{#if activeTab === "exclusive"}
		<div
			class="panel"
			role="tabpanel"
			id="storage-panel-exclusive"
			aria-labelledby="storage-tab-exclusive"
			tabindex="0"
		>
			<div
				class="diagram exclusive"
				role="img"
				aria-label={t(
					"containerContent.storageHelp.diagramExclusiveLabel",
				)}
			>
				<div class="node active">
					<span class="node-head">
						<Icon name="instance:box" size={18} />
						{t("containerContent.storageHelp.thisContainer")}
					</span>
					<span class="file-chip">
						<Icon name="instance:resources" size={13} />
						{t("containerContent.storageHelp.file")}
					</span>
				</div>
				<div class="node muted">
					<span class="node-head">
						<Icon name="ui:lock" size={16} />
						{t("containerContent.storageHelp.otherContainers")}
					</span>
				</div>
			</div>
			<p class="phrase">
				{t("containerContent.storageHelp.exclusivePhrase")}
			</p>
			<p class="delete-note">
				<strong>{t("containerContent.storageHelp.ifDelete")}</strong>
				{t("containerContent.storageHelp.exclusiveDelete")}
			</p>
		</div>
	{:else if activeTab === "global"}
		<div
			class="panel"
			role="tabpanel"
			id="storage-panel-global"
			aria-labelledby="storage-tab-global"
			tabindex="0"
		>
			<div
				class="diagram"
				role="img"
				aria-label={t(
					"containerContent.storageHelp.diagramGlobalLabel",
				)}
			>
				<div class="node active">
					<span class="node-head">
						<Icon name="instance:database" size={18} />
						{t("containerContent.storageHelp.globalLibrary")}
					</span>
					<span class="file-chip">
						<Icon name="instance:resources" size={13} />
						{t("containerContent.storageHelp.file")}
					</span>
				</div>
				<div class="targets">
					<div class="target">
						<span class="arrow-down" aria-hidden="true"></span>
						<div class="node">
							<span class="node-head">
								<Icon name="instance:box" size={16} />
								{t(
									"containerContent.storageHelp.thisContainer",
								)}
							</span>
						</div>
					</div>
					<div class="target">
						<span class="arrow-down" aria-hidden="true"></span>
						<div class="node">
							<span class="node-head">
								<Icon name="instance:box" size={16} />
								{t(
									"containerContent.storageHelp.otherContainers",
								)}
							</span>
						</div>
					</div>
				</div>
			</div>
			<p class="phrase">
				{t("containerContent.storageHelp.globalPhrase")}
			</p>
			<p class="delete-note">
				<strong>{t("containerContent.storageHelp.ifDelete")}</strong>
				{t("containerContent.storageHelp.globalDelete")}
			</p>
			<details class="exclusive-note">
				<summary>
					{t("containerContent.storageHelp.backToExclusive")}
				</summary>
				<p>
					{t("containerContent.storageHelp.backToExclusiveNote")}
				</p>
			</details>
		</div>
	{:else}
		<div
			class="panel"
			role="tabpanel"
			id="storage-panel-shared"
			aria-labelledby="storage-tab-shared"
			tabindex="0"
		>
			<div
				class="diagram"
				role="img"
				aria-label={t(
					"containerContent.storageHelp.diagramSharedLabel",
				)}
			>
				<div class="node active">
					<span class="node-head">
						<Icon name="instance:box" size={18} />
						{t("containerContent.storageHelp.thisContainer")}
					</span>
					<span class="file-chip">
						<Icon name="instance:resources" size={13} />
						{t("containerContent.storageHelp.file")}
					</span>
				</div>
				<div class="targets">
					<div class="target">
						<span class="arrow-down" aria-hidden="true"></span>
						<div class="node">
							<span class="node-head">
								<Icon name="instance:box" size={16} />
								{t("containerContent.storageHelp.containerA")}
							</span>
						</div>
					</div>
					<div class="target">
						<span class="arrow-down" aria-hidden="true"></span>
						<div class="node">
							<span class="node-head">
								<Icon name="instance:box" size={16} />
								{t("containerContent.storageHelp.containerB")}
							</span>
						</div>
					</div>
				</div>
			</div>
			<p class="phrase">
				{t("containerContent.storageHelp.sharedPhrase")}
			</p>
			<p class="delete-note">
				<strong>{t("containerContent.storageHelp.ifDelete")}</strong>
				{t("containerContent.storageHelp.sharedDelete")}
			</p>
			<p class="delete-note">
				{t("containerContent.storageHelp.sharedStop")}
			</p>
		</div>
	{/if}

	{#snippet footer()}
		<button
			type="button"
			class="understood-btn"
			onclick={() => (open = false)}
		>
			{t("containerContent.storageHelp.understood")}
		</button>
	{/snippet}
</ModalBase>

<style>
	.tabs {
		display: flex;
		gap: 4px;
		padding: 4px;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--bg-card);
		overflow-x: auto;
		scrollbar-width: none;
	}
	.tabs::-webkit-scrollbar {
		display: none;
	}
	.tab {
		flex: 1 0 auto;
		padding: 8px 10px;
		border: 1px solid transparent;
		border-radius: calc(var(--border-radius-sm) - 1px);
		background: transparent;
		color: var(--text-secondary);
		font: inherit;
		font-size: 0.78rem;
		white-space: nowrap;
		cursor: pointer;
	}
	.tab:hover {
		color: var(--text-primary);
		background: color-mix(in srgb, var(--text-primary) 6%, transparent);
	}
	.tab.active {
		color: var(--text-primary);
		background: var(--bg-item-active);
		border-color: var(--border);
	}
	.tab:focus-visible {
		outline: 2px solid var(--accent-primary);
		outline-offset: 1px;
	}
	.panel {
		display: flex;
		flex-direction: column;
		gap: 10px;
	}
	.panel:focus-visible {
		outline: 2px solid var(--accent-primary);
		outline-offset: 2px;
		border-radius: var(--border-radius-sm);
	}
	.diagram {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 0;
		min-height: 200px;
		padding: 18px 16px;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--bg-card);
	}
	.diagram.exclusive {
		flex-direction: row;
		gap: 20px;
	}
	.node {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 6px;
		min-width: 0;
		padding: 10px 14px;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--bg-sidebar);
		color: var(--text-secondary);
		font-size: 0.78rem;
		text-align: center;
		line-height: 1.25;
	}
	.node.active {
		border-color: var(--accent-primary);
		background: color-mix(
			in srgb,
			var(--accent-primary) 7%,
			var(--bg-card)
		);
		color: var(--text-primary);
	}
	.exclusive .node.active {
		border-color: var(--warning, #f59e0b);
		background: color-mix(
			in srgb,
			var(--warning, #f59e0b) 8%,
			var(--bg-card)
		);
	}
	.node.muted {
		opacity: 0.55;
		border-style: dashed;
	}
	.node-head {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.file-chip {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 3px 8px;
		border-radius: 999px;
		font-size: 0.68rem;
		font-weight: 600;
		color: var(--accent-primary);
		background: color-mix(in srgb, var(--accent-primary) 16%, transparent);
	}
	.exclusive .file-chip {
		color: var(--warning, #f59e0b);
		background: color-mix(
			in srgb,
			var(--warning, #f59e0b) 16%,
			transparent
		);
	}
	.targets {
		display: flex;
		justify-content: center;
		gap: 16px;
		width: 100%;
	}
	.target {
		display: flex;
		flex: 1;
		flex-direction: column;
		align-items: center;
		min-width: 0;
		max-width: 190px;
	}
	.arrow-down {
		position: relative;
		flex-shrink: 0;
		width: 1px;
		height: 30px;
		background: var(--border);
	}
	.arrow-down::after {
		content: "";
		position: absolute;
		bottom: -1px;
		left: -3.5px;
		border-top: 6px solid var(--border);
		border-left: 3.5px solid transparent;
		border-right: 3.5px solid transparent;
	}
	.phrase {
		margin: 0;
		font-size: 0.86rem;
		font-weight: 600;
		color: var(--text-primary);
		text-align: center;
	}
	.delete-note {
		margin: 0;
		padding: 9px 12px;
		border-radius: var(--border-radius-sm);
		background: color-mix(
			in srgb,
			var(--warning, #f59e0b) 10%,
			transparent
		);
		font-size: 0.78rem;
		line-height: 1.45;
		color: var(--text-secondary);
	}
	.delete-note strong {
		color: var(--text-primary);
	}
	.exclusive-note {
		padding: 8px 12px;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		font-size: 0.78rem;
		color: var(--text-secondary);
	}
	.exclusive-note summary {
		cursor: pointer;
		color: var(--text-primary);
	}
	.exclusive-note p {
		margin: 8px 0 0;
		line-height: 1.45;
	}
	.understood-btn {
		font: inherit;
		font-size: 0.82rem;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		color: var(--text-primary);
		background: var(--bg-card);
		padding: 9px 14px;
		cursor: pointer;
	}
	.understood-btn:hover {
		background: var(--bg-item-active);
		border-color: var(--accent-primary);
	}
	@media (max-width: 420px) {
		.diagram.exclusive {
			flex-direction: column;
			gap: 12px;
		}
		.targets {
			gap: 10px;
		}
	}
</style>
