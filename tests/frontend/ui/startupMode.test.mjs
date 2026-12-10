import { expect, test } from "bun:test";
import {
	normalizeMainView,
	normalizeStartupMode,
	resolveStartupView,
} from "../../../src/lib/utils/startupMode.ts";

test("modo desconocido vuelve al menú rápido (default)", () => {
	expect(normalizeStartupMode("otro")).toBe("quickMenu");
	expect(normalizeStartupMode(undefined)).toBe("quickMenu");
	expect(resolveStartupView("otro", "profile", true)).toEqual({
		view: "clean",
		keepSelection: true,
	});
});

test("último contenedor siempre abre Contenedores conservando la selección", () => {
	expect(resolveStartupView("lastContainer", "clean", true)).toEqual({
		view: "containers",
		keepSelection: true,
	});
});

test("limpio abre la pantalla limpia sin selección", () => {
	expect(resolveStartupView("clean", "instance", true)).toEqual({
		view: "clean",
		keepSelection: false,
	});
});

test("menú rápido abre limpio pero conserva el último contenedor preseleccionado", () => {
	expect(resolveStartupView("quickMenu", "profile", true)).toEqual({
		view: "clean",
		keepSelection: true,
	});
});

test("última pestaña restaura la superficie guardada", () => {
	expect(resolveStartupView("lastTab", "profile", false)).toEqual({
		view: "profile",
		keepSelection: true,
	});
	expect(resolveStartupView("lastTab", "download", false)).toEqual({
		view: "download",
		keepSelection: true,
	});
	expect(resolveStartupView("lastTab", "clean", true)).toEqual({
		view: "clean",
		keepSelection: false,
	});
});

test("última pestaña en instancia sin selección válida cae a Contenedores", () => {
	expect(resolveStartupView("lastTab", "instance", false)).toEqual({
		view: "containers",
		keepSelection: true,
	});
	expect(resolveStartupView("lastTab", "instance", true)).toEqual({
		view: "instance",
		keepSelection: true,
	});
});

test("vista guardada desconocida o vacía cae a Contenedores", () => {
	expect(normalizeMainView("nope")).toBe("containers");
	expect(resolveStartupView("lastTab", "empty", true)).toEqual({
		view: "containers",
		keepSelection: true,
	});
});
