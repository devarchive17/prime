<script lang="ts">
	import { getDisplayIconSrc, getLoaderLogo } from "#lib/icons/logos.js";
	import type { InstanceDto } from "#lib/types/types.js";

	let { instance, size = 24 }: { instance: InstanceDto; size?: number } =
		$props();

	// Sin icono propio (p. ej. importado de un ZIP Legacy) se usa el logo del
	// loader en vez de la inicial del nombre.
	const src = $derived(
		instance.icon
			? getDisplayIconSrc(instance.icon)
			: getLoaderLogo(instance.loader),
	);
</script>

<span class="instance-icon" style="--icon-size: {size}px" aria-hidden="true">
	<img
		{src}
		alt=""
		loading="lazy"
		decoding="async"
		width={size}
		height={size}
	/>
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
</style>
