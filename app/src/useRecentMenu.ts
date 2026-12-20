import { useEffect, useRef, useState } from "react";

// The Folder field's recent-folders dropdown state (#233), split out of
// `useNewRoomForm` (#990, size limit).
export function useRecentMenu() {
	const [showRecent, setShowRecent] = useState(false);
	const recentRef = useRef<HTMLDivElement | null>(null);

	// Close the dropdown on any pointer press outside it. Bound on
	// mousedown rather than click so it closes before the press lands on
	// whatever is underneath, and only while open so the listener is not
	// carried by every dialog that never opens it.
	useEffect(() => {
		if (!showRecent) return undefined;
		const onDown = (e: MouseEvent) => {
			if (!recentRef.current?.contains(e.target as Node)) setShowRecent(false);
		};
		document.addEventListener("mousedown", onDown);
		return () => document.removeEventListener("mousedown", onDown);
	}, [showRecent]);

	return { showRecent, setShowRecent, recentRef };
}
