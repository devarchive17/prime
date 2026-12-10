<script lang="ts">
	import { launcherStore } from "#lib/state/state.svelte.js";
	import { t } from "#lib/i18n/index.js";
	import Select from "#lib/components/layout/Select.svelte";
	import {
		STARTUP_MODES,
		normalizeStartupMode,
	} from "#lib/utils/startupMode.js";
	import "./controls.css";

	let { onsave }: { onsave: () => Promise<void> } = $props();

	const mode = $derived(
		normalizeStartupMode(launcherStore.settings.startup_mode),
	);

	const options = STARTUP_MODES.map((value) => ({
		value,
		label: t(`settings.startup.modes.${value}.label`),
	}));

	function change(value: string) {
		launcherStore.settings.startup_mode = normalizeStartupMode(value);
		void onsave();
	}
</script>

<div class="startup-settings settings-controls">
	<div class="startup-field">
		<Select
			id="startup-mode"
			label={t("settings.startup.mode")}
			value={mode}
			{options}
			onchange={change}
		/>
		<p class="qm-ram-hint">
			{t(`settings.startup.modes.${mode}.hint`)}
		</p>
	</div>
</div>

<style>
	.startup-settings {
		display: flex;
		flex-direction: column;
		padding-top: 10px;
	}
	.startup-field {
		min-width: 0;
	}
	.startup-field :global(.qm-ram-hint) {
		margin-top: 6px;
	}
</style>
