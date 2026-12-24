// One editor for pages, code and plain text. It holds the text of a file, and
// gives back every byte of it that nobody touched.

import { diff } from '@codemirror/merge';
import { type ChangeSpec, Compartment, EditorState, type Extension, Text, Transaction } from '@codemirror/state';
import { EditorView } from '@codemirror/view';
import { type Kept, open, openText, save } from './bytes.ts';
import { keepEnds, oddEndsOf } from './ends.ts';
import type { Command } from './markdown/commands.ts';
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

export class Editor {
  readonly view: EditorView;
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
            if (update.docChanged || update.selectionSet || update.focusChanged || update.transactions.some((tr) => tr.effects.length > 0)) onUpdate?.();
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

  do(command: Command): boolean {
    const spec = command(this.view.state);
    if (spec) this.view.dispatch(spec);
    this.view.focus();
    return spec !== null;
  }

  focus(): void {
    this.view.focus();
  }

  destroy(): void {
    this.view.destroy();
  }
}
