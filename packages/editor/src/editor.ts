// One editor for pages, code and plain text. It holds the text of a file, and
// gives back every byte of it that nobody touched.

import { insertBracket } from '@codemirror/autocomplete';
import { type ChangeDesc, Compartment, EditorState, type Extension, StateEffect, StateField, Text, Transaction } from '@codemirror/state';
import { indentLess, indentMore, isolateHistory, redo, redoDepth, undo, undoDepth } from '@codemirror/commands';
import { EditorView } from '@codemirror/view';
import { between } from './between.ts';
import { type Kept, open, openText, save } from './bytes.ts';
import { keepEnds, oddEndsOf } from './ends.ts';
import './words.css';
import './editor.css';
import { type Comment, commentLines, compareWith, type Problem, withComments, withProblems } from './code/beside.ts';
import { code, type CodeOptions, speak } from './code/code.ts';
import { gotoLine, openSearchPanel } from './code/find.ts';
import { blockAt } from './markdown/blocks.ts';
import { type CommandName, COMMANDS, type ListKind } from './markdown/commands.ts';
import { hosts } from './markdown/hosts.ts';
import type { Format } from './markdown/inline.ts';
import { askForLink } from './markdown/links.ts';
import { enterTable, pickPicture } from './markdown/offer.ts';
import { looksAt } from './markdown/settle.ts';
import { cellIn } from './markdown/table.ts';
import { page, type PageOptions } from './markdown/page.ts';
import { wordsIn } from './markdown/outline.ts';
import { selected } from './markdown/clip.ts';
import type { Align } from './rich/read.ts';
import { replaceSource, rich, richAt, type RichNow, type RichOptions, setAlign, setLook, sourceOf } from './rich/rich.ts';
import type { Wanted } from './rich/edit.ts';
import { type Talk, type Talking, talking, withTalks } from './talks.ts';

/** A Markdown page, rich text, code, or plain text. */
export type Kind = ({ kind: 'page' } & PageOptions) | ({ kind: 'rich' } & RichOptions) | ({ kind: 'code' | 'plain' } & Omit<CodeOptions, 'bare'>);

export interface EditorOptions {
  parent: HTMLElement;
  /** The file, as its bytes or as text. */
  file: Uint8Array | string;
  show: Kind;
  locked?: boolean;
  /** After every change somebody made here. */
  onChange?: () => void;
  /** Words from somebody else came in. */
  onTheirs?: () => void;
  /** After every change and every move of the cursor. */
  onUpdate?: () => void;
  onSave?: () => void;
  /** Comments on words. Asked for each time, so it is always the latest. */
  talking?: () => Talking;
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
  /** For rich text, which has looks of its own. */
  rich: RichNow | null;
}

/** One letter for each byte. */
function lettersOf(bytes: Uint8Array): string {
  let out = '';
  for (let at = 0; at < bytes.length; at += 8192) out += String.fromCharCode(...bytes.subarray(at, at + 8192));
  return out;
}

const setCovered = StateEffect.define<number>();
const coveredBelow = StateField.define<number>({
  create: () => 0,
  update: (value, tr) => tr.effects.reduce((now, effect) => (effect.is(setCovered) ? effect.value : now), value),
});

const same = (a: Now, b: Now) => (Object.keys(a) as (keyof Now)[]).every((key) => (key === 'rich' ? JSON.stringify(a.rich) === JSON.stringify(b.rich) : key === 'looks' ? a.looks.size === b.looks.size && [...a.looks].every((one) => b.looks.has(one)) : a[key] === b[key]));

export type Action = CommandName | 'link' | 'picture' | 'undo' | 'redo' | 'find' | 'line';

export class Editor {
  readonly view: EditorView;
  private readonly watching = new Set<() => void>();
  private readonly following = new Set<(changes: ChangeDesc) => void>();
  private last: Now | null = null;
  private readonly kept: Omit<Kept, 'odd'>;
  private readonly lock = new Compartment();
  private readonly language = new Compartment();
  private readonly kind: Kind['kind'];

  constructor({ parent, file, show, locked = false, onChange, onTheirs, onUpdate, onSave, talking: now, extra = [] }: EditorOptions) {
    // Rich text is a file of its own kind. The page only holds what somebody sees.
    const written = show.kind === 'rich' ? rich(typeof file === 'string' ? file : lettersOf(file), show) : null;
    const { text, odd, ...kept } = written ? openText(written.text) : typeof file === 'string' ? openText(file) : open(file);
    this.kept = kept;
    parent.classList.add('ed-editor');
    this.kind = show.kind;
    this.view = new EditorView({
      parent,
      state: EditorState.create({
        doc: Text.of(text.split('\n')),
        extensions: [
          // Only "\n" is a line break here. The others were put aside on opening.
          EditorState.lineSeparator.of('\n'),
          keepEnds(odd),
          // On a new screen each line comes in by itself, and not the whole text as one.
          EditorView.contentAttributes.of({ 'data-enter': 'each' }),
          coveredBelow,
          EditorView.scrollMargins.of((view) => ({ bottom: view.state.field(coveredBelow) })),
          this.lock.of(this.locks(locked)),
          show.kind === 'page' ? page(show) : show.kind === 'rich' ? (written?.extension ?? []) : code({ ...show, bare: show.kind === 'plain' }, text, this.language),
          now ? talking({ now, words: show.kind === 'page' ? (state) => wordsIn(selected(state), 'file') : (state) => state.sliceDoc(state.selection.main.from, state.selection.main.to) }) : [],
          EditorView.updateListener.of((update) => {
            if (update.docChanged) for (const tell of this.following) tell(update.changes);
            if (update.docChanged || (written && sourceOf(update.startState) !== sourceOf(update.state))) (update.transactions.every((tr) => tr.annotation(Transaction.remote)) ? onTheirs : onChange)?.();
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
    if (show.kind === 'code') speak(this.view, this.language, show.name);
  }

  private locks = (locked: boolean) => [EditorState.readOnly.of(locked), EditorView.editable.of(!locked)];

  /** The text of the file. */
  get text(): string {
    return this.kind === 'rich' ? sourceOf(this.view.state) : this.view.state.doc.toString();
  }

  /** The file as it should be saved. */
  get bytes(): Uint8Array {
    if (this.kind === 'rich') return Uint8Array.from(this.text, (letter) => letter.charCodeAt(0));
    return save(this.text, { ...this.kept, odd: oddEndsOf(this.view.state) });
  }

  set locked(locked: boolean) {
    this.view.dispatch({ effects: this.lock.reconfigure(this.locks(locked)) });
  }

  /** Somebody else changed the file. Only what is different changes here, so the
   * cursor stays where it is, and undo does not take their work back. */
  replace(file: Uint8Array | string): void {
    if (this.kind === 'rich') return replaceSource(this.view, typeof file === 'string' ? file : lettersOf(file));
    const { text } = typeof file === 'string' ? openText(file) : open(file);
    const old = this.text;
    if (text === old) return;
    const changes = between(old, text);
    this.view.dispatch({ changes, annotations: [Transaction.remote.of(true), Transaction.addToHistory.of(false)] });
  }

  /** Tells about every change, every move of the cursor and every look. */
  watch = (tell: () => void): (() => void) => {
    this.watching.add(tell);
    return () => this.watching.delete(tell);
  };

  /** Tells how places in the text moved, after every change, whoever made it. */
  follow = (tell: (changes: ChangeDesc) => void): (() => void) => {
    this.following.add(tell);
    return () => this.following.delete(tell);
  };

  /** Puts letters in the place of others, for something that is drawn from the
   * text and changes it, such as a switch. It is one step to undo, and like
   * typing for everybody else in the text. False if nobody may write here now. */
  put(puts: readonly { from: number; to: number; insert: string }[]): boolean {
    if (this.view.state.readOnly) return false;
    this.view.dispatch({ changes: puts, userEvent: 'input', annotations: isolateHistory.of('full') });
    return true;
  }

  /** The same object as long as nothing in it changed. */
  now = (): Now => {
    const { state } = this.view;
    const cell = cellIn(this.view);
    const isPage = this.kind === 'page';
    const next: Now = {
      looks: isPage ? looksAt((cell ?? this.view).state) : new Set(),
      ...(isPage ? blockAt(state) : { heading: 0, list: null, quote: false, code: true }),
      ...(cell ? { heading: 0, list: null, quote: false, code: false } : {}),
      cell: cell !== null,
      locked: state.readOnly,
      undo: undoDepth(state) > 0,
      redo: redoDepth(state) > 0,
      rich: this.kind === 'rich' ? richAt(state) : null,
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
    else if (action === 'find') return void openSearchPanel(this.view);
    else if (action === 'line') return void gotoLine(this.view);
    else if (this.kind !== 'page') {
      if (action === 'deeper') indentMore(view);
      else if (action === 'shallower') indentLess(view);
      else return;
    }
    else if (action === 'link') return void askForLink(view);
    else {
      const spec = COMMANDS[action](view.state);
      if (spec) view.dispatch(spec);
      if (action === 'table') return enterTable(this.view);
    }
    view.focus();
    for (const tell of this.watching) tell();
  }

  /** Changes the letters somebody selected, or whatever they type next. */
  look(wanted: Wanted): void {
    setLook(this.view, wanted);
    this.view.focus();
  }

  /** Aligns the paragraphs somebody selected. */
  align(to: Align): void {
    setAlign(this.view, to);
    this.view.focus();
  }

  /** Marks the lines that differ from this text, such as the last commit. Null stops. */
  compareWith(text: string | null): void {
    this.view.dispatch({ effects: compareWith(text === null ? null : openText(text).text) });
  }

  /** Comments beside their lines. They move along with them. */
  set comments(all: readonly Comment[]) {
    this.view.dispatch({ effects: withComments(all) });
  }

  /** The line each comment is at now. */
  get commentLines(): { id: string; line: number }[] {
    return commentLines(this.view.state);
  }

  /** Marks the words that comments are about. `chosen` is the one that is open. */
  talks(all: readonly Talk[], chosen: string | null = null): void {
    withTalks(this.view, all, chosen);
  }

  set problems(all: readonly Problem[]) {
    this.view.dispatch({ effects: withProblems(all) });
  }

  /** Puts the cursor on a line, counted from 1, and shows it. */
  goTo(line: number): void {
    const { doc } = this.view.state;
    const { from } = doc.line(Math.max(1, Math.min(doc.lines, line)));
    this.view.dispatch({ selection: { anchor: from }, effects: EditorView.scrollIntoView(from, { y: 'center' }) });
    this.view.focus();
  }

  /** Whether the program around the editor can keep pictures. */
  get canAdd(): boolean {
    return this.view.state.facet(hosts).add !== undefined;
  }

  get isPage(): boolean {
    return this.kind === 'page';
  }

  /** Types something at the cursor, with its partner if it is a bracket. */
  type(text: string): void {
    const view = cellIn(this.view) ?? this.view;
    view.dispatch(insertBracket(view.state, text) ?? { ...view.state.replaceSelection(text), userEvent: 'input.type', scrollIntoView: true });
  }

  /** How much is covered at the bottom, by a keyboard for example. The cursor
   * stays above it. */
  set covered(pixels: number) {
    if (this.view.state.field(coveredBelow) === pixels) return;
    this.view.dispatch({ effects: setCovered.of(pixels) });
    if (pixels > 0) this.view.dispatch({ effects: EditorView.scrollIntoView(this.view.state.selection.main.head, { y: 'nearest' }) });
  }

  focus(): void {
    this.view.focus();
  }

  blur(): void {
    if (this.view.dom.contains(document.activeElement) && document.activeElement instanceof HTMLElement) document.activeElement.blur();
  }

  destroy(): void {
    this.view.destroy();
  }
}
