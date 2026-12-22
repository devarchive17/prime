<script lang="ts">
	import { t } from "#lib/i18n/index.js";
	import type { ContentStorage } from "#lib/api/containerContent.js";

	let {
		mode,
		label,
		importedFrom = null,
	}: {
		mode: ContentStorage;
		label?: string;
		importedFrom?: string | null;
	} = $props();

	const text = $derived(
		importedFrom
			? t("containerContent.badgeImported", { name: importedFrom })
			: (label ??
					(mode === "exclusive"
						? t("containerContent.badgeExclusive")
						: t("containerContent.badgeGlobal"))),
	);
	const tooltip = $derived(
		importedFrom
			? t("containerContent.badgeImportedTooltip", { name: importedFrom })
			: mode === "exclusive"
				? t("containerContent.badgeExclusiveTooltip")
				: t("containerContent.badgeGlobalTooltip"),
	);
	const tone = $derived(importedFrom ? "imported" : mode);
</script>

<span class="storage-badge {tone}" title={tooltip}>{text}</span>

<style>
	.storage-badge {
		flex-shrink: 0;
		padding: 2px 7px;
		border: 1px solid currentColor;
		border-radius: var(--border-radius-sm);
		font-size: 0.7rem;
		line-height: 1.3;
		white-space: nowrap;
		max-width: 190px;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.global {
		color: var(--accent-primary);
		background: color-mix(in srgb, var(--accent-primary) 12%, transparent);
	}
	.exclusive {
		color: var(--warning, #f59e0b);
		background: color-mix(
			in srgb,
			var(--warning, #f59e0b) 12%,
			transparent
		);
	}
	.imported {
		color: var(--text-primary);
		background: color-mix(in srgb, var(--text-primary) 8%, transparent);
	}
</style>
