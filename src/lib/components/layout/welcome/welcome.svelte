<script lang="ts">
	import { onMount, onDestroy, tick } from "svelte";
	import { t } from "#lib/i18n/index.js";
	import { launcherStore, showError } from "#lib/state/state.svelte.js";
	import { lazyComponent } from "#lib/utils/lazyComponent.svelte.js";
	import { saveSettings } from "#lib/api/launcherService.js";
	import CloseIcon from "#lib/icons/CloseIcon.svelte";
	import TutorialTipContent from "./TutorialTipContent.svelte";
	import TutorialTipFooter from "./TutorialTipFooter.svelte";
	import TutorialMascot from "./TutorialMascot.svelte";
	import ModalBase from "../ModalBase.svelte";
	import {
		ACCOUNT_PROVIDERS,
		type AccountProvider,
	} from "#lib/utils/accountProviders.js";

	interface Step {
		sel: string;
		key: string;
		pos?: "right" | "left" | "center";
		onEnter?: () => void;
		measureDelay?: number;
		// Celda 0-11 del sprite de expresiones de Papi Moai.
		expression?: number;
		hero?: boolean;
	}

	type TourMode = "brief" | "full" | null;

	let {
		open = $bindable(false),
		onclose,
		onopensettings,
	}: {
		open: boolean;
		onclose?: () => void;
		onopensettings?: () => void;
	} = $props();

	const MODE_STEP: Step = {
		sel: "body",
		key: "mode",
		pos: "center",
		expression: 9,
	};
	const LICENSE_STEP: Step = {
		sel: "body",
		key: "slide9",
		pos: "center",
		expression: 0,
	};
	const WELCOME_STEP: Step = {
		sel: "[data-tutorial='sidebar-header']",
		key: "slide1",
		hero: true,
	};
	const ACCOUNT_STEP: Step = {
		sel: "[data-tutorial='user-profile']",
		key: "slide2",
		pos: "right",
		expression: 4,
	};

	const BRIEF_STEPS: Step[] = [
		WELCOME_STEP,
		ACCOUNT_STEP,
		{
			sel: "[data-tutorial='create-instance']",
			key: "slide4",
			expression: 6,
		},
		{
			sel: "[data-tutorial='settings']",
			key: "slide6",
			expression: 7,
		},
		LICENSE_STEP,
	];

	const FULL_STEPS: Step[] = [
		WELCOME_STEP,
		ACCOUNT_STEP,
		{
			sel: "[data-tutorial='view-instances']",
			key: "slideView",
			expression: 1,
		},
		{
			sel: "[data-tutorial='instance-list']",
			key: "slide3",
			expression: 0,
		},
		{
			sel: "[data-tutorial='create-instance']",
			key: "slide4",
			expression: 6,
		},
		{
			sel: "[data-tutorial='download-versions']",
			key: "slide5",
			expression: 8,
		},
		{
			sel: "[data-tutorial='download-content']",
			key: "slideContent",
			expression: 2,
		},
		{ sel: "body", key: "slideInside", pos: "center", expression: 11 },
		{ sel: "[data-tutorial='settings']", key: "slide6", expression: 7 },
		{
			sel: "[data-tutorial='settings-tabs']",
			key: "slide7",
			expression: 9,
			measureDelay: 400,
			onEnter: () => {
				onopensettings?.();
			},
		},
		{
			sel: "[data-tutorial='settings-scroll']",
			key: "slide8",
			expression: 1,
			measureDelay: 400,
			onEnter: () => {
				const javaTab = document.querySelector(
					"[data-tutorial='tab-java']",
				) as HTMLElement;
				if (javaTab) javaTab.click();
			},
		},
		LICENSE_STEP,
	];

	let tourMode = $state<TourMode>(null);
	const steps = $derived<Step[]>(
		tourMode === "brief"
			? [MODE_STEP, ...BRIEF_STEPS]
			: tourMode === "full"
				? [MODE_STEP, ...FULL_STEPS]
				: [MODE_STEP],
	);

	let currentStep = $state(0);
	let active = $state(false);
	let positioning = $state(false);
	let sx = $state(0);
	let sy = $state(0);
	let sw = $state(0);
	let sh = $state(0);
	let tx = $state(0);
	let ty = $state(0);
	let tipEl: HTMLElement | undefined = $state();
	let tipLeft = $state(false);
	let missingTarget = $state(false);
	let showSkipConfirmation = $state(false);
	let skipping = $state(false);
	let accountProvider = $state<AccountProvider | null>(null);
	const accountSetupPanel = lazyComponent(
		() => import("../auth/AccountSetup.svelte"),
		() => accountProvider !== null,
		(error) => {
			accountProvider = null;
			showError(t("errors.title"), String(error));
		},
	);
	const AccountSetup = $derived(accountSetupPanel.component);
	const isAccountStep = $derived(steps[currentStep]?.key === "slide2");
	const isModeStep = $derived(steps[currentStep]?.key === "mode");
	const activeUser = $derived(
		launcherStore.settings.user[launcherStore.settings.active_user_idx],
	);

	let closeTimer: ReturnType<typeof setTimeout> | undefined;
	let stepTimer: ReturnType<typeof setTimeout> | undefined;
	let rAFId: number | undefined;
	let measureTimer: ReturnType<typeof setTimeout> | undefined;

	const isLicenseStep = $derived(steps[currentStep]?.key === "slide9");
	const isCentered = $derived(
		steps[currentStep]?.pos === "center" || missingTarget,
	);
	const canFinish = $derived(
		!isLicenseStep || launcherStore.settings.license_accepted,
	);
	const canSkip = $derived(
		!isLicenseStep || launcherStore.settings.license_accepted,
	);

	function closeTutorial() {
		active = false;
		closeTimer = setTimeout(() => {
			open = false;
			onclose?.();
		}, 150);
	}

	function requestSkip() {
		if (!canSkip || skipping || accountProvider) return;
		showSkipConfirmation = true;
	}

	async function skipTutorial() {
		if (!showSkipConfirmation || skipping) return;
		showSkipConfirmation = false;
		if (!launcherStore.settings.license_accepted) {
			// Sin modo todavía no hay pasos detrás del selector: se entra por
			// el tour completo y se salta directo a la licencia.
			tourMode ??= "full";
			const tour = tourMode === "brief" ? BRIEF_STEPS : FULL_STEPS;
			goToStep(tour.length);
			return;
		}
		skipping = true;
		try {
			launcherStore.settings.show_tutorial = false;
			await saveSettings();
			closeTutorial();
		} finally {
			skipping = false;
		}
	}

	async function finishTutorial() {
		if (!canFinish) return;
		if (isLicenseStep) {
			launcherStore.settings.license_accepted = true;
		}
		launcherStore.settings.show_tutorial = false;
		await saveSettings();
		closeTutorial();
	}

	function goToStep(i: number) {
		if (i === currentStep || accountProvider) return;
		clearTimeout(stepTimer);
		positioning = true;
		stepTimer = setTimeout(() => {
			currentStep = i;
		}, 150);
	}

	function selectMode(mode: Exclude<TourMode, null>) {
		tourMode = mode;
		goToStep(1);
	}

	function next() {
		if (currentStep < steps.length - 1) goToStep(currentStep + 1);
	}
	function prev() {
		if (currentStep > 0) goToStep(currentStep - 1);
	}

	function expandTools() {
		try {
			for (const key of ["sidebar-tools", "sidebar-download-content"]) {
				if (localStorage.getItem(key) !== "true") {
					localStorage.setItem(key, "true");
				}
			}
		} catch {
			/* localStorage not available */
		}
	}

	function updatePosition() {
		const step = steps[currentStep];
		if (!step) return;
		const el = document.querySelector(step.sel);
		const r = el?.getBoundingClientRect();
		const gap = 12;
		const m = 10;
		const tipBounds = tipEl?.getBoundingClientRect();
		const tipW = tipBounds?.width || 280;
		const tipH = tipBounds?.height || 150;
		missingTarget = !r || r.width === 0 || r.height === 0;

		if (step.pos === "center" || missingTarget || !r) {
			sx = 0;
			sy = 0;
			sw = window.innerWidth;
			sh = window.innerHeight;
			tipLeft = false;
			tx = Math.max(m, (window.innerWidth - tipW) / 2);
			ty = Math.max(m, (window.innerHeight - tipH) / 2);
			return;
		}

		sx = r.left - 4;
		sy = r.top - 4;
		sw = r.width + 8;
		sh = r.height + 8;

		const spaceRight = window.innerWidth - r.right;
		const spaceLeft = r.left;
		const needed = tipW + gap + m;
		const preferRight = spaceRight >= needed;
		const preferLeft = spaceLeft >= needed;
		let left: boolean;
		if (preferRight && !preferLeft) left = false;
		else if (preferLeft && !preferRight) left = true;
		else left = spaceRight >= spaceLeft ? false : true;

		if (step.pos === "left") left = true;
		else if (step.pos === "right") left = false;

		tipLeft = left;

		let x = left ? r.left - tipW - gap : r.right + gap;
		let y = r.top + r.height / 2;

		y = Math.max(m, Math.min(y - tipH / 2, window.innerHeight - tipH - m));

		if (left && x < m) {
			x = r.right + gap;
			tipLeft = false;
		} else if (!left && x + tipW + m > window.innerWidth) {
			x = r.left - tipW - gap;
			tipLeft = true;
		}

		tx = Math.max(m, Math.min(x, window.innerWidth - tipW - m));
		ty = y;
	}

	$effect(() => {
		if (!tipEl) return;
		const observer = new ResizeObserver(() => {
			if (active) updatePosition();
		});
		observer.observe(tipEl);
		return () => observer.disconnect();
	});

	$effect(() => {
		if (!open || active) return;
		// Cada apertura vuelve a ofrecer la elección breve/completo.
		tourMode = null;
		currentStep = 0;
		expandTools();
		positioning = true;
		rAFId = requestAnimationFrame(() => {
			active = true;
		});
	});

	$effect(() => {
		if (!active) return;
		const step = steps[currentStep];
		if (!step) return;
		if (step.onEnter) step.onEnter();
		const resume = step.measureDelay
			? new Promise((r) => {
					measureTimer = setTimeout(r, step.measureDelay);
				})
			: Promise.resolve();
		tick()
			.then(() => resume)
			.then(updatePosition)
			.then(() => {
				positioning = false;
			});
	});

	function onResize() {
		if (active && !positioning) updatePosition();
	}

	onMount(() => window.addEventListener("resize", onResize));
	onDestroy(() => {
		window.removeEventListener("resize", onResize);
		clearTimeout(closeTimer);
		clearTimeout(stepTimer);
		cancelAnimationFrame(rAFId!);
		clearTimeout(measureTimer);
	});
</script>

{#if open}
	<div
		class="tut-overlay"
		class:visible={active}
		class:dim={!tipLeft}
		onclick={requestSkip}
		role="presentation"
	>
		<div
			class="tut-spotlight"
			style="--sx:{sx}px;--sy:{sy}px;--sw:{sw}px;--sh:{sh}px"
		></div>
	</div>

	<div
		class="tut-tip"
		class:visible={active}
		class:fading={positioning}
		class:left={tipLeft}
		class:center={isCentered}
		class:account-step={isAccountStep || isModeStep}
		style="--tx:{tx}px;--ty:{ty}px"
		bind:this={tipEl}
		role="dialog"
		inert={showSkipConfirmation || skipping || accountProvider !== null}
	>
		<div class="tut-arrow"></div>

		{#if canSkip}
			<button
				type="button"
				class="tut-close"
				onclick={requestSkip}
				aria-label={t("tutorial.skip")}
			>
				<CloseIcon size={20} />
			</button>
		{/if}

		<TutorialTipContent
			stepKey={steps[currentStep].key}
			isFirstStep={steps[currentStep]?.key === "slide1"}
			{isLicenseStep}
			expression={steps[currentStep]?.expression ?? 0}
			hero={steps[currentStep]?.hero ?? false}
		/>
		{#if isModeStep}
			<div class="tut-options">
				<button
					type="button"
					class="btn-primary tut-option"
					onclick={() => selectMode("brief")}
				>
					{t("tutorial.brief")}
					<span>{t("tutorial.briefDesc")}</span>
				</button>
				<button
					type="button"
					class="btn-secondary tut-option"
					onclick={() => selectMode("full")}
				>
					{t("tutorial.full")}
					<span>{t("tutorial.fullDesc")}</span>
				</button>
			</div>
		{/if}
		{#if isAccountStep}
			<div class="account-options">
				{#each ACCOUNT_PROVIDERS as provider (provider)}
					<button
						type="button"
						class="btn-secondary account-option"
						onclick={() => (accountProvider = provider)}
					>
						{t(`userMenu.accountSetup.${provider}`)}
					</button>
				{/each}
			</div>
			{#if activeUser}
				<p class="account-note" role="status">
					{t("tutorial.accounts.active", {
						name: activeUser.username,
					})}
				</p>
			{/if}
			<p class="account-note">{t("tutorial.accounts.later")}</p>
		{/if}

		{#if !isModeStep}
			<TutorialTipFooter
				currentStep={currentStep - 1}
				totalSteps={steps.length - 1}
				onprev={prev}
				onnext={next}
				ongoToStep={(i) => goToStep(i + 1)}
				onfinish={finishTutorial}
				{canFinish}
			/>
		{/if}
		{#if canSkip}
			<button
				type="button"
				class="btn-secondary tut-btn tut-skip"
				onclick={requestSkip}
			>
				{t("tutorial.skipTutorial")}
			</button>
		{/if}
	</div>

	{#if accountProvider && AccountSetup}
		<AccountSetup
			provider={accountProvider}
			onclose={() => (accountProvider = null)}
		/>
	{/if}

	<ModalBase
		bind:open={showSkipConfirmation}
		title={t("tutorial.skipConfirmTitle")}
	>
		<div class="tut-skip-mascot">
			<TutorialMascot expression={5} />
		</div>
		<p class="confirmation-message">
			{t("tutorial.skipConfirmDesc")}
		</p>
		{#if !launcherStore.settings.license_accepted}
			<p class="confirmation-message">
				{t("tutorial.skipLicenseNotice")}
			</p>
		{/if}
		{#snippet footer()}
			<button
				type="button"
				class="btn-secondary"
				onclick={() => (showSkipConfirmation = false)}
			>
				{t("tutorial.continueTutorial")}
			</button>
			<button type="button" class="btn-primary" onclick={skipTutorial}>
				{t("tutorial.confirmSkip")}
			</button>
		{/snippet}
	</ModalBase>
{/if}

<style>
	.tut-tip.account-step {
		width: min(380px, calc(100vw - 20px));
		max-height: calc(100vh - 20px);
		box-sizing: border-box;
		overflow-y: auto;
	}

	.account-options {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 8px;
	}

	.account-option {
		padding: 10px;
		white-space: normal;
	}

	.account-option:last-child {
		grid-column: 1 / -1;
	}

	.account-note {
		margin: 0;
		font-size: 0.78rem;
		color: var(--text-secondary);
		overflow-wrap: anywhere;
	}

	.tut-options {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 8px;
	}

	.tut-option {
		padding: 10px;
		white-space: normal;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}

	.tut-option span {
		font-size: 0.7rem;
		font-weight: 400;
		opacity: 0.8;
	}

	.tut-skip-mascot {
		display: flex;
		justify-content: center;
		margin-bottom: 4px;
	}

	.tut-skip {
		align-self: flex-end;
	}

	.tut-tip {
		opacity: 0;
		transform: translateY(8px);
		transition:
			opacity 150ms ease,
			transform 150ms ease;
		pointer-events: none;
	}
	.tut-tip.visible {
		opacity: 1;
		transform: translateY(0);
		pointer-events: auto;
	}
	.tut-tip.visible.fading {
		opacity: 0;
		transform: translateY(8px);
	}
</style>
