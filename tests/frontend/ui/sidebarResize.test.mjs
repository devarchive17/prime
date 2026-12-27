import { afterEach, beforeEach, expect, mock, test } from "bun:test";
import {
	clampSidebarWidth,
	readSidebarWidth,
	resolveSidebarDrag,
	sidebarMaxWidth,
	sidebarResize,
	storeSidebarWidth,
	SIDEBAR_COMPACT_WIDTH,
	SIDEBAR_MAX_WIDTH,
	SIDEBAR_MIN_WIDTH,
} from "../../../src/lib/utils/sidebarResize.ts";

const globals = [
	"localStorage",
	"document",
	"requestAnimationFrame",
	"cancelAnimationFrame",
];
let originals, stored, rootClasses, frames, node, listeners, options, action;

beforeEach(() => {
	originals = globals.map((name) => [
		name,
		Object.getOwnPropertyDescriptor(globalThis, name),
	]);
	const define = (name, value) =>
		Object.defineProperty(globalThis, name, { value, configurable: true });

	stored = new Map();
	define("localStorage", {
		getItem: (key) => stored.get(key) ?? null,
		setItem: (key, value) => stored.set(key, value),
	});
	rootClasses = new Set();
	define("document", {
		documentElement: {
			classList: {
				add: (name) => rootClasses.add(name),
				remove: (name) => rootClasses.delete(name),
			},
		},
	});
	frames = new Map();
	let nextFrame = 1;
	define("requestAnimationFrame", (callback) => {
		frames.set(nextFrame, callback);
		return nextFrame++;
	});
	define("cancelAnimationFrame", (id) => frames.delete(id));

	listeners = new Map();
	node = {
		parentElement: { getBoundingClientRect: () => ({ width: 260 }) },
		setPointerCapture: mock(() => {}),
		addEventListener: (type, listener) => listeners.set(type, listener),
		removeEventListener: (type) => listeners.delete(type),
	};
	options = {
		onstart: mock(() => {}),
		onresize: mock(() => {}),
		onend: mock(() => {}),
		onstep: mock(() => {}),
	};
	action = sidebarResize(node, options);
});

afterEach(() => {
	action.destroy();
	for (const [name, descriptor] of originals) {
		if (descriptor) Object.defineProperty(globalThis, name, descriptor);
		else delete globalThis[name];
	}
});

function pointer(type, clientX, extra = {}) {
	listeners.get(type)?.({
		pointerId: 1,
		isPrimary: true,
		button: 0,
		clientX,
		preventDefault() {},
		...extra,
	});
}

function runFrames() {
	const pending = [...frames.values()];
	frames.clear();
	for (const callback of pending) callback();
}

test("clamps the width between the minimum and the maximum", () => {
	expect(clampSidebarWidth(40)).toBe(SIDEBAR_MIN_WIDTH);
	expect(clampSidebarWidth(900)).toBe(SIDEBAR_MAX_WIDTH);
	expect(clampSidebarWidth(240.6)).toBe(241);
	expect(clampSidebarWidth(450, 400)).toBe(400);
});

test("never takes more than half of a narrow window", () => {
	expect(sidebarMaxWidth(1920)).toBe(SIDEBAR_MAX_WIDTH);
	expect(sidebarMaxWidth(801)).toBe(400);
	expect(sidebarMaxWidth(200)).toBe(SIDEBAR_MIN_WIDTH);
});

test("dragging holds at the minimum before switching to compact", () => {
	expect(resolveSidebarDrag(300, 460)).toBe(300);
	expect(resolveSidebarDrag(SIDEBAR_MIN_WIDTH - 20, 460)).toBe(
		SIDEBAR_MIN_WIDTH,
	);
	expect(resolveSidebarDrag(SIDEBAR_COMPACT_WIDTH + 10, 460)).toBeNull();
});

test("restores a stored width and clamps it to the limits", () => {
	storeSidebarWidth(320);
	expect(readSidebarWidth()).toBe(320);
	stored.set("sidebarWidth", "9999");
	expect(readSidebarWidth()).toBe(SIDEBAR_MAX_WIDTH);
	stored.set("sidebarWidth", "90");
	expect(readSidebarWidth()).toBe(SIDEBAR_MIN_WIDTH);
});

test("falls back to the theme width when nothing valid is stored", () => {
	expect(readSidebarWidth()).toBeNull();
	for (const value of ["", "abc", "NaN", "Infinity", "-50", "0", "null"]) {
		stored.set("sidebarWidth", value);
		expect(readSidebarWidth()).toBeNull();
	}
	localStorage.getItem = () => {
		throw new Error("blocked");
	};
	expect(readSidebarWidth()).toBeNull();
});

test("a click without movement does not resize", () => {
	pointer("pointerdown", 260);
	pointer("pointermove", 260);
	pointer("pointerup", 260);
	expect(options.onstart).not.toHaveBeenCalled();
	expect(options.onend).not.toHaveBeenCalled();
	expect(rootClasses.size).toBe(0);
});

test("coalesces moves per frame and applies the last one on release", () => {
	pointer("pointerdown", 260);
	expect(rootClasses.has("sidebar-resizing")).toBe(true);
	pointer("pointermove", 280);
	pointer("pointermove", 300);
	runFrames();
	expect(options.onresize.mock.calls).toEqual([[300]]);

	pointer("pointermove", 330);
	pointer("pointerup", 330);
	pointer("lostpointercapture", 330);
	expect(options.onresize).toHaveBeenLastCalledWith(330);
	expect(options.onstart).toHaveBeenCalledTimes(1);
	expect(options.onend).toHaveBeenCalledTimes(1);
	expect(rootClasses.size).toBe(0);
	expect(frames.size).toBe(0);
});

test("ignores secondary buttons and other pointers", () => {
	pointer("pointerdown", 260, { button: 2 });
	expect(node.setPointerCapture).not.toHaveBeenCalled();
	pointer("pointerdown", 260);
	pointer("pointermove", 300, { pointerId: 2 });
	expect(options.onstart).not.toHaveBeenCalled();
});

test("arrow keys step the width and Shift takes a larger step", () => {
	const key = (name, shiftKey = false) => {
		const event = { key: name, shiftKey, preventDefault: mock(() => {}) };
		listeners.get("keydown")(event);
		return event.preventDefault.mock.calls.length;
	};
	expect(key("ArrowRight")).toBe(1);
	expect(key("ArrowLeft", true)).toBe(1);
	expect(key("Tab")).toBe(0);
	expect(options.onstep.mock.calls).toEqual([[24], [-64]]);
});

test("destroying mid-drag clears the global state", () => {
	pointer("pointerdown", 260);
	pointer("pointermove", 300);
	action.destroy();
	expect(rootClasses.size).toBe(0);
	expect(frames.size).toBe(0);
	expect(listeners.size).toBe(0);
});
