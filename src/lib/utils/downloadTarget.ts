export type DownloadContentKind = "market" | "resources" | "shaderpacks";

export type DownloadTarget<T extends { uuid: string }> =
	| { status: "selected"; instance: T }
	| { status: "choose" }
	| { status: "empty" };

/** La instancia seleccionada manda; sin selección válida hay que elegir una. */
export function resolveDownloadTarget<T extends { uuid: string }>(
	selectedId: string | null | undefined,
	instances: T[],
): DownloadTarget<T> {
	const selected = selectedId
		? instances.find((i) => i.uuid === selectedId)
		: undefined;
	if (selected) return { status: "selected", instance: selected };
	return instances.length > 0 ? { status: "choose" } : { status: "empty" };
}
