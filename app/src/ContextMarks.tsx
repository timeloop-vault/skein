// Over-limit marks (#368, #845). Visual only: no notification, no badge count.

import { formatContextTokens } from "./contextSize.ts";
import {
	type ContextHarnessRef,
	useAnyHarnessOverLimit,
	useHarnessContextLimit,
	useHarnessOverLimit,
} from "./useContextThreshold.ts";
import { useHarnessContextSize } from "./useHarnessContextSizes.ts";
import "./ContextMarks.css";

/** Amber chip on a harness tab, e.g. "162k"; renders nothing unless over. */
export const ContextChip = ({ harness }: { harness: ContextHarnessRef }) => {
	const over = useHarnessOverLimit(harness);
	const size = useHarnessContextSize(harness.key);
	const limit = useHarnessContextLimit(harness.agent);
	if (!over || size === undefined || limit === null) return null;
	const text = `Context ${formatContextTokens(size)} is above your ${formatContextTokens(limit)} limit`;
	return (
		<span className="tab-ctx" title={text}>
			{formatContextTokens(size)}
		</span>
	);
};

/** Small amber pill on a room or group tab when any listed harness is over. */
export const ContextMark = ({ harnesses }: { harnesses: readonly ContextHarnessRef[] }) => {
	const over = useAnyHarnessOverLimit(harnesses);
	if (!over) return null;
	const text = "A harness is over its context limit";
	return (
		<span className="tab-ctx tab-ctx--room" title={text}>
			ctx
		</span>
	);
};
