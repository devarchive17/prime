import { expect, test } from "bun:test";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { tmpdir } from "node:os";
import { pathToFileURL } from "node:url";
import { svelteModules } from "../fixtures/svelteModules.ts";

// Exercise the real event service (launcherService) without a native Tauri
// runtime. Mirrors tests/frontend/ui/launcherStartup.test.mjs.
async function fixture() {
	const root = resolve(import.meta.dir, "../../..");
	const service = resolve(root, "src/lib/api/launcherService.ts");
	const stub = `
export const calls={unlistens:0};
export const launcherStore={settings:{theme:'test'},loadedInstances:[],pendingJreLaunch:null,pendingContainerInstall:null};
export const hooks={listener:null,scan:async()=>[]};
export const listen=async(_,handler)=>{hooks.listener=handler;return ()=>{calls.unlistens++;hooks.listener=null}};
export const emit=payload=>hooks.listener?.({payload});
export const getInstalledVersions=()=>hooks.scan();
export const getSettings=async()=>({theme:'test',language:'en'});
export const applyTheme=(...args)=>{calls.themes=(calls.themes||[]).push(args);return Promise.resolve()};
export const paletteWallpaperPath=()=>null;
export const applyWallpaperPalette=async()=>{};
export const initDownloadState=()=>calls.downloads++;
export const initDownloadQueueState=()=>calls.queue++;
export const destroyDownloadState=()=>{};
export const destroyDownloadQueueState=()=>{};
export const showErrorParsed=()=>{};
export const invalidateAvailableContent=()=>{};
export const clearPendingJreLaunch=()=>{launcherStore.pendingJreLaunch=null};
export const updateSettings=async()=>{};
export const killInstance=()=>{};
export const initDiscordPresence=()=>{};
export const shutdownDiscordPresence=()=>{};
export const launchInstance=()=>{};
export const endLaunch=()=>{};
export const setLaunchStage=()=>{};
export const invoke=(...args)=>hooks.invoke?.(...args) ?? [];
export const createSaveQueue=()=>({request:async()=>{},flush:async()=>{}});
export const createDebounce=(fn,wait,maxWait)=>{
	let timer;
	const clearAll=()=>{clearTimeout(timer);timer=undefined};
	const run=()=>{clearAll();timer=setTimeout(()=>{clearAll();fn()},wait)};
	run.cancel=clearAll;
	return run;
};
export const state={loading:false,revision:0,promise:null};
export const versionsState={loaded:false,loading:false,rawVersions:null,mcVersions:{vanilla:[]},error:null};
export const publish=raw=>{versionsState.rawVersions=raw;versionsState.mcVersions={vanilla:[...raw]};versionsState.loaded=true;versionsState.error=null};
export const publishLoaded=loaded=>{versionsState.loaded=loaded};
export const publishError=error=>{versionsState.error=error;versionsState.loaded=false};
export const loadInstalledVersions=async(force=false)=>{
	if (force || state.loaded) state.revision++;
	if (state.loading) return state.promise;
	state.loading=true;
	state.promise=(async()=>{
		try {
			while (true) {
				const requested=state.revision;
				calls.scans++;
				const raw=await hooks.scan();
				if (requested!==state.revision) continue;
				publish(raw);
				break;
			}
		} catch (error) {
			publishError(error instanceof Error ? error.message : String(error));
		} finally {state.loading=false}
	})();
	return state.promise;
};
export const invalidateInstalledVersions=()=>{state.revision++;publishLoaded(false)};
`;
	const bundle = await Bun.build({
		entrypoints: ["instance-created-entry"],
		target: "bun",
		conditions: ["browser"],
		plugins: [
			{
				name: "instance-created",
				setup(build) {
					build.onResolve(
						{ filter: /^instance-created-(entry|stub)$/ },
						({ path }) => ({ path, namespace: "fixture" }),
					);
					build.onResolve({ filter: /.*/ }, ({ path, importer }) => {
						if (
							[
								"$lib/utils/debounce",
								"$lib/utils/saveQueue",
								"$lib/utils/versionUtils",
							].includes(path)
						) {
							return {
								path: resolve(
									root,
									path.replace("$lib", "src/lib") + ".ts",
								),
							};
						}
						if (
							importer === service ||
							path === "$lib/api/cubicApi" ||
							path === "$lib/state/versionsState.svelte"
						)
							return {
								path: "instance-created-stub",
								namespace: "fixture",
							};
					});
					build.onLoad(
						{ filter: /.*/, namespace: "fixture" },
						({ path }) => ({
							loader: "js",
							resolveDir: root,
							contents:
								path === "instance-created-stub"
									? stub
									: `
export {initEventListeners,destroyEventListeners,getVersions,onAppEvent} from ${JSON.stringify(service)};
export * from 'instance-created-stub';`,
						}),
					);
				},
			},
			await svelteModules(),
		],
	});
	expect(bundle.success, bundle.logs.join("\n")).toBe(true);
	const directory = await mkdtemp(join(tmpdir(), "instance-created-"));
	try {
		const entry = join(directory, "fixture.mjs");
		await writeFile(entry, await bundle.outputs[0].text());
		return await import(pathToFileURL(entry).href);
	} finally {
		await rm(directory, { recursive: true, force: true });
	}
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 50));

test("InstanceCreated adds the new instance by UUID and does not duplicate", async () => {
	const f = await fixture();
	f.launcherStore.loadedInstances.push({
		uuid: "existing",
		name: "Existing",
		version: "1.21",
		loader: "vanilla",
	});
	f.initEventListeners();
	try {
		const dto = { uuid: "new", name: "New", version: "1.21", loader: "vanilla" };
		f.emit({ type: "InstanceCreated", data: { id: "new", dto } });
		await settle();
		expect(f.launcherStore.loadedInstances.map((i) => i.uuid)).toEqual([
			"existing",
			"new",
		]);
		// Re-emitting the same id must not duplicate.
		f.emit({ type: "InstanceCreated", data: { id: "new", dto } });
		await settle();
		expect(f.launcherStore.loadedInstances.filter((i) => i.uuid === "new")).toHaveLength(1);
	} finally {
		f.destroyEventListeners();
	}
});

test("multiple creations: the last created instance wins", async () => {
	const f = await fixture();
	f.initEventListeners();
	try {
		const first = { uuid: "a", name: "A", version: "1.21", loader: "vanilla" };
		const second = { uuid: "b", name: "B", version: "1.21", loader: "vanilla" };
		f.emit({ type: "InstanceCreated", data: { id: "a", dto: first } });
		f.emit({ type: "InstanceCreated", data: { id: "b", dto: second } });
		await settle();
		const uuids = f.launcherStore.loadedInstances.map((i) => i.uuid);
		expect(uuids).toEqual(["a", "b"]);
		// The last created (emitted last) is the last entry in loadedInstances.
		expect(uuids.at(-1)).toBe("b");
	} finally {
		f.destroyEventListeners();
	}
});

test("same-id InstanceCreated is treated as a restore, not a new creation", async () => {
	const f = await fixture();
	f.launcherStore.loadedInstances.push({
		uuid: "boot", name: "Boot", version: "1.21", loader: "vanilla",
	});
	f.initEventListeners();
	try {
		f.emit({ type: "InstanceCreated", data: { id: "boot", dto: { uuid: "boot", name: "Boot", version: "1.21", loader: "vanilla" } } });
		await settle();
		expect(f.launcherStore.loadedInstances.filter((i) => i.uuid === "boot")).toHaveLength(1);
	} finally {
		f.destroyEventListeners();
	}
});
