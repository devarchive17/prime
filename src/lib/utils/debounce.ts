/** Debounce "trailing" con límite máximo de espera (`maxWait`).
 *  Ejecuta `fn` después de `wait` ms de silencio, pero forzará la ejecución
 *  si transcurren `maxWait` ms desde el primer disparo. Incluye `cancel()`. */
export function createDebounce(fn: () => void, wait: number, maxWait: number) {
	let timer: ReturnType<typeof setTimeout> | undefined;
	let maxTimer: ReturnType<typeof setTimeout> | undefined;

	const clearAll = () => {
		clearTimeout(timer);
		clearTimeout(maxTimer);
		timer = undefined;
		maxTimer = undefined;
	};

	const run = () => {
		clearTimeout(timer);
		timer = setTimeout(() => {
			clearAll();
			fn();
		}, wait);

		if (!maxTimer) {
			maxTimer = setTimeout(() => {
				clearAll();
				fn();
			}, maxWait);
		}
	};

	run.cancel = clearAll;
	return run;
}
