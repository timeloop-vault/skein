import type { Room } from "../../types.ts";
import { DaemonPage } from "../daemonTarget.tsx";
import { SettingsReview } from "../SettingsReview.tsx";
import { SettingsPageHeader } from "../SettingsRows.tsx";
import { useTargetName } from "../useTargetName.ts";

export const ReviewPage = ({ rooms }: { rooms: readonly Room[] }) => {
	const host = useTargetName();
	return (
		<>
			<SettingsPageHeader
				title="Review"
				host={host}
				description="Whether agents on this daemon need your sign-off."
			/>
			<DaemonPage>
				{({ daemon, spawnSettings, degraded, onSave }) => (
					<SettingsReview
						rooms={rooms}
						daemon={daemon}
						spawnSettings={spawnSettings}
						degraded={degraded}
						onSave={onSave}
					/>
				)}
			</DaemonPage>
		</>
	);
};
