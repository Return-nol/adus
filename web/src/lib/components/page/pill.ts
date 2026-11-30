// Shared look of the pill bars: `Page.SectionNav` (scroll-spy links) and `Page.TabList` (tabs),
// which sit in the same sticky, full-bleed band under the top bar, and the top bar's own links.

import { cn } from '#lib/utils.js';

/** Sticky band whose backdrop and border bleed to the layout column's edges. */
export const navBandClass =
	'sticky top-topbar z-20 mb-6 before:absolute before:inset-y-0 before:-right-[100vw] before:-left-[100vw] before:-z-10 before:border-b before:border-border/80 before:bg-background/90 before:backdrop-blur-md';

/** The horizontally scrollable pill row inside the band. */
export const navRowClass =
	'-mx-5 no-scrollbar flex snap-x scroll-px-5 gap-1.5 overflow-x-auto px-5 py-2.5 sm:-mx-8 sm:scroll-px-8 sm:px-8';

/** One pill; the caller adds the active / idle classes. */
export const pillBaseClass =
	'inline-flex shrink-0 snap-start items-center gap-1.5 rounded-full px-3 py-1.5 text-xs font-medium whitespace-nowrap transition-colors outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50';

export const pillActiveClass = 'bg-muted text-foreground';
export const pillIdleClass = 'text-muted-foreground hover:bg-muted/60 hover:text-foreground';

/** A link pill (top bar, Settings section nav); `active` marks the current page or section. */
export function navPillClass(active: boolean): string {
	return cn(pillBaseClass, active ? pillActiveClass : pillIdleClass);
}
