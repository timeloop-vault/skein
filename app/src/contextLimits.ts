// Per-agent context limits (#843): pure matching and validation. Mirrors the
// daemon's rule: `*` any run, `?` one char, case-sensitive, first match wins.

export interface ContextLimitRule {
	pattern: string;
	limit: number;
	/** Custom nudge text for this rule; omitted = the global nudge text. */
	body?: string;
}

/** Glob match of a whole name. A blank pattern never matches. */
export function globMatch(pattern: string, name: string): boolean {
	if (pattern === "") return false;
	const p = Array.from(pattern);
	const n = Array.from(name);
	let pi = 0;
	let ni = 0;
	let star = -1;
	let mark = 0;
	while (ni < n.length) {
		if (pi < p.length && (p[pi] === "?" || p[pi] === n[ni])) {
			pi++;
			ni++;
		} else if (pi < p.length && p[pi] === "*") {
			star = pi++;
			mark = ni;
		} else if (star >= 0) {
			pi = star + 1;
			ni = ++mark;
		} else {
			return false;
		}
	}
	while (pi < p.length && p[pi] === "*") pi++;
	return pi === p.length;
}

/** The limit that applies to `agent`: the first rule with a non-blank pattern
 *  that matches wins, else the default. Mirrors the daemon's
 *  `context_limits::resolve`; the shared resolve_cases.json keeps them equal. */
export function resolveContextLimit(
	agent: string | null | undefined,
	rules: readonly ContextLimitRule[],
	defaultLimit: number | null | undefined,
): number | null {
	const fallback = defaultLimit ?? null;
	if (agent == null || agent.trim() === "") return fallback;
	for (const rule of rules) {
		if (rule.pattern.trim() !== "" && globMatch(rule.pattern, agent)) return rule.limit;
	}
	return fallback;
}

/** Why the pattern cannot be saved, or null. */
export function patternError(pattern: string): string | null {
	return pattern.trim() === "" ? "Enter an agent pattern." : null;
}

/** Why the limit cannot be saved, or null. `limit` is what the limit text
 *  parsed to: a count, null (empty) or "invalid". */
export function limitError(limit: number | null | "invalid"): string | null {
	if (limit === null) return "Enter a limit.";
	if (limit === "invalid" || !Number.isSafeInteger(limit) || limit <= 0) {
		return "Limit must be a whole count above 0, like 150000 or 150k.";
	}
	return null;
}

/** Why a row cannot be saved, or null: the pattern's problem first. */
export function ruleError(rule: {
	pattern: string;
	limit: number | null | "invalid";
}): string | null {
	return patternError(rule.pattern) ?? limitError(rule.limit);
}

/** The rule as saved: trimmed pattern, `body` omitted when blank. */
export function toRule(pattern: string, limit: number, body: string): ContextLimitRule {
	const rule: ContextLimitRule = { pattern: pattern.trim(), limit };
	if (body.trim() !== "") rule.body = body;
	return rule;
}
