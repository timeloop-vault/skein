// The loaded app's one tree (#449): empty state, a pending room's card alone,
// or the workspace. One tree so `overlays` keeps its place: an open New room
// dialog must not lose its input when the first room arrives.

import type { ComponentProps, ReactNode } from "react";
import { Titlebar, type TitlebarProps } from "../AppChrome.tsx";
import { AppShell } from "../AppShell.tsx";
import { HostUiContext } from "../hosts/HostUiContext.tsx";
import { TodoMenuProvider } from "../todos/TodoMenuProvider.tsx";
import { PendingRoomCard } from "./PendingRoomCard.tsx";
import type { UsePendingRooms } from "./usePendingRooms.ts";

export const AppLayout = ({
	shell,
	hostUi,
	addTodo,
	titlebarProps,
	pending: { shown, retry, dismiss },
	hasRooms,
	blank,
	strip,
	emptyState,
	workspace,
	overlays,
}: {
	shell: Omit<ComponentProps<typeof AppShell>, "children">;
	hostUi: ComponentProps<typeof HostUiContext.Provider>["value"];
	addTodo: ComponentProps<typeof TodoMenuProvider>["addTodo"];
	titlebarProps: TitlebarProps;
	pending: Pick<UsePendingRooms, "shown" | "retry" | "dismiss">;
	hasRooms: boolean;
	/** The active room has nothing to show. */
	blank: boolean;
	strip: ReactNode;
	emptyState: ReactNode;
	workspace: ReactNode;
	overlays: ReactNode;
}) => {
	// A pending room with no workspace to hide beneath it.
	const card = !hasRooms || blank ? shown : null;
	const empty = !card && !hasRooms;

	// A harness-less room shows only the shell (daemon banner, confirm dialog
	// host, #1051), except the stub of a host that is not connected (#989): it
	// has no harnesses by design.
	if (!card && !empty && blank) return <AppShell {...shell}>{null}</AppShell>;

	return (
		<AppShell {...shell}>
			<HostUiContext.Provider value={hostUi}>
				<TodoMenuProvider addTodo={addTodo}>
					{/* #449: the title must not name the room the card hides. */}
					<Titlebar {...titlebarProps} {...(shown ? { activeRoomLabel: shown.name } : {})} />
					{empty ? emptyState : strip}
					{card && <PendingRoomCard room={card} onRetry={retry} onDismiss={dismiss} />}
					{!card && !empty && workspace}
					{overlays}
				</TodoMenuProvider>
			</HostUiContext.Provider>
		</AppShell>
	);
};
