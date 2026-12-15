// #758 batch 3: the pure drag-reorder decision for harness tabs.

/** The new id order after dropping `fromId` before/after `targetId`, or null
 *  when nothing changes (unknown ids, same id, or the same position). */
export function reorderedHarnessIds(
	harnesses: { id: string }[],
	fromId: string,
	targetId: string,
	side: "before" | "after",
): string[] | null {
	const fromIdx = harnesses.findIndex((h) => h.id === fromId);
	const targetIdx = harnesses.findIndex((h) => h.id === targetId);
	if (fromIdx < 0 || targetIdx < 0 || fromId === targetId) return null;
	const adjustedTarget = side === "after" ? targetIdx + 1 : targetIdx;
	const insertIdx = fromIdx < adjustedTarget ? adjustedTarget - 1 : adjustedTarget;
	if (fromIdx === insertIdx) return null;
	const ids = harnesses.map((h) => h.id);
	const [item] = ids.splice(fromIdx, 1);
	if (item === undefined) return null;
	ids.splice(insertIdx, 0, item);
	return ids;
}
