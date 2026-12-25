// The editor inside one cell of a table. It works like a page with a single
// paragraph, and undo belongs to the page around it.

import { redo, standardKeymap, undo } from '@codemirror/commands';
import { defineLanguageFacet, Language } from '@codemirror/language';
import { Annotation, EditorSelection, EditorState, type Extension, Prec } from '@codemirror/state';
import { drawSelection, EditorView, keymap } from '@codemirror/view';
import { inlineParser } from './grammar.ts';
import { type Hosts, hosts } from './hosts.ts';
import { pageKeys, run } from './keys.ts';
import { COMMANDS } from './commands.ts';
import { marks } from './marks.ts';
import { names } from './lines.ts';
import { settled } from './settle.ts';

const language = new Language(defineLanguageFacet({}), inlineParser, [], 'markdown-cell');

/** The change came from the page, so the page already has it. */
export const fromPage = Annotation.define<boolean>();

/** A "|" would end the cell, and so would a new line. */
const inside = EditorState.transactionFilter.of((tr) => {
  if (!tr.docChanged || tr.annotation(fromPage)) return tr;
  let wrong = false;
  tr.changes.iterChanges((_fromA, _toA, _fromB, _toB, text) => {
    wrong ||= /(?<!\\)\||\n/.test(text.toString());
  });
  if (!wrong) return tr;
  const changes: { from: number; to: number; insert: string }[] = [];
  tr.changes.iterChanges((from, to, _fromB, _toB, text) => {
    changes.push({ from, to, insert: text.toString().trim().replace(/\s*\n\s*/g, ' ').replace(/(?<!\\)\|/g, '\\|') });
  });
  const set = tr.startState.changes(changes);
  const last = changes.at(-1);
  return { changes: set, selection: { anchor: set.mapPos(last?.to ?? 0, 1) }, annotations: fromPage.of(false), userEvent: 'input', scrollIntoView: true };
});

export interface CellOptions {
  parent: HTMLElement;
  text: string;
  page: EditorView;
  onText: (text: string) => void;
  /** To another cell, or out of the table. */
  onLeave: (to: 'next' | 'before' | 'under' | 'over' | 'out') => void;
  at: 'start' | 'end' | 'all' | { x: number; y: number };
  extra?: Extension;
}

export function cellEditor({ parent, text, page, onText, onLeave, at, extra = [] }: CellOptions): EditorView {
  const all: Hosts = page.state.facet(hosts);
  const leave = (to: Parameters<CellOptions['onLeave']>[0]) => () => {
    onLeave(to);
    return true;
  };
  const edge = (forward: boolean, to: 'next' | 'before') => (view: EditorView) => {
    const { main } = view.state.selection;
    if (!main.empty || view.moveByChar(main, forward).head !== main.head) return false;
    return leave(to)();
  };
  const line = (forward: boolean, to: 'under' | 'over') => (view: EditorView) => {
    const { main } = view.state.selection;
    if (view.moveVertically(main, forward).head !== main.head && Math.abs((view.coordsAtPos(view.moveVertically(main, forward).head)?.top ?? 0) - (view.coordsAtPos(main.head)?.top ?? 0)) > 4) return false;
    return leave(to)();
  };
  const keys: Extension = Prec.highest(keymap.of([
    { key: 'Tab', run: leave('next'), shift: leave('before') },
    {
      key: 'Enter',
      run: leave('under'),
      shift: (view) => {
        view.dispatch({ ...view.state.replaceSelection('<br>'), userEvent: 'input' });
        return true;
      },
    },
    { key: 'Mod-Enter', run: leave('out') },
    { key: 'Escape', run: leave('out') },
    { key: 'ArrowRight', run: edge(true, 'next') },
    { key: 'ArrowLeft', run: edge(false, 'before') },
    { key: 'ArrowDown', run: line(true, 'under') },
    { key: 'ArrowUp', run: line(false, 'over') },
    { key: 'Mod-z', run: () => undo(page), preventDefault: true },
    { key: 'Mod-y', mac: 'Mod-Shift-z', run: () => redo(page), preventDefault: true },
    // A cell holds words and nothing larger.
    ...['Mod-Alt-0', 'Mod-Alt-1', 'Mod-Alt-2', 'Mod-Alt-3', 'Mod-Shift-7', 'Mod-Shift-8', 'Mod-Shift-9', 'Mod-Shift-.', 'Mod-Alt-c'].map((key) => ({ key, run: () => true })),
    { key: 'Mod-b', run: run(COMMANDS.bold), preventDefault: true },
  ]));
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc: text,
      extensions: [
        hosts.of(all),
        language,
        names,
        inside,
        settled,
        marks,
        keys,
        pageKeys,
        keymap.of(standardKeymap),
        matchMedia('(pointer: fine)').matches ? drawSelection() : [],
        EditorView.lineWrapping,
        EditorView.editorAttributes.of({ class: 'ed-page ed-cell-editor' }),
        EditorView.contentAttributes.of({ spellcheck: 'true', autocorrect: 'on', autocapitalize: 'sentences' }),
        EditorView.updateListener.of((update) => {
          if (update.docChanged && !update.transactions.some((tr) => tr.annotation(fromPage))) onText(update.state.doc.toString());
        }),
        extra,
      ],
    }),
  });
  const { length } = view.state.doc;
  const place = typeof at === 'object' ? (view.posAtCoords(at) ?? length) : at === 'start' ? 0 : length;
  view.dispatch({ selection: at === 'all' ? EditorSelection.single(0, length) : EditorSelection.single(place), userEvent: 'select' });
  return view;
}
