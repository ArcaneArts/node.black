// Keeps the cursor out from under what stands over a page, such as the bar of a screen.

import type { Extension } from '@codemirror/state';
import { EditorView } from '@codemirror/view';

/** How much of the top and bottom is covered. Left out, the top is what `data-head`
 * says of whatever scrolls around the page. */
export interface Covered { top?: number; bottom?: number }

const headOf = (view: EditorView): number => Number(view.dom.closest<HTMLElement>('[data-scroll]')?.dataset.head ?? 0);

export const outFrom = ({ top, bottom = 0 }: Covered = {}): Extension => EditorView.scrollMargins.of((view) => ({ top: (top ?? headOf(view)) + 12, bottom: bottom + 24 }));
