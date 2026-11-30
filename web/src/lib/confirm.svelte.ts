export type ConfirmOptions = {
	title: string;
	text: string;
	/** Action button label (default "Delete"). */
	action?: string;
	/** Destructive styling on the action button (default true). */
	destructive?: boolean;
	run: () => unknown;
};

/** Read by the one `ConfirmDialog` mounted in the `(app)` layout. */
export const confirmState = $state<{ open: boolean; options: ConfirmOptions | null }>({
	open: false,
	options: null
});

export function confirm(options: ConfirmOptions): void {
	confirmState.options = options;
	confirmState.open = true;
}
