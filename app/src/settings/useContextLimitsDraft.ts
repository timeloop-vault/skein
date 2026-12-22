// The per-agent limits editor's draft and its saving (#1063). The rules live in
// contextLimitsDraft.ts; this holds the draft and decides when to write.

import { useEffect, useRef, useState } from "react";
import type { ContextLimitRule } from "../contextLimits.ts";
import type { SpawnSettings } from "../types.ts";
import {
	closeRow,
	commitRow,
	editRow,
	errorResolved,
	fromRules,
	type LimitRow,
	type LimitsDraft,
	needsWrite,
	rulesOf,
	shouldAdopt,
	type TouchedField,
} from "./contextLimitsDraft.ts";
import { useContextWrite } from "./useContextWrite.ts";

export const useContextLimitsDraft = (
	value: ContextLimitRule[] | null | undefined,
	onSave: (next: SpawnSettings) => Promise<void>,
) => {
	const { write, busy, error: writeError } = useContextWrite(onSave);
	const [draft, setDraft] = useState(() => fromRules(value ?? []));
	// Ahead of `draft` within one event: a blur is followed at once by a click.
	const draftRef = useRef(draft);
	const lastRequested = useRef<readonly ContextLimitRule[] | null>(value ?? []);
	// Latched, so a later outside change does not bring a resolved error back.
	const [resolved, setResolved] = useState<string | null>(null);
	const settled = errorResolved(value ?? [], draft, busy);
	const error = settled || writeError === resolved ? null : writeError;

	useEffect(() => {
		if (writeError === null) setResolved(null);
		else if (settled) setResolved(writeError);
	}, [writeError, settled]);

	const apply = (fn: (d: LimitsDraft) => LimitsDraft) => {
		const next = fn(draftRef.current);
		if (next === draftRef.current) return;
		draftRef.current = next;
		setDraft(next);
	};

	/** A change that may alter the rules: apply it, then write if it did. */
	const act = (fn: (d: LimitsDraft) => LimitsDraft) => {
		apply(fn);
		const rules = rulesOf(draftRef.current);
		if (!needsWrite(rules, lastRequested.current)) return;
		lastRequested.current = rules;
		void write(() => ({ contextLimits: rules }));
	};

	const edit = (id: number, patch: Partial<Pick<LimitRow, "pattern" | "limit" | "body">>) =>
		apply((d) => editRow(d, id, patch));

	/** Field blur or Enter. A blur from a row that just closed does nothing. */
	const commit = (id: number, field: TouchedField) => {
		if (draftRef.current.openId === id) act((d) => commitRow(d, id, field));
	};

	useEffect(() => {
		if (writeError !== null) lastRequested.current = null;
	}, [writeError]);

	useEffect(() => {
		const stored = value ?? [];
		if (!shouldAdopt(stored, draftRef.current, busy, error !== null)) return;
		lastRequested.current = stored;
		draftRef.current = fromRules(stored);
		setDraft(draftRef.current);
	}, [value, busy, error]);

	// Escape closes Settings without a blur; flush the open row on unmount.
	const actRef = useRef(act);
	actRef.current = act;
	useEffect(() => {
		return () => {
			if (draftRef.current.openId !== null) actRef.current(closeRow);
		};
	}, []);

	return { draft, act, edit, commit, error };
};
