<script lang="ts">
	import { t } from "#lib/i18n/index.js";
	import {
		launchPercent,
		launchStage,
	} from "#lib/state/launchProgress.svelte.js";

	let { instanceId }: { instanceId: string } = $props();

	const stage = $derived(launchStage(instanceId));
	const percent = $derived(
		stage === undefined ? undefined : launchPercent(stage),
	);
	const indeterminate = $derived(percent === undefined || percent === null);
</script>

<div
	class="launch-progress"
	class:visible={stage !== undefined}
	aria-hidden={stage === undefined}
>
	<div
		class="launch-track"
		role="progressbar"
		aria-label={t("papiInstances.loadingMinecraft")}
		aria-valuemin={indeterminate ? undefined : 0}
		aria-valuemax={indeterminate ? undefined : 100}
		aria-valuenow={indeterminate ? undefined : percent}
	>
		{#if stage !== undefined}
			{#if indeterminate}
				<div class="launch-indeterminate"></div>
			{:else}
				<div class="launch-fill" style:width="{percent}%"></div>
			{/if}
		{/if}
	</div>
	<span
		class="launch-label"
		class:shown={stage !== undefined && indeterminate}
	>
		{t("papiInstances.loadingMinecraft")}
	</span>
</div>

<style>
	.launch-progress {
		display: flex;
		flex-direction: column;
		gap: 4px;
		height: 20px;
		box-sizing: border-box;
		visibility: hidden;
		opacity: 0;
		transition: opacity 0.15s ease;
	}
	.launch-progress.visible {
		visibility: visible;
		opacity: 1;
	}
	.launch-track {
		position: relative;
		height: 4px;
		border-radius: 2px;
		background: color-mix(in srgb, var(--accent) 18%, transparent);
		overflow: hidden;
	}
	.launch-fill {
		height: 100%;
		border-radius: inherit;
		background: var(--accent);
		transition: width 0.25s ease;
	}
	.launch-indeterminate {
		position: absolute;
		top: 0;
		bottom: 0;
		width: 40%;
		border-radius: inherit;
		background: var(--accent);
		animation: launch-indeterminate 1.1s ease-in-out infinite;
	}
	@keyframes launch-indeterminate {
		from {
			transform: translateX(-100%);
		}
		to {
			transform: translateX(350%);
		}
	}
	.launch-label {
		font-size: 0.7rem;
		line-height: 1;
		color: var(--text-secondary);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		visibility: hidden;
	}
	.launch-label.shown {
		visibility: visible;
	}
	@media (prefers-reduced-motion: reduce) {
		.launch-indeterminate {
			width: 100%;
			opacity: 0.6;
			animation: none;
		}
		.launch-fill {
			transition: none;
		}
	}
</style>
