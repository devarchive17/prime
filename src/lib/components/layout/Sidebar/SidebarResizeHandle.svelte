<script lang="ts">
	import { innerWidth } from "svelte/reactivity/window";
	import { t } from "#lib/i18n/index.js";
	import {
		clampSidebarWidth,
		resolveSidebarDrag,
		sidebarMaxWidth,
		sidebarResize,
		storeSidebarWidth,
		SIDEBAR_COMPACT_WIDTH,
		SIDEBAR_MAX_WIDTH,
		SIDEBAR_MIN_WIDTH,
	} from "#lib/utils/sidebarResize.js";

	interface Props {
		mode: "normal" | "compact";
		width: number | null;
		resizing: boolean;
		/** Ancho en pantalla; hace falta mientras manda el del tema. */
		currentWidth: number;
	}

	let {
		mode = $bindable(),
		width = $bindable(),
		resizing = $bindable(),
		currentWidth,
	}: Props = $props();

	const max = $derived(
		sidebarMaxWidth(innerWidth.current ?? SIDEBAR_MAX_WIDTH * 2),
	);
	let widthBeforeDrag: number | null = null;

	function startDrag() {
		widthBeforeDrag = width;
		resizing = true;
	}

	function drag(pointerWidth: number) {
		const next = resolveSidebarDrag(pointerWidth, max);
		mode = next === null ? "compact" : "normal";
		// Al contraer se conserva el ancho previo para cuando se vuelva a abrir.
		width = next ?? widthBeforeDrag;
	}

	function endDrag() {
		resizing = false;
		if (width !== null) storeSidebarWidth(width);
	}

	function step(delta: number) {
		if (mode === "compact") {
			if (delta > 0) mode = "normal";
			return;
		}
		const from = Math.min(width ?? currentWidth, max);
		if (delta < 0 && from <= SIDEBAR_MIN_WIDTH) {
			mode = "compact";
			return;
		}
		width = clampSidebarWidth(from + delta, max);
		storeSidebarWidth(width);
	}
</script>

<div
	class="sidebar-resize-handle"
	class:resizing
	use:sidebarResize={{
		onstart: startDrag,
		onresize: drag,
		onend: endDrag,
		onstep: step,
	}}
	role="slider"
	aria-label={t("sidebar.resize")}
	aria-orientation="horizontal"
	aria-valuemin={SIDEBAR_COMPACT_WIDTH}
	aria-valuemax={max}
	aria-valuenow={Math.round(currentWidth)}
	tabindex="0"
></div>

<style>
	/* Queda por fuera del borde y debajo del botón de contraer (z-index 10). */
	.sidebar-resize-handle {
		position: absolute;
		top: 0;
		bottom: 0;
		left: calc(100% - 1px);
		width: 7px;
		z-index: 9;
		cursor: col-resize;
		touch-action: none;
		outline: none;
	}

	.sidebar-resize-handle::after {
		content: "";
		position: absolute;
		inset: 0 auto 0 1px;
		width: 2px;
		background: var(--accent);
		opacity: 0;
		transition: opacity 0.15s ease;
	}

	.sidebar-resize-handle:hover::after,
	.sidebar-resize-handle.resizing::after {
		opacity: 0.55;
	}

	.sidebar-resize-handle:focus-visible::after {
		opacity: 1;
	}

	:global(html.sidebar-resizing),
	:global(html.sidebar-resizing *) {
		cursor: col-resize !important;
		user-select: none !important;
	}

	@media (prefers-reduced-motion: reduce) {
		.sidebar-resize-handle::after {
			transition: none;
		}
	}

	/* Con este ancho la sidebar ya se contrae sola por CSS. */
	@media (max-width: 650px) {
		.sidebar-resize-handle {
			display: none;
		}
	}
</style>
