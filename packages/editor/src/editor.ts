// One editor for pages, code and plain text. It holds the text of a file, and
// gives back every byte of it that nobody touched.

import { diff } from '@codemirror/merge';
import { type ChangeSpec, Compartment, EditorState, type Extension, Text, Transaction } from '@codemirror/state';
import { redo, redoDepth, undo, undoDepth } from '@codemirror/commands';
import { EditorView } from '@codemirror/view';
import { type Kept, open, openText, save } from './bytes.ts';
import { keepEnds, oddEndsOf } from './ends.ts';
import { blockAt } from './markdown/blocks.ts';
import { type CommandName, COMMANDS, type ListKind } from './markdown/commands.ts';
import { hosts } from './markdown/hosts.ts';
import type { Format } from './markdown/inline.ts';
import { askForLink } from './markdown/links.ts';
import { enterTable, pickPicture } from './markdown/offer.ts';
import { looksAt } from './markdown/settle.ts';
import { cellIn } from './markdown/table.ts';
import { page, type PageOptions } from './markdown/page.ts';

export type Kind = { kind: 'page' } & PageOptions;

export interface EditorOptions {
  parent: HTMLElement;
  /** The file, as its bytes or as text. */
  file: Uint8Array | string;
  show: Kind;
  locked?: boolean;
  /** After every change somebody made here. */
  onChange?: () => void;
  /** After every change and every move of the cursor. */
  onUpdate?: () => void;
  onSave?: () => void;
  extra?: Extension;
}

/** What a toolbar shows as on. */
export interface Now {
  looks: ReadonlySet<Format>;
  heading: number;
  list: ListKind | null;
  quote: boolean;
  code: boolean;
  /** In a table cell, which holds words and nothing larger. */
  cell: boolean;
  locked: boolean;
  undo: boolean;
  redo: boolean;
}

const same = (a: Now, b: Now) => (Object.keys(a) as (keyof Now)[]).every((key) => (key === 'looks' ? a.looks.size === b.looks.size && [...a.looks].every((one) => b.looks.has(one)) : a[key] === b[key]));

export type Action = CommandName | 'link' | 'picture' | 'undo' | 'redo';

export class Editor {
  readonly view: EditorView;
  private readonly watching = new Set<() => void>();
  private last: Now | null = null;
  private readonly kept: Omit<Kept, 'odd'>;
  private readonly lock = new Compartment();

  constructor({ parent, file, show, locked = false, onChange, onUpdate, onSave, extra = [] }: EditorOptions) {
    const { text, odd, ...kept } = typeof file === 'string' ? openText(file) : open(file);
    this.kept = kept;
    parent.classList.add('nb-editor');
    const { kind: _kind, ...options } = show;
    this.view = new EditorView({
      parent,
      state: EditorState.create({
        doc: Text.of(text.split('\n')),
        extensions: [
          // Only "\n" is a line break here. The others were put aside on opening.
          EditorState.lineSeparator.of('\n'),
          keepEnds(odd),
          this.lock.of(this.locks(locked)),
          page(options),
          EditorView.updateListener.of((update) => {
            if (update.docChanged && !update.transactions.every((tr) => tr.annotation(Transaction.remote))) onChange?.();
            if (update.docChanged || update.selectionSet || update.focusChanged || update.transactions.some((tr) => tr.effects.length > 0)) {
              onUpdate?.();
              for (const tell of this.watching) tell();
            }
          }),
          EditorView.domEventHandlers({
            keydown(event) {
              if (!onSave || event.key !== 's' || !(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey) return false;
              event.preventDefault();
              onSave();
              return true;
            },
          }),
          extra,
        ],
      }),
    });
  }

  private locks = (locked: boolean) => [EditorState.readOnly.of(locked), EditorView.editable.of(!locked)];

  get text(): string {
    return this.view.state.doc.toString();
  }

  /** The file as it should be saved. */
  get bytes(): Uint8Array {
    return save(this.text, { ...this.kept, odd: oddEndsOf(this.view.state) });
  }

  set locked(locked: boolean) {
    this.view.dispatch({ effects: this.lock.reconfigure(this.locks(locked)) });
  }

  /** Somebody else changed the file. Only what is different changes here, so the
   * cursor stays where it is, and undo does not take their work back. */
  replace(file: Uint8Array | string): void {
    const { text } = typeof file === 'string' ? openText(file) : open(file);
    const old = this.text;
    if (text === old) return;
    const changes: ChangeSpec[] = diff(old, text, { scanLimit: 500, timeout: 200 }).map(({ fromA, toA, fromB, toB }) => ({ from: fromA, to: toA, insert: text.slice(fromB, toB) }));
    this.view.dispatch({ changes, annotations: [Transaction.remote.of(true), Transaction.addToHistory.of(false)] });
  }

  /** Tells about every change, every move of the cursor and every look. */
  watch = (tell: () => void): (() => void) => {
    this.watching.add(tell);
    return () => this.watching.delete(tell);
  };

  /** The same object as long as nothing in it changed. */
  now = (): Now => {
    const { state } = this.view;
    const cell = cellIn(this.view);
    const next: Now = {
      looks: looksAt((cell ?? this.view).state),
      ...blockAt(state),
      ...(cell ? { heading: 0, list: null, quote: false, code: false } : {}),
      cell: cell !== null,
      locked: state.readOnly,
      undo: undoDepth(state) > 0,
      redo: redoDepth(state) > 0,
    };
    if (!this.last || !same(this.last, next)) this.last = next;
    return this.last;
  };

  /** Does what a toolbar button says, in the page or in the cell somebody is in. */
  do(action: Action): void {
    const cell = cellIn(this.view);
    const view = cell ?? this.view;
    if (action === 'undo') undo(this.view);
    else if (action === 'redo') redo(this.view);
    else if (action === 'picture') return pickPicture(this.view);
    else if (action === 'link') return void askForLink(view);
    else {
      const spec = COMMANDS[action](view.state);
      if (spec) view.dispatch(spec);
      if (action === 'table') return enterTable(this.view);
    }
    view.focus();
    for (const tell of this.watching) tell();
  }

  /** Whether the program around the editor can keep pictures. */
  get canAdd(): boolean {
    return this.view.state.facet(hosts).add !== undefined;
  }

  focus(): void {
    this.view.focus();
  }

  destroy(): void {
    this.view.destroy();
  }
}
