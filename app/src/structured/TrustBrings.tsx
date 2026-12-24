// The trust card's list: what the folder would bring, by group, and the files
// that could not be inspected. Folder text is rendered as plain text nodes only.

import { groupTitle, moreCount } from "./trustCard.ts";
import type { FolderTrustReport } from "./types.ts";

interface Props {
	report: FolderTrustReport;
	nothingFound: boolean;
}

export const TrustBrings = ({ report, nothingFound }: Props) => {
	if (nothingFound) {
		return (
			<div className="sv-trust-text">
				Skein found nothing in this folder that runs commands or changes the environment.
			</div>
		);
	}
	return (
		<div className="sv-trust-list">
			{report.uninspected.length > 0 ? (
				<div className="sv-trust-warn">
					<div>Could not be inspected</div>
					<ul>
						{report.uninspected.map((file) => (
							<li key={file}>{file}</li>
						))}
					</ul>
				</div>
			) : null}
			{report.brings.map((group) => (
				<div key={group.kind}>
					<div className="sv-trust-group">
						{groupTitle(group.kind)} ({group.total})
					</div>
					<ul>
						{group.items.map((item, i) => (
							// Items can repeat and the list never reorders, so the index is the key.
							<li key={i}>
								<div>{item.label}</div>
								{item.detail !== undefined ? (
									<div className="sv-trust-detail">{item.detail}</div>
								) : null}
								<div className="sv-trust-muted">{item.source}</div>
							</li>
						))}
					</ul>
					{moreCount(group) > 0 ? (
						<div className="sv-trust-muted">and {moreCount(group)} more</div>
					) : null}
				</div>
			))}
		</div>
	);
};
