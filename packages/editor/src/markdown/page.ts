// A Markdown page: everything that makes a plain text look and act like one.

import { history, standardKeymap } from '@codemirror/commands';
import { syntaxHighlighting } from '@codemirror/language';
import { languages } from '@codemirror/language-data';
import type { Extension } from '@codemirror/state';
import { drawSelection, dropCursor, EditorView, keymap, placeholder } from '@codemirror/view';
import { classHighlighter } from '@lezer/highlight';
import { markdownLanguage } from './grammar.ts';
import { type Hosts, hosts } from './hosts.ts';
import { pageKeys } from './keys.ts';
import { marks } from './marks.ts';
import { reading } from './reading.ts';
import { settled } from './settle.ts';
import { structure } from './structure.ts';

/** Offered first in the list over a piece of code. */
const COMMON = ['bash', 'c', 'cpp', 'csharp', 'css', 'diff', 'go', 'html', 'java', 'javascript', 'json', 'kotlin', 'markdown', 'php', 'python', 'ruby', 'rust', 'sql', 'swift', 'toml', 'typescript', 'xml', 'yaml'];

const language = markdownLanguage(languages);

export interface PageOptions extends Omit<Hosts, 'languages'> {
  hint?: string;
  /** Every line break in the file is one on the page, as in a chat. */
  breaks?: boolean;
}

export function page({ hint, breaks = false, ...all }: PageOptions): Extension {
  const fine = typeof matchMedia === 'undefined' || matchMedia('(pointer: fine)').matches;
  return [
    hosts.of({ ...all, languages: COMMON }),
    language,
    history(),
    reading,
    settled,
    structure({ breaks }),
    marks,
    pageKeys,
    keymap.of(standardKeymap),
    syntaxHighlighting(classHighlighter),
    // On a phone the system draws the selection, with its handles.
    fine ? drawSelection() : [],
    dropCursor(),
    hint ? placeholder(hint) : [],
    EditorView.lineWrapping,
    EditorView.editorAttributes.of({ class: 'nb-page' }),
    EditorView.contentAttributes.of({ spellcheck: 'true', autocorrect: 'on', autocapitalize: 'sentences' }),
  ];
}
