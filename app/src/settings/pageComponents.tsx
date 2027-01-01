// Which component renders each Settings page (#1036). Every page gets the
// dialog's props; the environment page also gets its unsaved-changes banner,
// and the hosts page the dialog's one `useHosts()` api.

import type { useHosts } from "../hosts/useHosts.ts";
import type { SettingsDialogProps } from "./dialogProps.ts";
import { AboutPage } from "./pages/AboutPage.tsx";
import { AgentsPage } from "./pages/AgentsPage.tsx";
import { AppearancePage } from "./pages/AppearancePage.tsx";
import { CommandLinePage } from "./pages/CommandLinePage.tsx";
import { ContextPage } from "./pages/ContextPage.tsx";
import { EnvironmentPage } from "./pages/EnvironmentPage.tsx";
import { HostsPage } from "./pages/HostsPage.tsx";
import { KeyboardPage } from "./pages/KeyboardPage.tsx";
import { NotificationsPage } from "./pages/NotificationsPage.tsx";
import { NudgesPage } from "./pages/NudgesPage.tsx";
import { ReviewPage } from "./pages/ReviewPage.tsx";
import { RoomsPage } from "./pages/RoomsPage.tsx";
import { StatusPage } from "./pages/StatusPage.tsx";
import { ThisComputerPage } from "./pages/ThisComputerPage.tsx";
import { ToolsPage } from "./pages/ToolsPage.tsx";
import { TrustedFoldersPage } from "./pages/TrustedFoldersPage.tsx";
import type { SettingsPageId } from "./pages.ts";

export interface PageRenderArgs {
	props: SettingsDialogProps;
	hostsApi: ReturnType<typeof useHosts>;
	envBanner: React.ReactNode;
}

export const PAGE_RENDERERS: Record<SettingsPageId, (a: PageRenderArgs) => React.ReactNode> = {
	appearance: ({ props }) => <AppearancePage {...props} />,
	notifications: ({ props }) => <NotificationsPage {...props} />,
	keyboard: ({ props }) => <KeyboardPage {...props} />,
	rooms: ({ props }) => <RoomsPage {...props} />,
	nudges: () => <NudgesPage />,
	commandLine: () => <CommandLinePage />,
	thisComputer: () => <ThisComputerPage />,
	hosts: ({ props, hostsApi }) => (
		<HostsPage
			api={hostsApi}
			stopDaemonOnQuit={props.stopDaemonOnQuit}
			onStopDaemonOnQuit={props.onStopDaemonOnQuit}
		/>
	),
	about: () => <AboutPage />,
	agents: () => <AgentsPage />,
	context: () => <ContextPage />,
	tools: () => <ToolsPage />,
	review: ({ props }) => <ReviewPage rooms={props.rooms} />,
	environment: ({ envBanner }) => <EnvironmentPage envBanner={envBanner} />,
	trustedFolders: () => <TrustedFoldersPage />,
	status: () => <StatusPage />,
};
