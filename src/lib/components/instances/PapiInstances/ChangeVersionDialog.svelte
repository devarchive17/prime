<script lang="ts">
	import { untrack } from "svelte";
	import ModalBase from "#lib/components/layout/ModalBase.svelte";
	import VirtualList from "#lib/components/layout/VirtualList.svelte";
	import Lupa from "#lib/icons/Lupa.svelte";
	import { t } from "#lib/i18n/index.js";
	import { showError } from "#lib/state/state.svelte.js";
	import { updateInst } from "#lib/api/launcherService.js";
	import {
		loadInstalledVersions,
		versionsState,
	} from "#lib/state/versionsState.svelte.js";
	import {
		describeInstalledVersion,
		parseVersionId,
	} from "#lib/utils/versionUtils.js";
	import { getLoaderLogo } from "#lib/icons/logos.js";
	import type { InstanceDto } from "#lib/types/types.js";

	let {
		open = $bindable(false),
		instance,
		onchanged,
	}: {
		open: boolean;
		instance: InstanceDto;
		onchanged?: () => void;
	} = $props();

	let loading = $state(false);
	let changing = $state(false);
	let search = $state("");
	let selected = $state("");

	// La versión actual va primera; el resto en el orden que devuelve el scan.
	const installed = $derived.by<string[]>(() => {
		const raw = versionsState.rawVersions ?? [];
		const current = instance.version;
		if (current && raw.includes(current)) {
			return [current, ...raw.filter((v) => v !== current)];
		}
		return raw;
	});
	const filtered = $derived.by<string[]>(() => {
		const q = search.trim().toLocaleLowerCase();
		if (!q) return installed;
		return installed.filter(
			(raw) =>
				raw.toLocaleLowerCase().includes(q) ||
				describeInstalledVersion(raw).toLocaleLowerCase().includes(q),
		);
	});

	// El loader lee/escribe el $state de versiones: sin untrack, el efecto se
	// re-dispara al terminar el scan y entra en loop (parpadeo + resets).
	let initializedForOpen = false;
	$effect(() => {
		if (!open) {
			initializedForOpen = false;
			return;
		}
		if (initializedForOpen) return;
		initializedForOpen = true;
		untrack(() => {
			search = "";
			selected = instance.version ?? "";
			loading = !versionsState.rawVersions;
			void loadInstalledVersions()
				.catch((e) => showError(t("errors.title"), String(e)))
				.finally(() => {
					if (open) loading = false;
				});
		});
	});

	async function confirm() {
		if (changing || !selected || selected === instance.version) return;
		changing = true;
		try {
			await updateInst(instance.uuid, undefined, selected);
			open = false;
			onchanged?.();
		} finally {
			changing = false;
		}
	}
</script>

<ModalBase
	bind:open
	title={t("papiInstances.changeVersionTitle")}
	width="640px"
	closeDisabled={changing}
>
	<div class="search-field">
		<Lupa width={16} height={16} />
		<input
			type="search"
			bind:value={search}
			placeholder={t("containerContent.search")}
			aria-label={t("containerContent.search")}
		/>
	</div>
	{#if installed.length === 0}
		{#if loading}
			<p class="hint" role="status">{t("common.loading")}</p>
		{:else}
			<p class="hint">{t("papiInstances.changeVersionEmpty")}</p>
		{/if}
	{:else if filtered.length === 0}
		<p class="hint">{t("papiInstances.noResults")}</p>
	{:else}
		<div class="list-box">
			<VirtualList
				items={filtered}
				itemHeight={44}
				overscan={50}
				keyFn={(item: string) => item}
			>
				{#snippet children(item: string)}
					<label
						class="row"
						class:selected={selected === item}
						class:current={item === instance.version}
					>
						<input
							type="radio"
							name="change-version"
							checked={selected === item}
							disabled={changing}
							aria-label={describeInstalledVersion(item)}
							onchange={() => (selected = item)}
						/>
						<img
							src={getLoaderLogo(parseVersionId(item).loader)}
							alt=""
							aria-hidden="true"
							class="loader-icon"
						/>
						<span class="row-name" title={item}>
							{describeInstalledVersion(item)}
						</span>
						{#if item === instance.version}
							<span class="badge"
								>{t("papiInstances.currentVersion")}</span
							>
						{/if}
					</label>
				{/snippet}
			</VirtualList>
		</div>
	{/if}
	{#snippet footer()}
		<button
			type="button"
			disabled={changing}
			onclick={() => (open = false)}
		>
			{t("common.cancel")}
		</button>
		<button
			type="button"
			class="primary"
			disabled={changing || !selected || selected === instance.version}
			onclick={confirm}
		>
			{t("papiInstances.changeVersionConfirm")}
		</button>
	{/snippet}
</ModalBase>

<style>
	button,
	input {
		font: inherit;
		font-size: 0.82rem;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		color: var(--text-primary);
		background: var(--bg-card);
		padding: 9px 12px;
	}
	button {
		cursor: pointer;
	}
	button:hover:not(:disabled) {
		background: var(--bg-item-active);
		border-color: var(--accent-primary);
	}
	button:disabled {
		opacity: 0.45;
		cursor: not-allowed;
	}
	.search-field {
		display: flex;
		align-items: center;
		gap: 10px;
		min-height: 40px;
		padding: 0 10px 0 12px;
		background: var(--surface-input);
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		color: var(--text-tertiary);
	}
	.search-field input {
		flex: 1;
		min-width: 0;
		padding: 10px 0;
		border: none;
		background: transparent;
		outline: none;
	}
	.list-box {
		height: 320px;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		background: var(--bg-card);
	}
	.row {
		display: flex;
		align-items: center;
		gap: 10px;
		height: 44px;
		padding: 0 12px;
		cursor: pointer;
		font-size: 0.82rem;
		color: var(--text-primary);
		position: relative;
		transition: background-color 0.12s ease;
	}
	.row:focus-within:has(input:focus-visible) {
		box-shadow: inset 0 0 0 1px var(--accent-primary);
	}
	.row:hover {
		background: var(--bg-item-active);
	}
	.row.selected {
		background: var(--bg-item-active);
		box-shadow: inset 0 0 0 1px var(--accent-primary);
	}
	.row.selected .row-name {
		font-weight: 600;
	}
	/* Sin circulo visible: la seleccion se marca en la fila; el input queda
	   para el clic en la fila y la navegacion por teclado del grupo radio. */
	input[type="radio"] {
		position: absolute;
		opacity: 0;
		width: 16px;
		height: 16px;
		margin: 0;
		padding: 0;
		cursor: pointer;
	}
	.loader-icon {
		width: 16px;
		height: 16px;
		object-fit: contain;
		flex-shrink: 0;
		border-radius: 2px;
	}
	.row-name {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.badge {
		color: var(--text-secondary);
		border: 1px solid var(--border);
		padding: 2px 7px;
		border-radius: var(--border-radius-sm);
		font-size: 0.7rem;
		white-space: nowrap;
	}
	.hint {
		margin: 0;
		color: var(--text-secondary);
		font-size: 0.82rem;
	}
	.primary {
		border-color: var(--accent-primary);
	}
</style>
