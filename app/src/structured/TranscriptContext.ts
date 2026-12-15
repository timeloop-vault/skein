import { createContext } from "react";
import { initialTranscript, type TranscriptState } from "./transcript.ts";

export interface TranscriptCtx {
	state: TranscriptState;
	/** The room's folder: scopes the Markdown links. */
	cwd: string;
}

export const TranscriptContext = createContext<TranscriptCtx>({
	state: initialTranscript(),
	cwd: "",
});
