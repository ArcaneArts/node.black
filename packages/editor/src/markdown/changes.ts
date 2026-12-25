// What changed between two versions of a page, shown in the page as it looks
// when it is done: new words are marked, and removed ones stand struck through
// where they were. It goes by what somebody reads. A word that became bold is
// new, and a star that nobody sees is not.

import { EditorState, type Extension, type Range, StateField } from '@codemirror/state';
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType } from '@codemirror/view';
import { between } from '../between.ts';
import { gridOf } from './grid.ts';
import { type Atom, read } from './inline.ts';
import { markdownLanguage } from './language.ts';
import { definedIn, describe, flatAt, names, toFile } from './lines.ts';
import { cellsAt } from './table.ts';

interface Span {
  from: number;
  to: number;
}

/** Something somebody reads, and where the file has it. */
interface Letter extends Span {
  show: string;
  /** What gives it its look, such as the stars around a bold word. */
  marks: Span[];
}

/** A paragraph, a heading, an item, a line of code or a cell. */
interface Block extends Span {
  letters: Letter[];
  /** The box of a task, or what makes it a heading. */
  lead?: Span;
  heading: number;
  /** How many lists and quotes it is in. */
  deep: number;
  cell: { table: number; row: number; column: number } | null;
}

/** `place` is where a place in the text that was read is in the file. */
const lettersOf = (atoms: readonly Atom[], place: (at: number) => number): Letter[] => atoms.map(({ at, src, show, kind, wraps }) => ({
  from: place(at),
  to: place(at + src.length),
  show: kind === 'object' ? (/^!?\[([^\]]*)/.exec(src)?.[1] || '\u2026') : kind === 'hard' ? ' ' : show,
  marks: wraps.flatMap((wrap) => [{ from: place(wrap.from - wrap.open.length), to: place(wrap.from) }, { from: place(wrap.to), to: place(wrap.to + wrap.close.length) }]),
}));

function blocksOf(state: EditorState): Block[] {
  const out: Block[] = [];
  const { doc } = state;
  const defined = definedIn(state);
  for (let number = 1; number <= doc.lines; number++) {
    const line = doc.line(number);
    const info = describe(state, line);
    const { kind, leaf } = info;
    const deep = info.items.length + info.quotes;
    if (kind === 'blank' || kind === 'under' || kind === 'fence' || kind === 'front' || kind === 'rule') continue;
    if (kind === 'table') {
      if (!info.first || !leaf) continue;
      const grid = gridOf(doc.sliceString(leaf.from, doc.lineAt(leaf.to).to));
      grid?.rows.forEach((row, y) => row.cells.forEach((cell, x) => out.push({
        from: leaf.from + cell.from,
        to: leaf.from + cell.to,
        letters: lettersOf(read(cell.text, defined), (at) => leaf.from + cell.from + at),
        heading: 0,
        deep,
        cell: { table: leaf.from, row: y, column: x },
      })));
      continue;
    }
    const flat = flatAt(state, info);
    if (!flat) {
      const start = Math.min(info.start, line.to);
      out.push({ from: line.from, to: line.to, letters: [...line.text.slice(start - line.from)].reduce<Letter[]>((all, show) => {
        const from = all.at(-1)?.to ?? start;
        all.push({ from, to: from + show.length, show, marks: [] });
        return all;
      }, []), heading: 0, deep, cell: null });
      continue;
    }
    if (leaf && !info.first) continue;
    const lead = info.task ?? (info.kind === 'heading' ? { from: line.from, to: info.start } : null);
    out.push({ ...(lead ? { lead } : {}), from: line.from, to: flat.parts.at(-1)?.to ?? line.to, letters: lettersOf(read(flat.text, defined), (at) => toFile(flat, at)), heading: info.kind === 'heading' ? info.level : 0, deep, cell: null });
  }
  return out;
}

interface Hunk {
  gone: Span;
  put: Span;
}

const LETTER = /[\p{L}\p{N}\p{M}]/u;
const inWord = (text: string, at: number) => LETTER.test(text.charAt(at - 1)) && LETTER.test(text.charAt(at));

/** What is different, in whole words, because nobody reads "2 1 3 0" as 210 and
 * 230. Words that were replaced one after the other are one change. */
function wholeWords(was: string, now: string): Hunk[] {
  const out: Hunk[] = [];
  between(was, now).iterChanges((fromA, toA, fromB, toB) => {
    const [gone, put] = [{ from: fromA, to: toA }, { from: fromB, to: toB }];
    while (gone.from > 0 && put.from > 0 && was[gone.from - 1] === now[put.from - 1] && (inWord(was, gone.from) || inWord(now, put.from))) [gone.from, put.from] = [gone.from - 1, put.from - 1];
    while (gone.to < was.length && put.to < now.length && was[gone.to] === now[put.to] && (inWord(was, gone.to) || inWord(now, put.to))) [gone.to, put.to] = [gone.to + 1, put.to + 1];
    const last = out.at(-1);
    const both = (one: Hunk) => one.gone.from < one.gone.to && one.put.from < one.put.to;
    const beside = last && both(last) && both({ gone, put }) && /^[^\p{L}\p{N}\n|]{0,3}$/u.test(was.slice(last.gone.to, gone.from));
    if (last && (beside || gone.from < last.gone.to || put.from < last.put.to)) [last.gone.to, last.put.to] = [Math.max(last.gone.to, gone.to), Math.max(last.put.to, put.to)];
    else out.push({ gone, put });
  });
  return out;
}

const meet = (a: Span, b: Span) => a.from < b.to && b.from < a.to;

class Gone extends WidgetType {
  readonly text: string;
  /** Null inside a line. */
  readonly block: { heading: number; deep: number } | null;
  constructor(text: string, block: { heading: number; deep: number } | null) {
    super();
    this.text = text;
    this.block = block;
  }
  override eq(other: Gone): boolean {
    return other.text === this.text && other.block?.heading === this.block?.heading && other.block?.deep === this.block?.deep;
  }
  override toDOM(): HTMLElement {
    const dom = document.createElement('del');
    dom.textContent = this.text;
    dom.className = this.block ? `ed-gone ed-gone-block${this.block.heading > 0 ? ` ed-heading ed-h${this.block.heading}` : ''}` : 'ed-gone';
    if (this.block) dom.style.setProperty('--in', String(this.block.deep));
    return dom;
  }
}

interface CellChange {
  table: number;
  row: number;
  column: number;
  gone: string;
  isNew: boolean;
}

interface Changes {
  marks: DecorationSet;
  cells: CellChange[];
}

/** A text without an editor, read the way the page reads its own. */
export const asPage = (text: string) => EditorState.create({ doc: text, extensions: [EditorState.lineSeparator.of('\n'), markdownLanguage([]), names] });

export function changesOf(was: string, state: EditorState): Changes {
  const now = state.doc.toString();
  const hunks = wholeWords(was, now);
  if (hunks.length === 0) return { marks: Decoration.none, cells: [] };
  const [blocks, old] = [blocksOf(state), blocksOf(asPage(was))];
  const marks: Range<Decoration>[] = [];
  const cells = new Map<string, CellChange>();
  const cellOf = ({ table, row, column }: NonNullable<Block['cell']>): CellChange => {
    const key = `${table} ${row} ${column}`;
    const known = cells.get(key) ?? { table, row, column, gone: '', isNew: false };
    cells.set(key, known);
    return known;
  };

  // Both lists are in order, so each is gone through once.
  let first = 0;
  for (const block of blocks) {
    while (first < hunks.length && (hunks[first]?.put.to ?? 0) < block.from) first++;
    const near: Span[] = [];
    for (let i = first; i < hunks.length && (hunks[i]?.put.from ?? 0) <= block.to; i++) near.push(hunks[i]?.put ?? { from: 0, to: 0 });
    if (near.length === 0) continue;
    // A box that was ticked, or a paragraph that became a heading.
    const { lead } = block;
    const whole = lead !== undefined && near.some((put) => meet(put, lead));
    let from = -1;
    let to = -1;
    const end = () => {
      if (from >= 0 && state.sliceDoc(from, to).trim()) marks.push(Decoration.mark({ class: 'ed-new' }).range(from, to));
      from = -1;
    };
    for (const letter of block.letters) {
      if (!whole && !near.some((put) => meet(put, letter) || letter.marks.some((one) => meet(put, one)))) end();
      else {
        if (block.cell) cellOf(block.cell).isNew = true;
        else if (from < 0) from = letter.from;
        to = letter.to;
      }
    }
    end();
  }

  first = 0;
  for (const { gone, put } of hunks) {
    if (gone.from === gone.to) continue;
    while (first < old.length && (old[first]?.to ?? 0) <= gone.from) first++;
    const inline: string[] = [];
    for (let i = first; i < old.length && (old[i]?.from ?? 0) < gone.to; i++) {
      const block = old[i];
      const letters = block?.letters.filter((letter) => meet(gone, letter)) ?? [];
      const text = letters.map(({ show }) => show).join('');
      if (!block || !text.trim()) continue;
      const here = blocks.find((one) => one.cell && put.from >= one.from && put.from <= one.to);
      if (here?.cell) {
        const cell = cellOf(here.cell);
        cell.gone = cell.gone ? `${cell.gone} ${text}` : text;
      } else if (letters.length < block.letters.length) inline.push(text);
      else {
        const line = state.doc.lineAt(put.from);
        const above = put.from === line.from;
        marks.push(Decoration.widget({ widget: new Gone(text, { heading: block.heading, deep: block.deep }), block: true, side: above ? -1 : 1 }).range(above ? line.from : line.to));
      }
    }
    if (inline.length > 0) marks.push(Decoration.widget({ widget: new Gone(inline.join(' '), null), side: -1 }).range(put.from));
  }
  return { marks: Decoration.set(marks, true), cells: [...cells.values()] };
}

/** Shows what is different from an older version of this page. */
export function changedSince(was: string): Extension {
  const field = StateField.define<Changes>({
    create: (state) => changesOf(was, state),
    update: (value, tr) => (tr.docChanged ? changesOf(was, tr.state) : value),
    provide: (self) => EditorView.decorations.from(self, ({ marks }) => marks),
  });
  // Tables draw their own cells.
  const tables = ViewPlugin.fromClass(class {
    constructor(view: EditorView) {
      this.soon(view);
    }
    update(update: ViewUpdate) {
      if (update.docChanged || update.viewportChanged) this.soon(update.view);
    }
    private soon(view: EditorView) {
      view.requestMeasure({
        key: this,
        read: () => cellsAt(view),
        write: (found) => {
          for (const { table, cell } of found) for (const one of view.state.field(field).cells) {
            const dom = one.table === table ? cell(one.row, one.column) : null;
            if (!dom || dom.dataset['changed'] !== undefined) continue;
            dom.dataset['changed'] = '';
            if (one.isNew) {
              const mark = document.createElement('span');
              mark.className = 'ed-new';
              mark.append(...dom.childNodes);
              dom.append(mark);
            }
            if (one.gone) dom.prepend(new Gone(one.gone, null).toDOM(), ' ');
          }
        },
      });
    }
  });
  return [field, tables];
}
