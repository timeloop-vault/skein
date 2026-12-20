// A render error inside one pane must not blank the whole window (#1030):
// this boundary replaces just that pane with a card, leaving the room strip
// and titlebar usable. The fallback reuses the `.sk-boot-error` card look
// (boot.css), which fills its parent's box like the other slot cards.
import { Component, type ErrorInfo, type ReactNode } from "react";
import "./PaneErrorBoundary.css";

export interface PaneErrorState {
	error: Error | null;
}

export const NO_ERROR: PaneErrorState = { error: null };

/** The state a render error leaves behind (non-Error throws are wrapped). */
export function stateFromError(error: unknown): PaneErrorState {
	return { error: error instanceof Error ? error : new Error(String(error)) };
}

/** A changed reset key clears the error. */
export function shouldReset(prevKey: string | undefined, nextKey: string | undefined): boolean {
	return prevKey !== nextKey;
}

interface Props {
	label: string;
	resetKey?: string;
	children: ReactNode;
}

export class PaneErrorBoundary extends Component<Props, PaneErrorState> {
	override state: PaneErrorState = NO_ERROR;

	static getDerivedStateFromError(error: unknown): PaneErrorState {
		return stateFromError(error);
	}

	override componentDidCatch(error: Error, info: ErrorInfo): void {
		console.error(`[skein] ${this.props.label} crashed`, error, info.componentStack);
	}

	override componentDidUpdate(prev: Props): void {
		if (this.state.error && shouldReset(prev.resetKey, this.props.resetKey)) {
			this.setState(NO_ERROR);
		}
	}

	override render(): ReactNode {
		const { error } = this.state;
		if (!error) return this.props.children;
		return (
			<div className="sk-boot-error sk-pane-error">
				<div className="sk-boot-error-card">
					<div className="sk-boot-error-title">{this.props.label} crashed</div>
					<div className="sk-boot-error-msg">{error.message}</div>
					<div className="sk-boot-error-actions">
						<button type="button" onClick={() => this.setState(NO_ERROR)}>
							Try again
						</button>
					</div>
				</div>
			</div>
		);
	}
}
