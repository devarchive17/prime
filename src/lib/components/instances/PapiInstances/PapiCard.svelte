<script lang="ts">
	import { t } from "#lib/i18n/index.js";
	import Icon from "#lib/icons/Icon.svelte";
	import type { ContainerCard } from "#lib/api/papiInstances.js";
	import type { InstanceDto } from "#lib/types/types.js";
	import InstanceIcon from "#lib/components/instances/InstanceIcon.svelte";
	import LaunchProgress from "#lib/components/ui/LaunchProgress.svelte";
	import { formatDate, minecraftVersion } from "#lib/utils/papiInstances.js";

	let {
		card,
		instance,
		selected,
		favorite,
		dragOver = false,
		onselect,
		ontogglefavorite,
		onpointerdown,
	}: {
		card: ContainerCard;
		instance: InstanceDto | null;
		selected: boolean;
		favorite: boolean;
		dragOver?: boolean;
		onselect: () => void;
		ontogglefavorite: () => void;
		onpointerdown?: (e: PointerEvent, id: string) => void;
	} = $props();

	const loaderLabel = $derived(
		card.loader.charAt(0).toUpperCase() + card.loader.slice(1),
	);
	const stats = $derived([
		{ label: t("containerContent.kinds.mod"), value: card.counts.mods },
		{ label: t("papiInstances.worlds"), value: card.counts.worlds },
		{
			label: t("containerContent.kinds.resourcepack"),
			value: card.counts.resourcepacks,
		},
		{
			label: t("containerContent.kinds.shaderpack"),
			value: card.counts.shaderpacks,
		},
	]);
</script>

<!-- La selección por teclado la cubre el botón de cabecera; este div solo extiende el clic del ratón a toda la tarjeta. -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
	class="papi-card"
	class:selected
	class:drag-over={dragOver}
	data-card-id={card.id}
	onpointerdown={(e) => onpointerdown?.(e, card.id)}
	onclick={(e) => {
		if (!(e.target as HTMLElement).closest("button")) onselect();
	}}
>
	<button
		type="button"
		class="card-head-btn"
		aria-pressed={selected}
		onclick={onselect}
	>
		<span class="card-head">
			{#if instance}<InstanceIcon {instance} size={40} />{/if}
			<span class="card-titles">
				<span class="card-name" title={card.name}>{card.name}</span>
				<span class="card-sub"
					>Minecraft {minecraftVersion(card.version)} · {loaderLabel}</span
				>
			</span>
		</span>
	</button>
	<button
		type="button"
		class="star-btn"
		class:favorite
		aria-pressed={favorite}
		aria-label={favorite
			? t("papiInstances.favoriteRemove", { name: card.name })
			: t("papiInstances.favoriteAdd", { name: card.name })}
		title={favorite
			? t("papiInstances.favoriteRemove", { name: card.name })
			: t("papiInstances.favoriteAdd", { name: card.name })}
		onclick={ontogglefavorite}
		onpointerdown={(e) => e.stopPropagation()}
	>
		<Icon name={favorite ? "ui:star-filled" : "ui:star"} size={16} />
	</button>
	{#if card.broken}
		<span
			class="broken-badge"
			role="img"
			title={t("containerContent.broken")}
			aria-label={t("containerContent.broken")}>!</span
		>
	{/if}
	<span class="card-stats">
		{#each stats as stat (stat.label)}
			<span class="stat">
				<span class="stat-value">{stat.value}</span>
				<span class="stat-label">{stat.label}</span>
			</span>
		{/each}
	</span>
	<span class="card-date">{formatDate(card.createdAt)}</span>
	<LaunchProgress instanceId={card.id} />
</div>

<style>
	.papi-card {
		position: relative;
		display: flex;
		flex-direction: column;
		gap: 10px;
		width: 100%;
		text-align: left;
		font-size: 0.85rem;
		color: var(--text-primary);
		background: var(--bg-card);
		border: 1px solid var(--border);
		border-radius: var(--border-radius-lg);
		padding: 14px;
		box-sizing: border-box;
		cursor: grab;
		touch-action: none;
	}
	.papi-card:active {
		cursor: grabbing;
	}
	.papi-card.selected {
		border-color: var(--accent-primary);
		box-shadow: 0 0 0 2px rgba(var(--accent-rgb), 0.15);
	}
	.papi-card.drag-over {
		border-style: dashed;
	}
	.card-head-btn {
		display: block;
		width: 100%;
		text-align: left;
		font: inherit;
		color: inherit;
		background: transparent;
		border: none;
		padding: 0;
		cursor: pointer;
	}
	.card-head-btn:focus-visible,
	.star-btn:focus-visible {
		outline: 2px solid var(--accent-primary);
		outline-offset: 2px;
	}
	.card-head {
		display: flex;
		align-items: center;
		gap: 10px;
		min-width: 0;
	}
	.card-titles {
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-width: 0;
		flex: 1;
	}
	.card-name {
		font-weight: 600;
		font-size: 0.92rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.card-sub {
		font-size: 0.78rem;
		color: var(--text-secondary);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.star-btn {
		position: absolute;
		top: 10px;
		right: 10px;
		display: grid;
		place-items: center;
		width: 28px;
		height: 28px;
		border: 1px solid transparent;
		border-radius: var(--border-radius-sm);
		background: transparent;
		color: var(--text-tertiary);
		cursor: pointer;
	}
	.star-btn:hover {
		background: var(--bg-item-active);
		color: var(--text-primary);
	}
	.star-btn.favorite {
		color: var(--color-warning, #e8b93e);
	}
	.card-stats {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 6px 12px;
	}
	.stat {
		display: flex;
		align-items: baseline;
		gap: 6px;
		min-width: 0;
	}
	.stat-value {
		font-weight: 700;
		font-size: 0.9rem;
	}
	.stat-label {
		font-size: 0.72rem;
		color: var(--text-secondary);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.card-date {
		font-size: 0.75rem;
		color: var(--text-tertiary);
	}
	.broken-badge {
		position: absolute;
		top: 42px;
		right: 14px;
		display: grid;
		place-items: center;
		width: 20px;
		height: 20px;
		border-radius: 50%;
		border: 1px solid var(--error, #ef6464);
		color: var(--error, #ef6464);
		font-size: 0.75rem;
		font-weight: 700;
	}
</style>
