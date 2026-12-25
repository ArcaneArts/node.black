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
  heading: number;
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
    if (kind === 'blank' || kind === 'under' || kind === 'fence' || kind === 'front' || kind === 'rule') continue;
    if (kind === 'table') {
      if (!info.first || !leaf) continue;
      const grid = gridOf(doc.sliceString(leaf.from, doc.lineAt(leaf.to).to));
      grid?.rows.forEach((row, y) => row.cells.forEach((cell, x) => out.push({
        from: leaf.from + cell.from,
        to: leaf.from + cell.to,
        letters: lettersOf(read(cell.text, defined), (at) => leaf.from + cell.from + at),
        heading: 0,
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
      }, []), heading: 0, cell: null });
      continue;
    }
    if (leaf && !info.first) continue;
    out.push({ from: line.from, to: flat.parts.at(-1)?.to ?? line.to, letters: lettersOf(read(flat.text, defined), (at) => toFile(flat, at)), heading: info.kind === 'heading' ? info.level : 0, cell: null });
  }
  return out;
}

const meet = (a: Span, b: Span) => a.from < b.to && b.from < a.to;

class Gone extends WidgetType {
  readonly text: string;
  /** Null inside a line. */
  readonly block: { heading: number } | null;
  constructor(text: string, block: { heading: number } | null) {
    super();
    this.text = text;
    this.block = block;
  }
  override eq(other: Gone): boolean {
    return other.text === this.text && other.block?.heading === this.block?.heading;
  }
  override toDOM(): HTMLElement {
    const dom = document.createElement('del');
    dom.textContent = this.text;
    dom.className = this.block ? `ed-gone ed-gone-block${this.block.heading > 0 ? ` ed-heading ed-h${this.block.heading}` : ''}` : 'ed-gone';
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

/** An older text, read the way the page reads its own. */
const older = (text: string) => EditorState.create({ doc: text, extensions: [EditorState.lineSeparator.of('\n'), markdownLanguage([]), names] });

function changesOf(was: string, state: EditorState): Changes {
  const now = state.doc.toString();
  const hunks: { gone: Span; put: Span }[] = [];
  between(was, now).iterChanges((fromA, toA, fromB, toB) => hunks.push({ gone: { from: fromA, to: toA }, put: { from: fromB, to: toB } }));
  if (hunks.length === 0) return { marks: Decoration.none, cells: [] };
  const [blocks, old] = [blocksOf(state), blocksOf(older(was))];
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
    let from = -1;
    let to = -1;
    const end = () => {
      if (from >= 0 && state.sliceDoc(from, to).trim()) marks.push(Decoration.mark({ class: 'ed-new' }).range(from, to));
      from = -1;
    };
    for (const letter of block.letters) {
      if (!near.some((put) => meet(put, letter) || letter.marks.some((one) => meet(put, one)))) end();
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
        marks.push(Decoration.widget({ widget: new Gone(text, { heading: block.heading }), block: true, side: above ? -1 : 1 }).range(above ? line.from : line.to));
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
