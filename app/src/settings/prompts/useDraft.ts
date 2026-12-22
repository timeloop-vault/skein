// A draft over one committed field of the Prompt library.
//
// Save-on-blur, not a debounce: a prompt body can run to a page (#358 pastes
// a whole procedure), so committing per keystroke would push a localStorage
// write and a store-wide re-render on every character typed.

import { useEffect, useRef, useState } from "react";

export const useDraft = (committed: string, save: (value: string) => void) => {
	const [draft, setDraft] = useState(committed);
	// Read only by the unmount flush below. Refs keep that effect mount-once,
	// so its flush is not re-armed on every keystroke. They are written
	// wherever the draft or committed value changes, never from a render body,
	// so an unmount between a render and its effects cannot catch them apart.
	const draftRef = useRef(draft);
	const committedRef = useRef(committed);
	const saveRef = useRef(save);
	saveRef.current = save;

	// Follow the store when the committed value changes from outside this
	// field's own typing (another window, Reset). It never changes
	// mid-keystroke (the draft is local until blur), so this cannot clobber
	// an edit in progress. Both refs are set together, so Reset followed at
	// once by unmount cannot flush the pre-reset text.
	useEffect(() => {
		setDraft(committed);
		draftRef.current = committed;
		committedRef.current = committed;
	}, [committed]);

	// Collapsing a row, opening another, or Escape closing Settings can
	// unmount a field without blur: flush so the draft is not lost.
	useEffect(() => {
		return () => {
			if (draftRef.current !== committedRef.current) saveRef.current(draftRef.current);
		};
	}, []);

	return {
		value: draft,
		onChange: (value: string) => {
			setDraft(value);
			draftRef.current = value;
		},
		commit: () => {
			if (draft !== committed) save(draft);
		},
	};
};
