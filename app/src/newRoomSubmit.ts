import type { CreationOutcome } from "./creationOutcome.ts";
import type { CreateRoomArgs } from "./NewRoomDialogTypes.ts";
import { pathScopeWording } from "./newRoomHosts/hostChoice.ts";
import type { CreateRoomRemember, RoomPlan, WorktreeRoomPlan } from "./worktreeRoom.ts";

// The New Room dialog's submit flow (#730), split out of `useNewRoomForm.tsx`
// so it can be tested without React: plan the room, commit it, and only
// then teach the folder what was created. A room that needs a new worktree
// is handed to a pending job instead, so the dialog closes at once (#449).

export interface NewRoomSubmitDeps {
	/** Validates the form and says what creating takes (`planRoom`, bound). */
	prepare: () => Promise<RoomPlan>;
	/** Takes over a plan that needs a new worktree (#449): the pending job
	 *  adds it, commits the room and remembers the choices. */
	startPending: (plan: WorktreeRoomPlan) => void;
	/** Closes the dialog once a pending job has taken over. */
	close: () => void;
	/** Resolves once the room exists, or says why it does not. */
	commit: (args: CreateRoomArgs) => Promise<CreationOutcome>;
	/** Called only on a path that genuinely created the room — a create
	 *  that throws (or fails validation) must not teach the dialog
	 *  anything. */
	remember: (base: string, template?: string) => void;
	setError: (error: string | null) => void;
	setBusy: (busy: boolean) => void;
}

/** Runs the create as far as the dialog waits for it. Failures are reported
 *  through `setError` and `setBusy(false)`; success leaves busy set, since
 *  the dialog closes. */
export const submitNewRoom = async ({
	prepare,
	startPending,
	close,
	commit,
	remember,
	setError,
	setBusy,
}: NewRoomSubmitDeps): Promise<void> => {
	setBusy(true);
	setError(null);
	try {
		const outcome = await prepare();
		if (!outcome.ok) {
			setError(pathScopeWording(outcome.error));
			setBusy(false);
			return;
		}
		if (outcome.kind === "worktree") {
			startPending(outcome);
			close();
			return;
		}
		const created = await commit(outcome.args);
		if (!created.ok) {
			// #730: nothing was created; the dialog stays open, input intact.
			setError(pathScopeWording(created.error));
			setBusy(false);
			return;
		}
		// #227: only a successful create teaches the folder its branch
		// template — a failed one must not poison the next open with a
		// prefix that never actually landed.
		const kept: CreateRoomRemember = outcome.remember;
		remember(kept.baseBranch, kept.branchTemplate);
	} catch (err: unknown) {
		const msg = err instanceof Error ? err.message : String(err);
		setError(pathScopeWording(msg));
		setBusy(false);
	}
};
