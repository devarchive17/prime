<script lang="ts">
	import { t } from "#lib/i18n/index.js";
	import {
		getContainerManifest,
		listContainerDependents,
		type ContainerDependent,
		type ContainerManifest,
	} from "#lib/api/containerContent.js";
	import ModalBase from "../ModalBase.svelte";

	let {
		open = $bindable(false),
		instanceId = null,
		instanceName,
		onconfirm,
	}: {
		open?: boolean;
		instanceId?: string | null;
		instanceName: string;
		onconfirm: () => void;
	} = $props();

	let manifest = $state<ContainerManifest | null>(null);
	let dependents = $state<ContainerDependent[]>([]);

	$effect(() => {
		const id = instanceId;
		if (!open || !id) {
			manifest = null;
			dependents = [];
			return;
		}
		let active = true;
		manifest = null;
		dependents = [];
		void getContainerManifest(id)
			.then((result) => {
				if (active) manifest = result;
			})
			.catch(() => {
				if (active) manifest = null;
			});
		void listContainerDependents(id)
			.then((result) => {
				if (active) dependents = result;
			})
			.catch(() => {
				if (active) dependents = [];
			});
		return () => {
			active = false;
		};
	});

	const exclusive = $derived(
		manifest?.content_storage === "exclusive"
			? manifest.entries.filter(
					(e) =>
						e.kind === "mod" ||
						e.kind === "resourcepack" ||
						e.kind === "shaderpack",
				)
			: [],
	);
	const counts = $derived({
		mod: exclusive.filter((e) => e.kind === "mod").length,
		resourcepack: exclusive.filter((e) => e.kind === "resourcepack").length,
		shaderpack: exclusive.filter((e) => e.kind === "shaderpack").length,
	});
	const visibleNames = $derived(exclusive.slice(0, 5).map((e) => e.fileName));
	const remaining = $derived(Math.max(0, exclusive.length - 5));
</script>

<ModalBase bind:open title={t("sidebar.modals.deleteTitle")}>
	<p class="confirmation-message">
		{t("sidebar.modals.deleteDesc1")}
		<strong style="color: var(--text-primary);">"{instanceName}"</strong>{t(
			"sidebar.modals.deleteDesc2",
		)}
	</p>
	{#if dependents.length > 0}
		<div class="exclusive-warning">
			<p>{t("sidebar.modals.deleteDependentsWarning")}</p>
			<ul class="delete-names">
				{#each dependents as dependent (dependent.id)}
					<li>
						{t("sidebar.modals.deleteDependentItem", {
							name: dependent.name,
							count: dependent.count,
						})}
					</li>
				{/each}
			</ul>
			<p>{t("sidebar.modals.deleteDependentsBroken")}</p>
		</div>
	{/if}
	{#if exclusive.length > 0}
		<div class="exclusive-warning">
			<p>
				{t("sidebar.modals.deleteExclusiveCount", {
					count: exclusive.length,
					mods: counts.mod,
					resourcepacks: counts.resourcepack,
					shaders: counts.shaderpack,
				})}
			</p>
			<ul class="delete-names">
				{#each visibleNames as name, index (`${index}:${name}`)}
					<li>{name}</li>
				{/each}
				{#if remaining > 0}
					<li>
						{t("sidebar.modals.deleteMore", { count: remaining })}
					</li>
				{/if}
			</ul>
			<p>{t("sidebar.modals.deleteGlobalKept")}</p>
			<p>{t("sidebar.modals.deleteCopiesKept")}</p>
		</div>
	{/if}
	{#snippet footer()}
		<button
			type="button"
			class="btn-secondary"
			onclick={() => (open = false)}>{t("sidebar.modals.cancel")}</button
		>
		<button
			type="button"
			class="btn-primary"
			style="background: var(--color-error); color: var(--color-on-error);"
			onclick={onconfirm}
			>{exclusive.length > 0
				? t("sidebar.modals.deleteExclusiveBtn")
				: t("sidebar.modals.deleteBtn")}</button
		>
	{/snippet}
</ModalBase>

<style>
	.exclusive-warning {
		margin-top: 10px;
		padding: 10px 12px;
		border: 1px solid var(--warning, #f59e0b);
		border-radius: var(--border-radius-sm);
		color: var(--text-secondary);
		font-size: 0.8rem;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.exclusive-warning p {
		margin: 0;
	}
	.delete-names {
		margin: 0;
		padding-left: 18px;
		color: var(--text-primary);
	}
</style>
