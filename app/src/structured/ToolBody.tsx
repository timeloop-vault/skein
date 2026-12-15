// The expanded body of a tool call: diffs (Review pane look), terminal and
// text output (Live Context's result preview) and raw JSON for what is unknown.

import { byteLen, formatBytes, ResultPreview } from "../liveContext/ResultPreview.tsx";
import "../review/DiffBody.css";
import { diffCounts, diffLines } from "./diffText.ts";
import type { BodyParts } from "./layout.ts";

const DiffView = ({
	path,
	oldText,
	newText,
}: {
	path: string;
	oldText: string | undefined;
	newText: string;
}) => {
	const lines = diffLines(oldText, newText);
	const { additions, deletions } = diffCounts(lines);
	return (
		<div className="sv-diff">
			<div className="sv-diffhead">
				<span className="sv-diffpath">{path}</span>
				<span className="sv-delta-add">+{additions}</span>
				<span className="sv-delta-del">−{deletions}</span>
			</div>
			<div className="sv-diffbody">
				{lines.map((l, i) => (
					<div
						key={i}
						className={
							l.kind === "add" ? "rv-line add" : l.kind === "delete" ? "rv-line del" : "rv-line"
						}
					>
						<span className="gutter">
							<span className="ln">{l.oldLineno ?? ""}</span>
							<span className="ln">{l.newLineno ?? ""}</span>
						</span>
						<span className="marker">
							{l.kind === "add" ? "+" : l.kind === "delete" ? "−" : ""}
						</span>
						<span className="src">{l.content}</span>
					</div>
				))}
			</div>
		</div>
	);
};

export const ToolBody = ({ parts }: { parts: BodyParts }) => (
	<div className="sv-expanded">
		{parts.diffs.map((d, i) => (
			<DiffView key={`d${i}`} path={d.path} oldText={d.oldText} newText={d.newText} />
		))}
		{parts.terminals.map((id) => (
			<ResultPreview key={`t${id}`} label="terminal" body={`terminal ${id}`} />
		))}
		{parts.texts.map((t, i) => (
			<ResultPreview key={`x${i}`} label="output" body={t} sizeLabel={formatBytes(byteLen(t))} />
		))}
		{parts.unknown.map((raw, i) => (
			<ResultPreview key={`u${i}`} label="raw" body={JSON.stringify(raw, null, 2)} />
		))}
	</div>
);
