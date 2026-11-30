import { createContext } from 'svelte';

export type SectionContext = {
	/** DOM id of the section's `Section.Title`, which labels the `Section.Root` region. */
	readonly titleId: string;
};

export const [getSectionContext, setSectionContext] = createContext<SectionContext>();
