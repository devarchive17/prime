export type StartupMode = "lastContainer" | "clean" | "lastTab" | "quickMenu";

export type MainView =
	"containers" | "instance" | "profile" | "clean" | "download" | "empty";

export const STARTUP_MODES: StartupMode[] = [
	"lastContainer",
	"clean",
	"lastTab",
	"quickMenu",
];

export function normalizeStartupMode(value: unknown): StartupMode {
	return STARTUP_MODES.includes(value as StartupMode)
		? (value as StartupMode)
		: "quickMenu";
}

export function normalizeMainView(value: unknown): MainView {
	const views: MainView[] = [
		"containers",
		"instance",
		"profile",
		"clean",
		"download",
		"empty",
	];
	return views.includes(value as MainView)
		? (value as MainView)
		: "containers";
}

export interface StartupPlan {
	view: MainView;
	/** false solo en limpio: no restaurar la selección anterior. */
	keepSelection: boolean;
}

/** Resuelve la pantalla inicial según el modo elegido en Ajustes > Personalizar > Inicio. */
export function resolveStartupView(
	mode: unknown,
	lastView: unknown,
	hasSelectedInstance: boolean,
): StartupPlan {
	const m = normalizeStartupMode(mode);
	if (m === "clean") return { view: "clean", keepSelection: false };
	// Menú rápido: pantalla limpia, pero el último contenedor queda preseleccionado.
	if (m === "quickMenu") return { view: "clean", keepSelection: true };
	if (m === "lastTab") {
		const view = normalizeMainView(lastView);
		if (view === "instance" && !hasSelectedInstance) {
			return { view: "containers", keepSelection: true };
		}
		if (view === "clean") return { view: "clean", keepSelection: false };
		if (view === "empty")
			return { view: "containers", keepSelection: true };
		return { view, keepSelection: true };
	}
	return { view: "containers", keepSelection: true };
}
