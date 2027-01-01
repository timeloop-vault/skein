// The status bar segment for "this computer accepts connections" (#1210); a
// click opens Settings on that page.

import { useHostUi } from "../hosts/HostUiContext.tsx";
import { acceptSegment } from "./acceptSegment.ts";
import { useAcceptStatus } from "./useAcceptStatus.ts";

export const AcceptStatusSeg = () => {
	const { openThisComputer } = useHostUi();
	const status = useAcceptStatus();
	const seg = acceptSegment(status);
	if (seg === null) return null;
	return (
		<button
			type="button"
			// The host segment's warning colour is only for "waiting".
			className={`seg sk-statusbar-host${status?.state === "listening" ? " sk-statusbar-listening" : ""}`}
			title={seg.title}
			onClick={openThisComputer}
		>
			{seg.text}
		</button>
	);
};
