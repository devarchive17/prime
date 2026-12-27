import type { Action } from "svelte/action";

/** Coincide con el ancho de `.sidebar-container.compact`. */
export const SIDEBAR_COMPACT_WIDTH = 70;
/** Con menos, el botón "Ver contenedores" se parte en dos líneas. */
export const SIDEBAR_MIN_WIDTH = 220;
export const SIDEBAR_MAX_WIDTH = 460;
/** Por debajo de este punto, el arrastre pasa al modo compacto. */
const SIDEBAR_SNAP_WIDTH = (SIDEBAR_COMPACT_WIDTH + SIDEBAR_MIN_WIDTH) / 2;
const STORAGE_KEY = "sidebarWidth";

/** La sidebar nunca pasa de media ventana, igual que el `50vw` de `+page.svelte`. */
export function sidebarMaxWidth(viewportWidth: number): number {
	return Math.max(
		SIDEBAR_MIN_WIDTH,
		Math.min(SIDEBAR_MAX_WIDTH, Math.floor(viewportWidth / 2)),
	);
}

export function clampSidebarWidth(
	width: number,
	max = SIDEBAR_MAX_WIDTH,
): number {
	return Math.min(max, Math.max(SIDEBAR_MIN_WIDTH, Math.round(width)));
}

/** Ancho para la posición del puntero, o `null` si corresponde el modo compacto. */
export function resolveSidebarDrag(width: number, max: number): number | null {
	return width < SIDEBAR_SNAP_WIDTH ? null : clampSidebarWidth(width, max);
}

/** `null` significa que manda el `--sidebar-width` del tema. */
export function readSidebarWidth(): number | null {
	try {
		const width = Number(localStorage.getItem(STORAGE_KEY));
		return Number.isFinite(width) && width > 0
			? clampSidebarWidth(width)
			: null;
	} catch {
		return null;
	}
}

export function storeSidebarWidth(width: number) {
	localStorage.setItem(STORAGE_KEY, String(width));
}

interface SidebarResizeOptions {
	onstart: () => void;
	/** Recibe el ancho sin limitar que pide el puntero. */
	onresize: (width: number) => void;
	onend: () => void;
	onstep: (delta: number) => void;
}

/**
 * Arrastre y teclado para cambiar el ancho de la sidebar. Mide el contenedor
 * padre. Un clic sin movimiento no inicia el gesto, para no fijar el ancho.
 */
export const sidebarResize: Action<HTMLElement, SidebarResizeOptions> = (
	node,
	initial,
) => {
	let options = initial;
	let pointerId: number | null = null;
	let startX = 0;
	let startWidth = 0;
	let pendingX = 0;
	let frame = 0;
	let moved = false;

	function applyWidth() {
		frame = 0;
		options.onresize(startWidth + pendingX - startX);
	}

	function stopGesture() {
		cancelAnimationFrame(frame);
		frame = 0;
		pointerId = null;
		document.documentElement.classList.remove("sidebar-resizing");
	}

	function onPointerDown(event: PointerEvent) {
		if (!event.isPrimary || event.button !== 0 || pointerId !== null)
			return;
		event.preventDefault();
		node.setPointerCapture(event.pointerId);
		pointerId = event.pointerId;
		startX = event.clientX;
		startWidth = node.parentElement!.getBoundingClientRect().width;
		moved = false;
		document.documentElement.classList.add("sidebar-resizing");
	}

	function onPointerMove(event: PointerEvent) {
		if (event.pointerId !== pointerId) return;
		if (!moved) {
			if (event.clientX === startX) return;
			moved = true;
			options.onstart();
		}
		pendingX = event.clientX;
		frame ||= requestAnimationFrame(applyWidth);
	}

	function finish(event: PointerEvent) {
		if (event.pointerId !== pointerId) return;
		const pending = frame !== 0;
		stopGesture();
		if (pending) applyWidth();
		if (moved) options.onend();
	}

	function onKeydown(event: KeyboardEvent) {
		if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
		event.preventDefault();
		const step = event.shiftKey ? 64 : 24;
		options.onstep(event.key === "ArrowRight" ? step : -step);
	}

	node.addEventListener("pointerdown", onPointerDown);
	node.addEventListener("pointermove", onPointerMove);
	node.addEventListener("pointerup", finish);
	node.addEventListener("pointercancel", finish);
	node.addEventListener("lostpointercapture", finish);
	node.addEventListener("keydown", onKeydown);

	return {
		update(next) {
			options = next;
		},
		destroy() {
			stopGesture();
			node.removeEventListener("pointerdown", onPointerDown);
			node.removeEventListener("pointermove", onPointerMove);
			node.removeEventListener("pointerup", finish);
			node.removeEventListener("pointercancel", finish);
			node.removeEventListener("lostpointercapture", finish);
			node.removeEventListener("keydown", onKeydown);
		},
	};
};
