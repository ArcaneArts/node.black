// A page without a browser. "|" is the cursor, "[[" and "]]" what is selected.

import { history } from '@codemirror/commands';
import { EditorSelection, EditorState, type TransactionSpec } from '@codemirror/state';
import { backspace, deleteForward, enter, nearby } from '../src/markdown/blocks.ts';
import { messageParser } from '../src/markdown/grammar.ts';
import { markdownLanguage } from '../src/markdown/language.ts';
import { read, shown } from '../src/markdown/inline.ts';
import { breaking, definedIn, describe, flatAt, isEmptyParagraph } from '../src/markdown/lines.ts';
import { restingPlace, settled } from '../src/markdown/settle.ts';

const language = markdownLanguage([]);
const messageLanguage = markdownLanguage([], messageParser);

export class Page {
  state: EditorState;
  /** `message` is a chat message, where a new line is one new line. */
  constructor(marked: string, message = false) {
    const from = marked.indexOf('[[');
    const at = from >= 0 ? from : marked.indexOf('|');
    const to = from >= 0 ? marked.indexOf(']]') - 2 : at;
    const doc = from >= 0 ? marked.replace('[[', '').replace(']]', '') : at >= 0 ? marked.replace('|', '') : marked;
    this.state = EditorState.create({ doc, selection: at >= 0 ? EditorSelection.single(at, to) : undefined, extensions: [message ? [messageLanguage, breaking.of(true)] : language, history(), settled] });
  }
  do(spec: TransactionSpec | null): this {
    if (spec) this.state = this.state.update(spec).state;
    return this;
  }
  /** Types the way a keyboard does, one letter at a time. */
  type(text: string): this {
    for (const char of text) {
      if (char === '\n') this.do(enter(this.state));
      else this.do({ ...this.state.replaceSelection(char), userEvent: 'input.type' });
    }
    return this;
  }
  back(times = 1): this {
    for (let i = 0; i < times; i++) this.delete(false);
    return this;
  }
  delete(forward: boolean, word = false): this {
    const { main } = this.state.selection;
    const event = forward ? 'delete.forward' : 'delete.backward';
    if (!main.empty) return this.do({ changes: { from: main.from, to: main.to }, selection: { anchor: main.from }, userEvent: 'delete.selection' });
    const block = forward ? deleteForward(this.state) : backspace(this.state);
    if (block) return this.do(block);
    const other = nearby(this.state, main.head, forward, word);
    if (other === null) return this;
    return this.do({ changes: { from: Math.min(main.head, other), to: Math.max(main.head, other) }, userEvent: event });
  }
  go(at: number): this {
    return this.do({ selection: { anchor: at }, userEvent: 'select' });
  }
  get text(): string {
    return this.state.doc.toString();
  }
  /** The file with the cursor in it. */
  get marked(): string {
    const { from, to, empty } = this.state.selection.main;
    if (empty) return `${this.text.slice(0, from)}|${this.text.slice(from)}`;
    return `${this.text.slice(0, from)}[[${this.text.slice(from, to)}]]${this.text.slice(to)}`;
  }
  /** What someone reads, one line for each paragraph. */
  get page(): string[] {
    return this.rows.map(({ lead, words }) => lead + words);
  }
  /** Every letter of it, without the spaces and what lists start with. */
  get letters(): string {
    return this.rows.map(({ words }) => words.replace(/^(?:h\d |(?:code|table|rule|raw|front): )/, '').replace(/\s/g, '')).join('');
  }
  get rows(): { lead: string; words: string }[] {
    const out: { lead: string; words: string }[] = [];
    const { doc } = this.state;
    for (let number = 1; number <= doc.lines; number++) {
      const info = describe(this.state, doc.line(number));
      const lead = `${'>'.repeat(info.quotes)}${'  '.repeat(Math.max(0, info.items.length - 1))}${info.items.at(-1)?.starts ? (info.task ? (info.task.done ? '[x] ' : '[ ] ') : info.items.at(-1)?.ordered ? `${doc.sliceString(info.items.at(-1)?.mark.from ?? 0, info.items.at(-1)?.mark.to)} ` : '- ') : ''}`;
      if (info.kind === 'blank') {
        if (isEmptyParagraph(this.state, info)) out.push({ lead, words: '' });
      } else if (info.kind === 'words' || info.kind === 'heading') {
        if (info.leaf && !info.first) continue;
        const flat = flatAt(this.state, info);
        out.push({ lead, words: `${info.kind === 'heading' ? `h${info.level} ` : ''}${shown(read(flat?.text ?? '', definedIn(this.state)))}` });
      } else if (info.kind !== 'under' && info.kind !== 'fence') out.push({ lead, words: `${info.kind}: ${doc.sliceString(info.start, info.line.to)}` });
    }
    return out;
  }
  /** Whether the cursor or the selection is on a line of this kind. */
  touches(kind: string): boolean {
    const { from, to } = this.state.selection.main;
    const { doc } = this.state;
    for (let number = doc.lineAt(from).number; number <= doc.lineAt(to).number; number++) if (describe(this.state, doc.line(number)).kind === kind) return true;
    return false;
  }
  rest(way: 1 | -1 = 1): this {
    return this.go(restingPlace(this.state, this.state.selection.main.head, way));
  }
}
