// The code editor: also for plain text, which is code without a language.

import { closeBrackets, closeBracketsKeymap } from '@codemirror/autocomplete';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { bracketMatching, foldGutter, foldKeymap, indentOnInput, indentUnit, syntaxHighlighting } from '@codemirror/language';
import { Compartment, EditorState, type Extension } from '@codemirror/state';
import { crosshairCursor, drawSelection, dropCursor, EditorView, highlightActiveLine, highlightActiveLineGutter, highlightSpecialChars, keymap, lineNumbers, rectangularSelection } from '@codemirror/view';
import { classHighlighter } from '@lezer/highlight';
import { beside, type BesideOptions } from './beside.ts';
import { finding } from './find.ts';
import { indentOf } from './indent.ts';
import { languageOf } from './language.ts';

export interface CodeOptions extends BesideOptions {
  /** The file's name, which says the language. */
  name: string;
  /** Long lines continue on the next one instead of going off to the side. */
  wrap?: boolean;
  /** Without line numbers and folding, for words rather than code. */
  bare?: boolean;
}

function fold(open: boolean): HTMLElement {
  const dom = document.createElement('span');
  dom.className = open ? 'nb-fold' : 'nb-fold nb-folded';
  dom.title = open ? 'Fold' : 'Unfold';
  return dom;
}

/** Everything both the editor and the comparison show code with. */
export function codeLook(text: string, name: string, wrap: boolean): Extension {
  const { unit, tab } = indentOf(text);
  return [
    syntaxHighlighting(classHighlighter),
    highlightSpecialChars(),
    indentUnit.of(unit),
    EditorState.tabSize.of(tab),
    wrap ? EditorView.lineWrapping : [],
    EditorView.contentAttributes.of({ spellcheck: 'false', autocorrect: 'off', autocapitalize: 'off', translate: 'no', 'aria-label': name }),
  ];
}

/** Loads the language and puts it in. The text can be read and edited before that. */
export function speak(view: EditorView, slot: Compartment, name: string): void {
  const found = languageOf(name, view.state.doc.line(1).text);
  if (!found) return;
  void found.load().then((support) => {
    if (view.dom.isConnected || view.dom.parentNode) view.dispatch({ effects: slot.reconfigure(support) });
  });
}

export function code({ name, wrap = false, bare = false, ...rest }: CodeOptions, text: string, slot: Compartment): Extension {
  const fine = typeof matchMedia === 'undefined' || matchMedia('(pointer: fine)').matches;
  return [
    slot.of([]),
    codeLook(text, name, wrap || bare),
    bare ? [] : [lineNumbers(), highlightActiveLineGutter()],
    beside(rest),
    bare ? [] : [foldGutter({ markerDOM: fold }), highlightActiveLine()],
    history(),
    fine ? drawSelection() : [],
    dropCursor(),
    EditorState.allowMultipleSelections.of(true),
    indentOnInput(),
    bracketMatching(),
    closeBrackets(),
    rectangularSelection(),
    crosshairCursor(),
    finding,
    keymap.of([...closeBracketsKeymap, ...defaultKeymap, ...historyKeymap, ...foldKeymap, indentWithTab]),
    EditorView.editorAttributes.of({ class: bare ? 'nb-source nb-plain' : 'nb-source' }),
  ];
}
