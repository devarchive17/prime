import { expect, test } from "bun:test";
import { compileModule } from "svelte/compiler";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { tmpdir } from "node:os";

const root = resolve(import.meta.dir, "../../..");
const detection = { root: "/home/user/.cubic", instances: ["Survival"] };

async function fixture() {
	const stub = `
export const calls = { ask: [], invoke: [] };
export const hooks = { confirm: true, invoke: async () => ({}) };
export const ask = async (...args) => { calls.ask.push(args); return hooks.confirm; };
export class Channel {}
export const invoke = (...args) => { calls.invoke.push(args); return hooks.invoke(...args); };
export const t = (key, params) => key + (params ? JSON.stringify(params) : "");
`;
	const bundle = await Bun.build({
		entrypoints: ["entry"],
		target: "bun",
		conditions: ["browser"],
		plugins: [
			{
				name: "cubic-import-fixture",
				setup(build) {
					build.onResolve({ filter: /^entry$/ }, () => ({
						path: "entry",
						namespace: "fixture",
					}));
					build.onResolve(
						{ filter: /^@tauri-apps\/|i18n\/index\.js$/ },
						() => ({ path: "stub", namespace: "fixture" }),
					);
					build.onLoad(
						{ filter: /.*/, namespace: "fixture" },
						({ path }) => ({
							loader: "js",
							resolveDir: root,
							contents:
								path === "stub"
									? stub
									: `export * from "./src/lib/state/cubicImport.svelte.ts";
export { calls, hooks } from "@tauri-apps/api/core";`,
						}),
					);
					build.onLoad(
						{ filter: /cubicImport\.svelte\.ts$/ },
						async ({ path }) => ({
							loader: "js",
							contents: compileModule(
								new Bun.Transpiler({
									loader: "ts",
								}).transformSync(await readFile(path, "utf8")),
								{ filename: path, generate: "client" },
							).js.code,
						}),
					);
				},
			},
		],
	});
	if (!bundle.success) throw new AggregateError(bundle.logs);
	const dir = await mkdtemp(join(tmpdir(), "cubic-import-"));
	const file = join(dir, "bundle.mjs");
	await writeFile(file, await bundle.outputs[0].text());
	const module = await import(file);
	return { ...module, cleanup: () => rm(dir, { recursive: true }) };
}

test("moving the folder needs a second confirmation", async () => {
	const f = await fixture();
	try {
		const job = f.createCubicImport();
		f.hooks.confirm = false;
		expect(await job.run(detection, f.completeSelection(), true)).toBe(
			false,
		);
		expect(f.calls.ask).toHaveLength(1);
		expect(f.calls.ask[0][0]).toContain(detection.root);
		expect(f.calls.invoke).toHaveLength(0);
		expect(job.running).toBe(false);

		f.hooks.confirm = true;
		await job.run(detection, f.completeSelection(), true);
		expect(f.calls.invoke[0][0]).toBe("import_cubic_data");
		expect(f.calls.invoke[0][1].trashOriginal).toBe(true);
	} finally {
		await f.cleanup();
	}
});

test("copying without deleting starts directly and covers everything", async () => {
	const f = await fixture();
	try {
		const job = f.createCubicImport();
		await job.run(detection, f.completeSelection(), false);
		expect(f.calls.ask).toHaveLength(0);
		const [, args] = f.calls.invoke[0];
		expect(args.trashOriginal).toBe(false);
		expect(Object.values(args.selection)).toEqual(Array(6).fill(true));
	} finally {
		await f.cleanup();
	}
});

test("a failed import shows a translated error and can be repeated", async () => {
	const f = await fixture();
	try {
		const job = f.createCubicImport();
		f.hooks.invoke = async () => {
			throw JSON.stringify({
				code: "CUBIC_IMPORT_SPACE",
				params: { needed: "9" },
			});
		};
		await job.run(detection, f.completeSelection(), false);
		expect(job.error).toBe('errors.CUBIC_IMPORT_SPACE{"needed":"9"}');
		f.hooks.invoke = async () => ({ issues: [] });
		await job.run(detection, f.completeSelection(), false);
		expect(job.error).toBe("");
		expect(job.report).toEqual({ issues: [] });
	} finally {
		await f.cleanup();
	}
});

test("every backend code and reason is translated in both languages", async () => {
	const dir = join(root, "src-tauri/src/services/cubic_import");
	const files = ["mod", "copy", "source", "settings"];
	const code = (
		await Promise.all(
			files.map((name) => readFile(join(dir, `${name}.rs`), "utf8")),
		)
	).join("\n");
	const codes = new Set(code.match(/CUBIC_IMPORT_[A-Z_]+/g));
	const reasons = [...code.matchAll(/Some\("([a-zA-Z]+)"\)/g)].map(
		([, reason]) => reason,
	);
	expect(codes.size).toBeGreaterThan(10);
	expect(reasons).toContain("linkedInstances");
	for (const language of ["es-ES", "en-US"]) {
		const texts = JSON.parse(
			await readFile(join(root, `src/lib/i18n/${language}.json`), "utf8"),
		);
		for (const name of codes) expect(texts.errors[name]).toBeString();
		for (const reason of [...reasons, "trash"])
			expect(texts.cubicImport.kept[reason]).toBeString();
	}
	const es = JSON.parse(
		await readFile(join(root, "src/lib/i18n/es-ES.json"), "utf8"),
	).cubicImport;
	expect(es.question).toBe(
		"Tienes datos de CubicLauncher. ¿Deseas pasarlos a Papi Launcher Prime?",
	);
	expect([es.moveAndTrash, es.copyOnly, es.later]).toEqual([
		"Sí, pasarlos",
		"Sí, pasarlos sin borrar la carpeta original",
		"Recordarme más tarde",
	]);
});
