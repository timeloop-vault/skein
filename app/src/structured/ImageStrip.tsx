// The prompt box's preview of pasted images (#1170), above the textarea.

import { imageLabel, type PromptImage } from "./promptImages.ts";
import "./imageStrip.css";

interface Props {
	images: PromptImage[];
	/** Images still being prepared: one placeholder each. */
	preparing: number;
	/** Null once the message is no longer a draft. */
	onRemove: ((id: string) => void) | null;
}

export const ImageStrip = ({ images, preparing, onRemove }: Props) => {
	if (images.length === 0 && preparing === 0) return null;
	return (
		<div className="sv-imgs">
			{images.map((image) => {
				const label = imageLabel(image.mimeType, image.size);
				return (
					<div
						key={image.id}
						className="sv-img"
						title={`${label} · ${image.width}×${image.height}`}
					>
						<img src={`data:${image.mimeType};base64,${image.data}`} alt={label} />
						{onRemove ? (
							<button
								type="button"
								className="sv-imgx"
								onClick={() => onRemove(image.id)}
								aria-label={`Remove ${label}`}
							>
								×
							</button>
						) : null}
					</div>
				);
			})}
			{Array.from({ length: preparing }, (_, i) => (
				<div key={`preparing-${i}`} className="sv-img preparing">
					preparing…
				</div>
			))}
		</div>
	);
};
