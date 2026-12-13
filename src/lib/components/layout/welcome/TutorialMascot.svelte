<script lang="ts">
	let {
		expression = 0,
		hero = false,
	}: { expression?: number; hero?: boolean } = $props();

	// Sprite 4x3: cada celda ocupa 25% x 33.333% de la hoja.
	const col = $derived(((expression % 4) + 4) % 4);
	const row = $derived(Math.floor((((expression % 12) + 12) % 12) / 4));
	const position = $derived(`${col * 33.333}% ${row * 50}%`);
</script>

{#if hero}
	<img
		class="tut-mascot-hero"
		src="/images/tutorial/sigmamoai.webp"
		alt=""
		aria-hidden="true"
		width="512"
		height="686"
		decoding="async"
	/>
{:else}
	<span
		class="tut-mascot"
		aria-hidden="true"
		style="background-position:{position}"
	></span>
{/if}
