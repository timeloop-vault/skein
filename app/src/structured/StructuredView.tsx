// A structured (ACP) claude harness's pane: header bar, transcript, then the
// permission and question docks and the prompt box (#938).

import type { Harness, Room } from "../types.ts";
import { PermissionDock } from "./PermissionDock.tsx";
import { PromptBox } from "./PromptBox.tsx";
import { QuestionDock } from "./QuestionDock.tsx";
import { StructuredHeader } from "./StructuredHeader.tsx";
import { StructuredTranscript } from "./StructuredTranscript.tsx";
import { useStructuredTranscript } from "./useStructuredTranscript.ts";
import "./StructuredView.css";

interface Props {
	room: Room;
	harness: Harness;
	/** The pane is on screen (it stays mounted, hidden, otherwise). */
	visible: boolean;
}

export const StructuredView = ({ room, harness, visible }: Props) => {
	const { state, error } = useStructuredTranscript(harness.key);
	return (
		<div className="sv-view" data-visible={visible} data-room={room.id}>
			<div className="sv-header-slot">
				<StructuredHeader room={room} harness={harness} state={state} />
			</div>
			<StructuredTranscript
				harness={harness.key}
				state={state}
				error={error}
				cwd={harness.cwd ?? room.cwd ?? ""}
				visible={visible}
			/>
			<div className="sv-dock-slot">
				<PermissionDock harness={harness.key} />
				<QuestionDock harness={harness.key} />
				{/* Keyed: a draft and its images belong to one harness. */}
				<PromptBox key={harness.key} harnessKey={harness.key} state={state} />
			</div>
		</div>
	);
};
