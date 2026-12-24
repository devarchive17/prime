import { expect, test } from "bun:test";
import { resolve } from "node:path";

async function fixture() {
	const root = resolve(import.meta.dir, "../../..");
	const service = resolve(root, "src/lib/api/containerContent.ts");
	const bundle = await Bun.build({
		entrypoints: ["cache-entry"],
		target: "bun",
		plugins: [
			{
				name: "container-cache",
				setup(build) {
					build.onResolve(
						{ filter: /^cache-(entry|stub)$/ },
						({ path }) => ({ path, namespace: "fixture" }),
					);
					build.onResolve(
						{ filter: /^@tauri-apps\/api\/core$/ },
						() => ({ path: "cache-stub", namespace: "fixture" }),
					);
					build.onLoad(
						{ filter: /.*/, namespace: "fixture" },
						({ path }) => ({
							loader: "js",
							resolveDir: root,
							contents:
								path === "cache-entry"
									? `export * from ${JSON.stringify(service)}; export * from 'cache-stub';`
									: `
export const hooks={invoke:async()=>[]};
export const invoke=(...args)=>hooks.invoke(...args);
// ${crypto.randomUUID()}
`,
						}),
					);
				},
			},
		],
	});
	expect(bundle.success, bundle.logs.join("\n")).toBe(true);
	return import(
		`data:text/javascript;base64,${Buffer.from(await bundle.outputs[0].text()).toString("base64")}`
	);
}

const item = (fileName) => ({
	id: fileName.padEnd(40, "0"),
	fileName,
	kind: "mod",
	size: 1,
	origin: "store",
	instanceId: null,
	instanceName: null,
	legacy: false,
	exclusive: false,
	shared: false,
	path: `/store/${fileName}`,
});

test("available content is cached and concurrent opens share one request", async () => {
	const api = await fixture();
	api.invalidateAvailableContent();
	let calls = 0;
	let resolveScan;
	api.hooks.invoke = (command) => {
		if (command !== "list_available_content")
			return Promise.reject(new Error(command));
		calls++;
		return new Promise((resolve) => (resolveScan = resolve));
	};

	const first = api.listAvailableContent();
	const second = api.listAvailableContent();
	expect(calls).toBe(1);
	resolveScan([item("a.jar")]);
	expect((await first)[0].fileName).toBe("a.jar");
	expect((await second)[0].fileName).toBe("a.jar");
	expect((await api.listAvailableContent())[0].fileName).toBe("a.jar");
	expect(calls).toBe(1);
});

test("mutations invalidate the cache and discard an in-flight stale result", async () => {
	const api = await fixture();
	api.invalidateAvailableContent();
	let calls = 0;
	const pending = [];
	api.hooks.invoke = (command) => {
		if (command === "list_available_content") {
			calls++;
			return new Promise((resolve) => pending.push(resolve));
		}
		return Promise.resolve();
	};

	const stale = api.listAvailableContent();
	await api.removeContainerContent("instance", "id", "a.jar");
	const fresh = api.listAvailableContent();
	expect(calls).toBe(2);

	pending[0]([item("stale.jar")]);
	pending[1]([item("fresh.jar")]);
	expect((await stale)[0].fileName).toBe("stale.jar");
	expect((await fresh)[0].fileName).toBe("fresh.jar");
	expect((await api.listAvailableContent())[0].fileName).toBe("fresh.jar");
	expect(calls).toBe(2);
});
