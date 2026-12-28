<script lang="ts">
	import { onMount, onDestroy } from "svelte";
	import { SvelteSet } from "svelte/reactivity";
	import { lazyComponent } from "#lib/utils/lazyComponent.svelte.js";
	import "../styles/App.css";
	import { launcherStore } from "#lib/state/state.svelte.js";
	import {
		getVersions,
		syncSettings,
		initEventListeners,
		destroyEventListeners,
		onAppEvent,
	} from "#lib/api/launcherService.js";
	import type { InstanceDto } from "#lib/types/types.js";
	import Sidebar from "#lib/components/layout/Sidebar/Sidebar.svelte";
	import SidebarCompact from "#lib/components/layout/Sidebar/SidebarCompact.svelte";
	import SidebarResizeHandle from "#lib/components/layout/Sidebar/SidebarResizeHandle.svelte";
	import InstanceView from "#lib/components/instances/InstanceView/InstanceView.svelte";
	import Drawer from "#lib/components/layout/Drawer.svelte";
	import ModalBase from "#lib/components/layout/ModalBase.svelte";
	import NotificationContainer from "#lib/components/ui/NotificationContainer.svelte";
	import JreInstallPrompt from "#lib/components/ui/JreInstallPrompt.svelte";
	import CreateInstanceSkeleton from "#lib/components/instances/CreateInstanceModal/CreateInstanceSkeleton.svelte";
	import InstanceViewSkeleton from "#lib/components/instances/InstanceView/InstanceViewSkeleton.svelte";
	import ProfileViewSkeleton from "#lib/components/profiles/ProfileViewSkeleton.svelte";
	import SettingsSkeleton from "#lib/components/settings/SettingsSkeleton.svelte";
	import InstanceDrawerSkeleton from "#lib/components/instances/InstanceDrawer/InstanceDrawerSkeleton.svelte";
	import VersionDownloaderSkeleton from "#lib/components/layout/VersionDownloader/VersionDownloaderSkeleton.svelte";
	import UpdateModalSkeleton from "#lib/components/ui/UpdateModalSkeleton.svelte";
	import { getAccountProvider } from "#lib/utils/accountProviders.js";
	import { updaterState } from "#lib/state/updaterState.svelte.js";
	import Icon from "#lib/icons/Icon.svelte";
	import {
		initDiscordPresence,
		setDiscordPresenceStrings,
	} from "#lib/api/cubicApi.js";
	import { t } from "#lib/i18n/index.js";
	import {
		applyTheme,
		importThemeZip,
		import_theme_cbth,
	} from "#lib/api/themeManager.js";
	import {
		detectCubicData,
		type CubicDetection,
	} from "#lib/api/cubicImport.js";
	import { startAutoUpdates } from "#lib/api/updaterServices.js";
	import { saveSettings } from "#lib/api/launcherService.js";
	import {
		applyCustomWallpaper,
		wallpaperOverride,
	} from "#lib/api/wallpaper.js";
	import {
		applyWallpaperPalette,
		paletteWallpaperPath,
	} from "#lib/api/wallpaperTheme.js";
	import { showSuccess, showError } from "#lib/state/state.svelte.js";
	import { addContainerContent } from "#lib/api/containerContent.js";
	import { animDuration } from "#lib/utils/animations.js";
	import { readSidebarWidth } from "#lib/utils/sidebarResize.js";
	import {
		resolveDownloadTarget,
		type DownloadContentKind,
	} from "#lib/utils/downloadTarget.js";
	import Select from "#lib/components/layout/Select.svelte";
	import QuickLaunchMenu from "#lib/components/instances/PapiInstances/QuickLaunchMenu.svelte";
	import { resolveStartupView } from "#lib/utils/startupMode.js";
	import {
		applyInterfaceScale,
		applyInterfaceDensity,
		applyInterfaceFont,
	} from "#lib/api/interfaceAppearance.js";
	import { interfacePreferences } from "#lib/utils/interfacePreferences.js";
	import { injectProjectFonts } from "#lib/fonts/projectFonts.js";

	const logParams = $derived.by(() => {
		if (typeof window === "undefined") return null;
		const params = new URLSearchParams(window.location.search);
		const logId = params.get("log");
		if (!logId) return null;
		return {
			instanceId: decodeURIComponent(logId),
			instanceName: decodeURIComponent(params.get("name") || "Logs"),
			crashMode: params.get("crash") === "1",
		};
	});

	let selectedInstance = $state<InstanceDto | null>(null);
	let pendingModpackName = $state<string | null>(null);
	const selectedInstanceId = $derived(selectedInstance?.uuid);
	const lastSelectedInstanceKey = "lastSelectedInstanceId";
	const lastMainViewKey = "lastMainView";
	let sidebarMode = $state<"normal" | "compact">("normal");
	let sidebarWidth = $state(readSidebarWidth());
	let sidebarCurrentWidth = $state(0);
	let sidebarResizing = $state(false);
	let transitioning = $state(false);
	let quickMenuOpen = $state(false);
	let optionsProfileCreateNonce = $state(0);
	let instanceEditorOpen = $state(false);
	let unlistenInstanceCreated: (() => void) | undefined;
	const startupInstanceIds = new SvelteSet<string>();
	let versionDownloaderOpen = $state(false);
	let openCreateModal = $state(false);
	let showProfileView = $state(false);
	let showPapiInstances = $state(true);
	let showCleanHome = $state(false);
	let createBaseline = $state<string[] | null>(null);
	let wallpaperPaletteKey = "";

	function openCreateInstance() {
		createBaseline = launcherStore.loadedInstances.map((i) => i.uuid);
		openCreateModal = true;
	}
	let droppedMrpackPath = $state<string | null>(null);
	let droppedInstanceZipPath = $state<string | null>(null);
	let isDragOver = $state(false);
	let dragPaths = $state<string[]>([]);
	let editingInstance = $state<InstanceDto | null>(null);
	let showTutorial = $state(false);
	const settingsPanel = lazyComponent(
		() => import("#lib/components/settings/Settings.svelte"),
		() => quickMenuOpen,
		(error) => {
			quickMenuOpen = false;
			showError(t("errors.title"), String(error));
		},
	);
	const SettingsComponent = $derived(settingsPanel.component);

	const versionPanel = lazyComponent(
		() =>
			import("#lib/components/layout/VersionDownloader/VersionDownloader.svelte"),
		() => versionDownloaderOpen,
		(error) => {
			versionDownloaderOpen = false;
			showError(t("errors.title"), String(error));
		},
	);
	const VersionDownloaderComponent = $derived(versionPanel.component);

	const createPanel = lazyComponent(
		() =>
			import("#lib/components/instances/CreateInstanceModal/CreateInstanceModal.svelte"),
		() => openCreateModal,
		(error) => {
			openCreateModal = false;
			showError(t("errors.title"), String(error));
		},
	);
	const CreateInstanceModal = $derived(createPanel.component);

	const editorPanel = lazyComponent(
		() =>
			import("#lib/components/instances/InstanceDrawer/InstanceDrawer.svelte"),
		() => instanceEditorOpen,
		(error) => {
			instanceEditorOpen = false;
			showError(t("errors.title"), String(error));
		},
	);
	const InstanceDrawer = $derived(editorPanel.component);

	const profilePanel = lazyComponent(
		() => import("#lib/components/profiles/ProfileView.svelte"),
		() => showProfileView,
		(error) => {
			showProfileView = false;
			showError(t("errors.title"), String(error));
		},
	);
	const ProfileView = $derived(profilePanel.component);

	const papiPanel = lazyComponent(
		() =>
			import("#lib/components/instances/PapiInstances/PapiInstancesView.svelte"),
		() => showPapiInstances && !showProfileView,
		(error) => {
			showPapiInstances = false;
			showCleanHome = false;
			showError(t("errors.title"), String(error));
		},
	);
	const PapiInstancesView = $derived(papiPanel.component);
	let papiRefreshTick = $state(0);
	let papiRefreshing = $state(false);
	let downloadSection = $state<DownloadContentKind | null>(null);
	let marketInitialSource = $state<string | null>(null);
	let downloadNonce = $state(0);
	let pickingDownloadInstance = $state(false);
	let downloadPickValue = $state("");

	const downloadInstanceOptions = $derived(
		launcherStore.loadedInstances.map((i) => ({
			value: i.uuid,
			label: i.name,
			subtitle: `${i.version} · ${i.loader}`,
		})),
	);

	function openDownloadContent(kind: DownloadContentKind) {
		const target = resolveDownloadTarget(
			selectedInstance?.uuid,
			launcherStore.loadedInstances,
		);
		downloadSection = kind;
		showProfileView = false;
		showPapiInstances = false;
		showCleanHome = false;
		if (target.status === "selected") {
			pickingDownloadInstance = false;
			downloadNonce++;
		} else {
			pickingDownloadInstance = true;
			downloadPickValue = "";
		}
	}

	function pickDownloadInstance(id: string) {
		const instance = launcherStore.loadedInstances.find(
			(i) => i.uuid === id,
		);
		if (!instance) return;
		selectedInstance = instance;
		pickingDownloadInstance = false;
		downloadNonce++;
	}

	function clearDownloadContent() {
		downloadSection = null;
		marketInitialSource = null;
		pickingDownloadInstance = false;
		downloadPickValue = "";
	}

	function backToContainers() {
		clearDownloadContent();
		showPapiInstances = true;
		showCleanHome = false;
	}

	const tutorialPanel = lazyComponent(
		() => import("#lib/components/layout/welcome/welcome.svelte"),
		() => showTutorial,
		(error) => {
			showTutorial = false;
			showError(t("errors.title"), String(error));
		},
	);
	const Tutorial = $derived(tutorialPanel.component);

	let logError = $state("");
	const logPanel = lazyComponent(
		() => import("#lib/components/log/LogWindow.svelte"),
		() => logParams !== null,
		(error) => {
			logError = String(error);
		},
	);
	const LogWindow = $derived(logPanel.component);

	const updatePanel = lazyComponent(
		() => import("#lib/components/ui/UpdateModal.svelte"),
		() => !logParams && updaterState.open,
		(error) => {
			updaterState.open = false;
			showError(t("errors.title"), String(error));
		},
	);
	const UpdateModal = $derived(updatePanel.component);

	const accountSetupPanel = lazyComponent(
		() => import("#lib/components/layout/auth/AccountSetup.svelte"),
		() => !logParams && launcherStore.reauthPrompt !== null,
		(error) => {
			launcherStore.reauthPrompt = null;
			showError(t("errors.title"), String(error));
		},
	);
	const AccountSetup = $derived(accountSetupPanel.component);

	const sidebarTransitionDuration = $derived(animDuration(0.35, 0.05));
	const interfaceScale = $derived(
		interfacePreferences(launcherStore.settings.interface_preferences)
			.scale,
	);
	const interfaceDensity = $derived(
		interfacePreferences(launcherStore.settings.interface_preferences)
			.density,
	);
	const interfaceFont = $derived(
		interfacePreferences(launcherStore.settings.interface_preferences).font,
	);

	$effect(() => {
		void applyInterfaceScale(interfaceScale).catch((error) => {
			showError(t("settings.interface.scaleError"), String(error));
		});
	});

	$effect(() => {
		applyInterfaceDensity(interfaceDensity);
	});

	$effect(() => {
		applyInterfaceFont(interfaceFont);
	});
	onDestroy(() => {
		if (typeof document !== "undefined") applyInterfaceDensity("theme");
	});

	$effect(() => {
		if (typeof document === "undefined") return;
		const html = document.documentElement;
		const s = launcherStore.settings;
		html.toggleAttribute("data-reduce-motion", s.reduce_animations);
		html.toggleAttribute("data-no-blur", s.disable_blur_effects);
		html.toggleAttribute(
			"data-no-infinite-animations",
			s.disable_infinite_animations,
		);
		html.toggleAttribute(
			"data-no-background-image",
			s.disable_background_image,
		);
	});

	let unlistenDragDrop: (() => void) | undefined;
	let settingsReady = $state(false);
	let startupReady = $state(false);
	let destroyed = false;

	$effect(() => {
		if (
			!logParams &&
			settingsReady &&
			launcherStore.settings.auto_updates &&
			!showTutorial
		) {
			return startAutoUpdates();
		}
	});

	let cubicData = $state.raw<CubicDetection | null>(null);
	let cubicDataChecked = false;
	const cubicImportPanel = lazyComponent(
		() => import("#lib/components/cubicImport/CubicImportPrompt.svelte"),
		() => cubicData !== null,
		(error) => {
			cubicData = null;
			showError(t("errors.title"), String(error));
		},
	);
	const CubicImportPrompt = $derived(cubicImportPanel.component);

	$effect(() => {
		if (logParams || !settingsReady || showTutorial || cubicDataChecked)
			return;
		cubicDataChecked = true;
		detectCubicData()
			.then((found) => {
				if (!destroyed && found?.pending) cubicData = found;
			})
			.catch((error) =>
				console.warn("Could not look for CubicLauncher data", error),
			);
	});

	onMount(async () => {
		window.__cubicBooted = true;
		injectProjectFonts();
		initEventListeners(logParams ? "logs" : "main");
		if (logParams) {
			await syncSettings();
			return;
		}

		try {
			if (localStorage.getItem("sidebarMode") === "compact")
				sidebarMode = "compact";
		} catch {
			/* Storage may be unavailable; startup must still continue. */
		}

		// Updates depend on settings, not on a successful instance/version scan.
		const settings = syncSettings()
			.then(() => {
				if (destroyed) return;
				showTutorial =
					launcherStore.settings.show_tutorial ||
					!launcherStore.settings.license_accepted;
				settingsReady = true;
			})
			.catch((error) => {
				console.warn("Could not load startup settings", error);
				if (!destroyed) settingsReady = true;
			});
		// Installed versions are only needed by the downloader and instance
		// editor. Loading them here delays reopening after a game exits.
		await Promise.allSettled([settings, getVersions()]);
		if (destroyed) return;

		if (!logParams && !selectedInstance) {
			const storedInstanceId = localStorage.getItem(
				lastSelectedInstanceKey,
			);
			selectedInstance =
				launcherStore.loadedInstances.find(
					(instance) => instance.uuid === storedInstanceId,
				) ?? null;
			const plan = resolveStartupView(
				launcherStore.settings.startup_mode,
				localStorage.getItem(lastMainViewKey),
				selectedInstance !== null,
			);
			if (!plan.keepSelection) selectedInstance = null;
			if (plan.view === "clean") {
				showPapiInstances = false;
				showCleanHome = true;
			} else if (plan.view === "profile") {
				showProfileView = true;
			} else if (plan.view === "instance") {
				showPapiInstances = false;
			} else if (plan.view === "download") {
				showPapiInstances = false;
				pickingDownloadInstance = true;
			}
		}
		startupReady = true;
		for (const inst of launcherStore.loadedInstances)
			startupInstanceIds.add(inst.uuid);

		if (launcherStore.settings.discord_presence) {
			initDiscordPresence();
		}

		unlistenInstanceCreated = onAppEvent("InstanceCreated", (payload) => {
			if (destroyed || !startupReady) return;
			const data = (
				payload as {
					data?: { id?: string; dto?: InstanceDto };
				}
			).data;
			const id = data?.id;
			if (!id || startupInstanceIds.has(id)) return;
			const inst = launcherStore.loadedInstances.find(
				(i) => i.uuid === id,
			);
			if (!inst) return;
			startupInstanceIds.add(id);
			selectedInstance = inst;
			showProfileView = false;
			showPapiInstances = true;
			showCleanHome = false;
		});

		setupDragDrop();
	});

	onDestroy(() => {
		destroyed = true;
		destroyEventListeners();
		unlistenDragDrop?.();
		unlistenInstanceCreated?.();
	});

	$effect(() => {
		const theme = launcherStore.settings.theme;
		if (theme) {
			applyTheme(theme);
		}
	});

	$effect(() => {
		const settings = launcherStore.settings;
		const path = wallpaperOverride(
			settings.wallpaper_mode,
			settings.custom_wallpaper,
		);
		applyCustomWallpaper(path, settings.wallpaper_opacity);

		const palettePath = paletteWallpaperPath(settings);
		const key = `${settings.theme}|${palettePath ?? ""}`;
		if (key === wallpaperPaletteKey) return;
		wallpaperPaletteKey = key;
		void applyWallpaperPalette(settings.theme, palettePath);
	});

	$effect(() => {
		if (logParams) return;
		const idle = t("discord.presence.idle");
		const playing = t("discord.presence.playing", {
			name: "{name}",
		});
		void setDiscordPresenceStrings(playing, idle);
	});

	$effect(() => {
		if (!logParams) localStorage.setItem("sidebarMode", sidebarMode);
	});

	$effect(() => {
		// Track only the UUID so status updates do not trigger storage writes.
		if (!logParams && selectedInstanceId) {
			localStorage.setItem(lastSelectedInstanceKey, selectedInstanceId);
		}
	});

	const mainSurface = $derived(
		showProfileView
			? "profile"
			: showPapiInstances
				? "containers"
				: pickingDownloadInstance
					? "download"
					: showCleanHome
						? "clean"
						: selectedInstance
							? "instance"
							: "empty",
	);
	$effect(() => {
		if (!logParams && startupReady)
			localStorage.setItem(lastMainViewKey, mainSurface);
	});

	$effect(() => {
		if (!createBaseline || openCreateModal) return;
		const baseline = createBaseline;
		const fresh =
			launcherStore.loadedInstances.find(
				(i) => !baseline.includes(i.uuid),
			) ??
			(pendingModpackName
				? launcherStore.loadedInstances.find(
						(i) => i.name === pendingModpackName,
					)
				: undefined);
		createBaseline = null;
		const pendingInstall = launcherStore.pendingContainerInstall;
		launcherStore.pendingContainerInstall = null;
		if (fresh) {
			selectedInstance = fresh;
			showProfileView = false;
			showPapiInstances = true;
			showCleanHome = false;
			pendingModpackName = null;
			if (pendingInstall) {
				void (async () => {
					const failures: string[] = [];
					for (const item of pendingInstall.items) {
						try {
							await addContainerContent(
								fresh.uuid,
								item.path,
								pendingInstall.kind,
								item.fileName,
							);
						} catch (e) {
							failures.push(`${item.fileName}: ${String(e)}`);
						}
					}
					papiRefreshTick++;
					if (failures.length > 0) {
						showError(t("errors.title"), failures.join("\n"));
					} else {
						showSuccess(
							t("containerContent.installedInContainer", {
								name: fresh.name,
							}),
							t("containerContent.downloadedToStore"),
						);
					}
				})();
			}
		}
	});

	async function setupDragDrop() {
		try {
			const { getCurrentWebview } =
				await import("@tauri-apps/api/webview");
			if (destroyed) return;
			const webview = getCurrentWebview();
			unlistenDragDrop = await webview.onDragDropEvent((event) => {
				if (destroyed) return;
				if (event.payload.type === "enter") {
					const payload = event.payload as { paths: string[] };
					dragPaths = payload.paths ?? [];
					isDragOver =
						dragPaths.length > 0 &&
						dragPaths.some(
							(p) =>
								p.endsWith(".mrpack") ||
								p.endsWith(".zip") ||
								p.endsWith(".cbth"),
						);
				} else if (event.payload.type === "leave") {
					isDragOver = false;
					dragPaths = [];
				} else if (event.payload.type === "drop") {
					isDragOver = false;
					const paths =
						(event.payload as { paths: string[] }).paths ?? [];
					const zipFile = paths.find((p: string) =>
						p.endsWith(".zip"),
					);
					const mrpackFile = paths.find((p: string) =>
						p.endsWith(".mrpack"),
					);
					const cbth = paths.find((p) => p.endsWith(".cbth"));
					if (zipFile) {
						handleZipDrop(zipFile);
					} else if (mrpackFile) {
						droppedMrpackPath = mrpackFile;
						droppedInstanceZipPath = null;
						openCreateModal = true;
					} else if (cbth) {
						handleCbthDrop(cbth);
					}
					dragPaths = [];
				}
			});
			if (destroyed) unlistenDragDrop();
		} catch (e) {
			console.warn("Drag-drop not available:", e);
		}
	}

	async function handleZipDrop(zipPath: string) {
		try {
			await importThemeZip(zipPath);
			showSuccess(
				t("themes.importSuccess"),
				t("themes.importSuccessMessage"),
			);
		} catch (e) {
			const msg = String(e);
			if (
				msg.includes("no se encontró theme.json") ||
				msg.includes("no theme.json") ||
				msg.includes("no se encontró Meta.toml")
			) {
				droppedMrpackPath = null;
				droppedInstanceZipPath = zipPath;
				openCreateModal = true;
			} else {
				showError(t("themes.importError"), msg);
			}
		}
	}

	async function handleCbthDrop(cbthPath: string) {
		try {
			await import_theme_cbth(cbthPath);
			showSuccess(
				t("themes.importSuccess"),
				t("themes.importSuccessMessage"),
			);
		} catch (e) {
			const msg = String(e);
			if (
				msg.includes("no se encontró theme.json") ||
				msg.includes("no theme.json") ||
				msg.includes("no se encontró Meta.toml")
			) {
				droppedMrpackPath = cbthPath;
				openCreateModal = true;
			} else {
				showError(t("themes.importError"), msg);
			}
		}
	}

	function toggleSidebar() {
		if (transitioning) return;
		transitioning = true;
		sidebarMode = sidebarMode === "normal" ? "compact" : "normal";
		setTimeout(() => {
			transitioning = false;
		}, 350);
	}

	function onTutorialClose() {
		launcherStore.settings.show_tutorial = false;
		saveSettings();
	}

	function selectPendingModpack() {
		if (!pendingModpackName) return;
		const instance = launcherStore.loadedInstances.find(
			(instance) => instance.name === pendingModpackName,
		);
		if (instance) {
			selectedInstance = instance;
			showProfileView = false;
			pendingModpackName = null;
		}
	}

	$effect(() => {
		selectPendingModpack();
	});

	$effect(() => {
		// The store entry is the live copy: the instance view resolves it by UUID,
		// so the snapshot only needs replacing on delete or a new overrides object.
		const instances = launcherStore.loadedInstances;
		const sel = selectedInstance;
		if (!sel) return;
		const updated = instances.find((i) => i.uuid === sel.uuid);
		if (updated && updated.overrides !== sel.overrides) {
			selectedInstance = updated;
		} else if (!updated) {
			selectedInstance = null;
		}
	});

	$effect(() => {
		const instances = launcherStore.loadedInstances;
		const ei = editingInstance;
		if (ei) {
			const updated = instances.find((i) => i.uuid === ei.uuid);
			if (updated && updated.overrides !== ei.overrides) {
				editingInstance = updated;
			} else if (!updated) {
				editingInstance = null;
			}
		}
	});
</script>

{#if logParams}
	{#if LogWindow}
		<LogWindow
			instanceId={logParams.instanceId}
			instanceName={logParams.instanceName}
			crashMode={logParams.crashMode}
		/>
	{:else if logError}
		<p role="alert">{t("errors.title")}: {logError}</p>
	{:else}
		<p role="status">{t("common.loading")}</p>
	{/if}
{:else}
	<div class="app-container" class:drag-over={isDragOver} data-part="app">
		{#if isDragOver}
			<div class="drag-overlay">
				<div class="drag-overlay-content">
					<div class="drag-icon">
						<Icon name="instance:box" size={48} />
					</div>
					<h2>{t("main.dropOverlayTitle")}</h2>
					<p>{t("main.dropOverlayDesc")}</p>
				</div>
			</div>
		{/if}

		<div
			class="sidebar-container"
			data-part="sidebar"
			class:compact={sidebarMode === "compact"}
			class:custom-width={sidebarWidth !== null}
			class:resizing={sidebarResizing}
			style="transition-duration: {sidebarTransitionDuration}s"
			style:--sidebar-custom-width={`${sidebarWidth}px`}
			bind:offsetWidth={sidebarCurrentWidth}
		>
			{#if sidebarMode === "normal"}
				<Sidebar
					bind:selectedInstance
					onopenquickmenu={() => (quickMenuOpen = true)}
					onopenprofileview={() => (showProfileView = true)}
					onopenversiondownloader={() =>
						(versionDownloaderOpen = true)}
					onopencreateinstance={openCreateInstance}
					onopeneditinstance={(inst) => {
						instanceEditorOpen = true;
						editingInstance = inst;
					}}
					oncollapse={toggleSidebar}
					onselectinstance={() => {
						clearDownloadContent();
						showProfileView = false;
						showPapiInstances = true;
						showCleanHome = false;
					}}
					onviewinstances={() => {
						clearDownloadContent();
						showProfileView = false;
						showPapiInstances = true;
						showCleanHome = false;
					}}
					papiActive={showPapiInstances && !showProfileView}
					ondownloadcontent={openDownloadContent}
					onrefreshpapi={() => papiRefreshTick++}
					refreshing={papiRefreshing}
				/>
			{:else}
				<SidebarCompact
					bind:selectedInstance
					onopenquickmenu={() => (quickMenuOpen = true)}
					onopenprofileview={() => (showProfileView = true)}
					onopenversiondownloader={() =>
						(versionDownloaderOpen = true)}
					onopencreateinstance={openCreateInstance}
					onopeneditinstance={(inst) => {
						instanceEditorOpen = true;
						editingInstance = inst;
					}}
					onexpand={toggleSidebar}
					onselectinstance={() => {
						clearDownloadContent();
						showProfileView = false;
						showPapiInstances = true;
						showCleanHome = false;
					}}
					onviewinstances={() => {
						clearDownloadContent();
						showProfileView = false;
						showPapiInstances = true;
						showCleanHome = false;
					}}
					papiActive={showPapiInstances && !showProfileView}
					ondownloadcontent={openDownloadContent}
					onrefreshpapi={() => papiRefreshTick++}
					refreshing={papiRefreshing}
				/>
			{/if}
			<SidebarResizeHandle
				bind:mode={sidebarMode}
				bind:width={sidebarWidth}
				bind:resizing={sidebarResizing}
				currentWidth={sidebarCurrentWidth}
			/>
		</div>

		<main class="main-content" data-part="content">
			<div
				class="background-overlay"
				data-part="background-overlay"
			></div>

			{#if showProfileView}
				{#if ProfileView}
					<div class="profile-clip">
						<ProfileView
							onclose={() => (showProfileView = false)}
						/>
					</div>
				{:else}
					<ProfileViewSkeleton />
				{/if}
			{:else if showPapiInstances}
				{#if PapiInstancesView}
					<PapiInstancesView
						bind:selectedInstance
						refreshTick={papiRefreshTick}
						onrefreshingchange={(v) => (papiRefreshing = v)}
						onedit={(inst) => {
							instanceEditorOpen = true;
							editingInstance = inst;
						}}
						oncloseview={() => {
							clearDownloadContent();
							showPapiInstances = false;
							showCleanHome = true;
						}}
						onopenfull={(_inst, target) => {
							clearDownloadContent();
							if (target) {
								downloadSection =
									target.section as DownloadContentKind;
								marketInitialSource = target.source;
								downloadNonce++;
							}
							showPapiInstances = false;
							showCleanHome = false;
						}}
					/>
				{:else}
					<InstanceViewSkeleton />
				{/if}
			{:else if pickingDownloadInstance}
				<div class="empty-state">
					{#if launcherStore.instancesLoading && launcherStore.loadedInstances.length === 0}
						<p role="status">{t("common.loading")}</p>
					{:else if launcherStore.loadedInstances.length === 0}
						<p>{t("sidebar.downloadContentEmpty")}</p>
						<button
							type="button"
							class="download-create-btn"
							onclick={openCreateInstance}
						>
							<Icon name="nav:create" size={14} />
							{t("sidebar.createInstance")}
						</button>
					{:else}
						<div class="download-picker">
							<p>{t("sidebar.selectInstanceToDownload")}</p>
							<Select
								label={t("sidebar.yourInstances")}
								bind:value={downloadPickValue}
								options={downloadInstanceOptions}
								placeholder={t(
									"sidebar.selectInstanceToDownload",
								)}
								onchange={pickDownloadInstance}
							/>
						</div>
					{/if}
				</div>
			{:else if showCleanHome}
				<!-- Pantalla limpia intencional tras cerrar Contenedores -->
				{#if launcherStore.settings.startup_mode === "quickMenu"}
					<QuickLaunchMenu
						selected={selectedInstance}
						onselect={(inst) => (selectedInstance = inst)}
						ondownloadversions={() =>
							(versionDownloaderOpen = true)}
						oncreatecontainer={openCreateInstance}
					/>
				{/if}
			{:else if selectedInstance}
				<button
					type="button"
					class="back-btn"
					onclick={backToContainers}
				>
					← {t("papiInstances.back")}
				</button>
				{#key `${selectedInstance.uuid}:${downloadNonce}`}
					<InstanceView
						{selectedInstance}
						initialSection={downloadSection ?? "detalles"}
						compatibleWithName={downloadSection
							? selectedInstance.name
							: null}
						oncreatecontainer={openCreateInstance}
						onback={backToContainers}
						initialMarketSource={marketInitialSource}
					/>
				{/key}
			{:else if !startupReady || launcherStore.instancesLoading}
				<InstanceViewSkeleton />
			{:else}
				<div class="empty-state">
					<div class="empty-logo" aria-label="Cubic"></div>
					<h2>{t("main.noInstanceTitle")}</h2>
					<p>{t("main.noInstanceDesc")}</p>
				</div>
			{/if}
		</main>
	</div>

	<Drawer bind:open={quickMenuOpen} direction="right" resizable>
		{#if quickMenuOpen}
			{#if SettingsComponent}
				<SettingsComponent
					onclose={() => (quickMenuOpen = false)}
					createProfileNonce={optionsProfileCreateNonce}
					onreturntocontainer={(instanceId) => {
						launcherStore.pendingOptionsProfileReturn = null;
						quickMenuOpen = false;
						const inst = launcherStore.loadedInstances.find(
							(i) => i.uuid === instanceId,
						);
						if (inst) {
							editingInstance = inst;
							instanceEditorOpen = true;
						}
					}}
				/>
			{:else}
				<SettingsSkeleton />
			{/if}
		{/if}
	</Drawer>

	{#if instanceEditorOpen && editingInstance}
		<Drawer bind:open={instanceEditorOpen} direction="right">
			{#if InstanceDrawer}
				<InstanceDrawer
					onclose={() => (instanceEditorOpen = false)}
					instance={editingInstance}
					oncreateprofile={() => {
						if (!editingInstance) return;
						launcherStore.pendingOptionsProfileReturn =
							editingInstance.uuid;
						instanceEditorOpen = false;
						optionsProfileCreateNonce++;
						quickMenuOpen = true;
					}}
				/>
			{:else}
				<InstanceDrawerSkeleton />
			{/if}
		</Drawer>
	{/if}

	{#if VersionDownloaderComponent && versionDownloaderOpen}
		<VersionDownloaderComponent bind:open={versionDownloaderOpen} />
	{:else if versionDownloaderOpen}
		<ModalBase
			bind:open={versionDownloaderOpen}
			title={t("versionDownloader.title")}
			width="800px"
		>
			<VersionDownloaderSkeleton />
		</ModalBase>
	{/if}

	{#if CreateInstanceModal && openCreateModal}
		<CreateInstanceModal
			bind:open={openCreateModal}
			bind:mrpackPath={droppedMrpackPath}
			bind:instanceZipPath={droppedInstanceZipPath}
			oninstallstarted={(name) => (pendingModpackName = name)}
			oninstallfailed={(name) => {
				if (pendingModpackName === name) pendingModpackName = null;
			}}
		/>
	{:else if openCreateModal}
		<ModalBase
			bind:open={openCreateModal}
			title={t("createInstance.title")}
			width="700px"
		>
			<CreateInstanceSkeleton />
		</ModalBase>
	{/if}

	{#if Tutorial}
		<Tutorial
			bind:open={showTutorial}
			onclose={onTutorialClose}
			onopensettings={() => (quickMenuOpen = true)}
		/>
	{/if}

	{#if cubicData && CubicImportPrompt}
		<CubicImportPrompt
			detection={cubicData}
			onclose={() => (cubicData = null)}
		/>
	{/if}

	<NotificationContainer />
	<JreInstallPrompt />
	{#if launcherStore.reauthPrompt && !logParams && AccountSetup}
		<AccountSetup
			provider={getAccountProvider(launcherStore.reauthPrompt)}
			initialServerUrl={launcherStore.reauthPrompt.yggdrasil_server_url ??
				undefined}
			autoConnect={launcherStore.reauthPrompt.user_type === "Yggdrasil"}
			reauthUsername={launcherStore.reauthPrompt.username}
			onclose={() => (launcherStore.reauthPrompt = null)}
		/>
	{/if}
	{#if UpdateModal}
		<UpdateModal />
	{:else if updaterState.open}
		<ModalBase
			bind:open={updaterState.open}
			title={t("updater.title")}
			width="560px"
		>
			<UpdateModalSkeleton />
		</ModalBase>
	{/if}
{/if}

<style>
	.back-btn {
		position: absolute;
		top: 10px;
		left: 12px;
		z-index: 6;
		font: inherit;
		font-size: 0.82rem;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		color: var(--text-primary);
		background: var(--bg-card);
		padding: 8px 12px;
		cursor: pointer;
	}
	.back-btn:hover {
		background: var(--bg-item-active);
		border-color: var(--accent-primary);
	}
	/* Recorta el panel mientras se desliza: sin esto genera scroll en
	   .main-content. Va por encima de .back-btn y del menú rápido (6), que se
	   montan durante la salida. */
	.profile-clip {
		position: absolute;
		inset: 0;
		z-index: 7;
		overflow: hidden;
		pointer-events: none;
	}
	.profile-clip > :global(*) {
		pointer-events: auto;
	}
	.drag-overlay {
		position: fixed;
		inset: 0;
		z-index: 9999;
		background: var(--bg-overlay);
		display: flex;
		align-items: center;
		justify-content: center;
		backdrop-filter: blur(var(--backdrop-blur-overlay, 4px));
	}

	.drag-overlay-content {
		text-align: center;
		color: var(--media-overlay-text);
	}

	.drag-overlay-content .drag-icon {
		display: flex;
		justify-content: center;
		align-items: center;
		margin-bottom: 16px;
	}

	.drag-overlay-content h2 {
		font-size: 1.5rem;
		margin-bottom: 8px;
	}

	.drag-overlay-content p {
		font-size: 0.9rem;
		opacity: 0.8;
	}

	.sidebar-container {
		position: relative;
		flex-shrink: 0;
		overflow: visible;
		display: flex;
		width: var(--sidebar-width);
		background: var(--bg-sidebar-gradient, var(--bg-sidebar));
		transition: width 0.35s cubic-bezier(0.32, 0.72, 0, 1);
	}

	.sidebar-container.compact {
		width: 70px;
	}

	.sidebar-container.resizing {
		transition: none;
	}

	@media (min-width: 651px) {
		.sidebar-container.custom-width {
			--sidebar-width: min(var(--sidebar-custom-width), 50vw);
		}
	}

	.empty-state {
		flex: 1;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 8px;
	}

	.download-picker {
		width: min(420px, 90%);
		display: flex;
		flex-direction: column;
		gap: 10px;
		text-align: center;
	}

	.download-create-btn {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		font: inherit;
		font-size: 0.82rem;
		border: 1px solid var(--border);
		border-radius: var(--border-radius-sm);
		color: var(--text-primary);
		background: var(--bg-card);
		padding: 8px 12px;
		cursor: pointer;
	}
	.download-create-btn:hover {
		background: var(--bg-item-active);
		border-color: var(--accent-primary);
	}

	.empty-logo {
		width: 120px;
		height: 120px;
		opacity: 0.5;
		background: var(--cubic-logo);
		background-size: contain;
		background-repeat: no-repeat;
		background-position: center;
	}
</style>
