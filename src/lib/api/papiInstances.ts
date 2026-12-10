import { invoke } from "@tauri-apps/api/core";

export interface ContainerCounts {
	mods: number;
	worlds: number;
	resourcepacks: number;
	shaderpacks: number;
}

export interface ContainerCard {
	id: string;
	name: string;
	version: string;
	loader: string;
	createdAt: number;
	description: string;
	counts: ContainerCounts;
	broken: boolean;
}

export function listContainerCards(): Promise<ContainerCard[]> {
	return invoke("list_container_cards");
}

export function setInstanceDescription(
	id: string,
	description: string,
): Promise<void> {
	return invoke("set_instance_description", { id, description });
}
