import type { ContainerCard } from "#lib/api/papiInstances.js";

export type PapiSortMode =
	"manual" | "az" | "za" | "recent" | "oldest" | "mostMods";

export function filterCards(
	cards: ContainerCard[],
	query: string,
): ContainerCard[] {
	const q = query.trim().toLocaleLowerCase();
	if (!q) return [...cards];
	return cards.filter(
		(c) =>
			c.name.toLocaleLowerCase().includes(q) ||
			c.version.toLocaleLowerCase().includes(q) ||
			c.loader.toLocaleLowerCase().includes(q),
	);
}

export function sortCards(
	cards: ContainerCard[],
	mode: PapiSortMode,
	order: string[],
): ContainerCard[] {
	const list = [...cards];
	switch (mode) {
		case "az":
			list.sort((a, b) => a.name.localeCompare(b.name));
			break;
		case "za":
			list.sort((a, b) => b.name.localeCompare(a.name));
			break;
		case "recent":
			list.sort((a, b) => b.createdAt - a.createdAt);
			break;
		case "oldest":
			list.sort((a, b) => a.createdAt - b.createdAt);
			break;
		case "mostMods":
			list.sort(
				(a, b) =>
					b.counts.mods - a.counts.mods ||
					a.name.localeCompare(b.name),
			);
			break;
		case "manual": {
			const index = new Map(order.map((id, i) => [id, i]));
			list.sort((a, b) => {
				const ai = index.get(a.id) ?? Number.MAX_SAFE_INTEGER;
				const bi = index.get(b.id) ?? Number.MAX_SAFE_INTEGER;
				return ai - bi || a.name.localeCompare(b.name);
			});
			break;
		}
	}
	return list;
}

export function moveItem(
	ids: string[],
	fromId: string,
	toId: string,
): string[] {
	const from = ids.indexOf(fromId);
	const to = ids.indexOf(toId);
	if (from < 0 || to < 0 || from === to) return [...ids];
	const next = [...ids];
	const [moved] = next.splice(from, 1);
	next.splice(to, 0, moved);
	return next;
}

/** Extrae la versión de Minecraft de ids tipo `fabric-loader-x-1.21`. */
export function minecraftVersion(version: string): string {
	const fabricOrQuilt = version.match(
		/^(?:fabric|quilt)-loader-[\d.]+-(.+?)(?:-(?:fabric|quilt))?$/,
	);
	if (fabricOrQuilt) return fabricOrQuilt[1];
	for (const separator of ["-neoforge-", "-forge-", "-OptiFine_"]) {
		const index = version.indexOf(separator);
		if (index >= 0) return version.slice(0, index);
	}
	return version;
}

export function formatDate(seconds: number): string {
	if (!seconds) return "—";
	const date = new Date(seconds * 1000);
	return Number.isNaN(date.getTime()) ? "—" : date.toLocaleDateString();
}

export function toggleFavorite(ids: string[], id: string): string[] {
	return ids.includes(id) ? ids.filter((x) => x !== id) : [...ids, id];
}

/** Ids favoritos que todavía existen; el resto se ignora. */
export function visibleFavorites(
	ids: string[],
	existing: Set<string>,
): string[] {
	return ids.filter((id) => existing.has(id));
}

export function withoutInstance(ids: string[], id: string): string[] {
	return ids.filter((x) => x !== id);
}
