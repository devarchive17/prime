import { matchesQuery } from "#lib/utils/fuzzySearch.js";
import type {
	AvailableContent,
	ContainerContentEntry,
	ContentKind,
	ContentStorage,
} from "#lib/api/containerContent.js";

export type ContentSort = "az" | "za" | "recent";

export const CONTENT_KINDS: ContentKind[] = [
	"mod",
	"resourcepack",
	"shaderpack",
	"world",
];

/** Mismos iconos que los botones de descarga de la sidebar, por tipo de contenido. */
export const KIND_ICONS: Record<string, string> = {
	mod: "instance:market",
	resourcepack: "ui:resources",
	shaderpack: "ui:shaders",
	world: "instance:worlds",
};

export function sortEntries(
	entries: ContainerContentEntry[],
	sort: ContentSort,
): ContainerContentEntry[] {
	const list = [...entries];
	if (sort === "az")
		list.sort((a, b) => a.fileName.localeCompare(b.fileName));
	else if (sort === "za")
		list.sort((a, b) => b.fileName.localeCompare(a.fileName));
	else list.sort((a, b) => b.addedAt - a.addedAt);
	return list;
}

export function filterEntries(
	entries: ContainerContentEntry[],
	kind: ContentKind,
	search: string,
	sort: ContentSort,
): ContainerContentEntry[] {
	return sortEntries(
		entries.filter(
			(e) => e.kind === kind && matchesQuery(search, [e.fileName]),
		),
		sort,
	);
}

export function isPackLockedEntry(entry: ContainerContentEntry): boolean {
	return entry.packLocked === true;
}

export function splitPackEntries(
	entries: ContainerContentEntry[],
	locked = true,
): {
	pack: ContainerContentEntry[];
	user: ContainerContentEntry[];
} {
	if (!locked) return { pack: [], user: [...entries] };
	const pack: ContainerContentEntry[] = [];
	const user: ContainerContentEntry[] = [];
	for (const entry of entries) {
		(isPackLockedEntry(entry) ? pack : user).push(entry);
	}
	return { pack, user };
}

export function isAlreadyAdded(
	item: AvailableContent,
	entries: ContainerContentEntry[],
): boolean {
	return entries.some((e) => e.kind === item.kind && e.id === item.id);
}

export function filterAvailable(
	items: AvailableContent[],
	kind: ContentKind,
	search: string,
): AvailableContent[] {
	return items
		.filter((i) => i.kind === kind && matchesQuery(search, [i.fileName]))
		.sort((a, b) => a.fileName.localeCompare(b.fileName));
}

export function selectAvailableForContainer(
	items: AvailableContent[],
	instanceId: string,
	storage: ContentStorage,
): AvailableContent[] {
	const byId = new Map<string, AvailableContent>();
	const ownExclusive = (item: AvailableContent) =>
		storage === "exclusive" &&
		item.exclusive &&
		item.instanceId === instanceId;
	for (const item of items) {
		const key = `${item.kind}:${item.id}`;
		const current = byId.get(key);
		if (!current) {
			byId.set(key, item);
			continue;
		}
		if (ownExclusive(item) && !ownExclusive(current)) {
			byId.set(key, item);
		} else if (
			!ownExclusive(current) &&
			current.origin !== "store" &&
			item.origin === "store"
		) {
			byId.set(key, item);
		}
	}
	return [...byId.values()];
}
