// What the bar for a comment or a message asks of the place to write in. The
// component library has the same types, and neither imports the other.

import type { Offered } from './markdown/hosts.ts';
import type { Ref } from 'react';

export interface WritingHandle {
  focus: () => void;
  clear: () => void;
  /** Puts this in at the cursor. */
  put: (text: string) => void;
  /** Puts something else in the place of words that are there. */
  swap: (words: string, by: string) => void;
}

export interface WritingProps {
  /** Shown while it is empty. */
  label: string;
  /** Read only when it appears. */
  start: string;
  /** `breaks`: Enter makes a new line, and Command and Enter sends. */
  enter: 'sends' | 'breaks';
  /** Writing begins above the text that is there, such as a signature. */
  above?: boolean | undefined;
  suggest?: Readonly<Record<string, (typed: string) => readonly Offered[]>>;
  /** Markdown, after every change. */
  onText: (text: string) => void;
  onSend: () => void;
  /** The arrow up, while nothing is written. */
  onUp?: () => void;
  /** Files that were pasted or dropped. Missing when they are not wanted. */
  onFiles?: (files: readonly File[]) => void;
  ref?: Ref<WritingHandle>;
}
