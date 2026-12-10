<script lang="ts">
	import Icon from "#lib/icons/Icon.svelte";
	import { getDisplayIconSrc } from "#lib/icons/logos.js";
	import type { InstanceDto } from "#lib/types/types.js";

	let { instance, size = 24 }: { instance: InstanceDto; size?: number } =
		$props();

	const generic = $derived(!instance.icon);
	const initial = $derived(
		instance.name.trim().charAt(0).toUpperCase() || "?",
	);
</script>

<span
	class="instance-icon"
	style="--icon-size: {size}px; --icon-font: {Math.round(size * 0.55)}px"
	aria-hidden="true"
>
	{#if generic}
		<Icon name="brand:cubic" {size} />
		<span class="icon-initial">{initial}</span>
	{:else}
		<img
			src={getDisplayIconSrc(instance.icon)}
			alt=""
			loading="lazy"
			decoding="async"
			width={size}
			height={size}
		/>
	{/if}
</span>

<style>
	.instance-icon {
		position: relative;
		flex-shrink: 0;
		width: var(--icon-size);
		height: var(--icon-size);
		display: flex;
		align-items: center;
		justify-content: center;
		border-radius: var(--border-radius-sm);
		color: var(--text-primary);
	}
	.instance-icon img {
		display: block;
		width: 100%;
		height: 100%;
		border-radius: inherit;
		object-fit: contain;
	}
	.icon-initial {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		font-size: var(--icon-font);
		font-weight: 700;
		line-height: 1;
		color: var(--text-primary);
		pointer-events: none;
	}
</style>
