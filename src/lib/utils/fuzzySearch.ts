// shortcut: typo/subsequence matching only, no synonyms or semantics. Add per-item alias fields if users search by concept.

export function searchTokens(text: string): string[] {
	return text
		.normalize("NFD")
		.replace(/[\u0300-\u036f]/g, "")
		.toLowerCase()
		.replace(/[^\p{L}\p{N}]+/gu, " ")
		.split(" ")
		.filter(Boolean);
}

function editDistance(a: string, b: string, limit: number): number {
	if (Math.abs(a.length - b.length) > limit) return limit + 1;
	let prev = Array.from({ length: b.length + 1 }, (_, i) => i);
	for (let i = 1; i <= a.length; i++) {
		const cur = [i];
		let rowMin = i;
		for (let j = 1; j <= b.length; j++) {
			const v = Math.min(
				prev[j] + 1,
				cur[j - 1] + 1,
				prev[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1),
			);
			cur[j] = v;
			if (v < rowMin) rowMin = v;
		}
		if (rowMin > limit) return limit + 1;
		prev = cur;
	}
	return prev[b.length];
}

function isSubsequence(needle: string, haystack: string): boolean {
	let i = 0;
	for (const ch of haystack)
		if (ch === needle[i] && ++i === needle.length) return true;
	return needle.length === 0;
}

function tokenScore(q: string, t: string): number | null {
	if (q === t) return 30;
	if (t.startsWith(q)) return 25;
	if (t.includes(q)) return 20;
	if (q.length >= 2 && isSubsequence(q, t)) return 12;
	const limit = q.length >= 7 ? 2 : q.length >= 4 ? 1 : 0;
	if (limit && editDistance(q, t, limit) <= limit) return 8;
	return null;
}

export function matchScore(
	queryTokens: string[],
	textTokens: string[],
): number | null {
	if (!queryTokens.length) return 0;
	let score = textTokens.join(" ").includes(queryTokens.join(" ")) ? 40 : 0;
	for (const q of queryTokens) {
		let best: number | null = null;
		for (const t of textTokens) {
			const s = tokenScore(q, t);
			if (s !== null && (best === null || s > best)) best = s;
		}
		if (best === null) return null;
		score += best;
	}
	return score;
}

export function matchesQuery(query: string, texts: string[]): boolean {
	const queryTokens = searchTokens(query);
	if (!queryTokens.length) return true;
	return texts.some(
		(text) => matchScore(queryTokens, searchTokens(text)) !== null,
	);
}
