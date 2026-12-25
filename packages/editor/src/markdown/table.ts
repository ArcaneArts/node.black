// A table that is edited as a table. The page keeps the text. The cell somebody
// is in has an editor of its own, and every other cell is only drawn.

import { type ChangeSpec, type EditorState } from '@codemirror/state';
import { type EditorView, ViewPlugin, type ViewUpdate, WidgetType } from '@codemirror/view';
import { openMenu } from '../menu.ts';
import { cellEditor, fromPage } from './cell.ts';
import { addColumn, addRow, type Align, type Change, fill, type Grid, gridOf, moveColumn, moveRow, removeColumn, removeRow, setAlign, setCell } from './grid.ts';
import { besideBlock } from './blocks.ts';
import { definedIn, describe } from './lines.ts';
import { read } from './inline.ts';
import { selected } from './clip.ts';
import { wordsIn } from './outline.ts';
import { paint } from './paint.ts';
import { exact } from './settle.ts';
import { offerQuote, talkingIn, talksChanged, talksIn } from '../talks.ts';

const tables = new WeakMap<HTMLElement, Table>();
const editing = new WeakMap<EditorView, EditorView>();

/** The cell somebody is writing in, if there is one. */
export const cellIn = (page: EditorView): EditorView | null => editing.get(page) ?? null;

export class TableWidget extends WidgetType {
  readonly source: string;
  /** What is before the table on its first line. */
  readonly lead: number;
  readonly style: string;
  constructor(state: EditorState, from: number, to: number) {
    super();
    const line = state.doc.lineAt(from);
    this.source = state.sliceDoc(from, state.doc.lineAt(to).to);
    this.lead = from - line.from;
    const info = describe(state, line);
    this.style = `--in:${info.items.length};--quotes:${info.quotes}`;
  }
  override eq(other: TableWidget): boolean {
    return other.source === this.source && other.lead === this.lead && other.style === this.style;
  }
  override get estimatedHeight(): number {
    return this.source.split('\n').length * 38;
  }
  override toDOM(view: EditorView): HTMLElement {
    const table = new Table(view, this);
    tables.set(table.dom, table);
    return table.dom;
  }
  override updateDOM(dom: HTMLElement): boolean {
    const table = tables.get(dom);
    if (!table) return false;
    table.take(this);
    return true;
  }
  override destroy(dom: HTMLElement): void {
    tables.get(dom)?.end();
  }
  override ignoreEvent(): boolean {
    return true;
  }
}

/** Puts the cursor into a table that starts or ends here. */
export function focusTable(view: EditorView, at: number, where: 'first' | 'last'): boolean {
  for (const dom of view.contentDOM.querySelectorAll<HTMLElement>('.ed-table')) {
    const table = tables.get(dom);
    if (!table || !table.holds(at)) continue;
    table.enter(where === 'first' ? 0 : table.grid.rows.length - 1, 0, 'start');
    return true;
  }
  return false;
}

/** The tables that are drawn now, by where they start in the file. */
export const cellsAt = (view: EditorView): { table: number; cell: (row: number, column: number) => HTMLElement | null }[] =>
  [...view.contentDOM.querySelectorAll<HTMLElement>('.ed-table')].flatMap((dom) => tables.get(dom) ?? []).map((table) => ({ table: table.from, cell: (row, column) => table.cell(row, column) }));

/** Marks the cells with words that somebody commented on. */
export const cellTalks = ViewPlugin.fromClass(class {
  private readonly view: EditorView;
  constructor(view: EditorView) {
    this.view = view;
    this.soon();
  }
  update(update: ViewUpdate) {
    if (talksChanged(update) || update.docChanged || update.viewportChanged) this.soon();
  }
  private soon() {
    this.view.requestMeasure({
      key: this,
      read: (view) => [...view.contentDOM.querySelectorAll<HTMLElement>('.ed-table')].flatMap((dom) => tables.get(dom) ?? []).map((table) => ({ table, all: table.talks() })),
      write: (found) => {
        for (const { table, all } of found) table.mark(all);
      },
    });
  }
});

interface Place {
  row: number;
  column: number;
}

class Table {
  readonly dom: HTMLElement;
  grid: Grid;
  private widget: TableWidget;
  private readonly view: EditorView;
  private readonly table: HTMLTableElement;
  private readonly more: HTMLButtonElement;
  private active: (Place & { editor: EditorView }) | null = null;
  /** The cells are being replaced, and the focus comes right back. */
  private drawing = false;

  constructor(view: EditorView, widget: TableWidget) {
    this.view = view;
    this.widget = widget;
    this.grid = gridOf(widget.source) ?? { source: widget.source, rows: [], rule: { from: 0, to: 0, lead: '', cells: [] }, align: [], columns: 0 };
    this.dom = document.createElement('div');
    this.dom.className = 'ed-table';
    this.dom.style.cssText = widget.style;
    const scroll = document.createElement('div');
    scroll.className = 'ed-table-scroll';
    this.table = document.createElement('table');
    scroll.append(this.table);
    this.dom.append(scroll);
    this.more = document.createElement('button');
    this.more.type = 'button';
    this.more.className = 'ed-table-more';
    this.more.ariaLabel = 'Rows and columns';
    this.more.ariaHasPopup = 'menu';
    this.more.hidden = true;
    this.more.textContent = '\u22ef';
    this.more.addEventListener('mousedown', (event) => event.preventDefault());
    this.more.addEventListener('click', () => this.menu());
    if (!view.state.readOnly) {
      this.dom.append(this.more, this.adder('ed-add-row', 'Add a row', () => this.addRow(this.grid.rows.length - 1)), this.adder('ed-add-column', 'Add a column', () => this.addColumn(this.grid.columns)));
    }
    this.table.addEventListener('mousedown', (event) => this.press(event));
    this.table.addEventListener('click', (event) => this.press(event));
    this.dom.addEventListener('paste', (event) => this.paste(event), true);
    this.dom.addEventListener('focusout', (event) => {
      // The window went to the back, and the cursor is where it was once it returns.
      if (this.drawing || this.dom.contains(document.activeElement)) return;
      if (!(event.relatedTarget instanceof Node && this.dom.contains(event.relatedTarget)) && !document.querySelector('.ed-menu')) this.leave();
    });
    this.draw();
  }

  /** Where the table starts in the file. */
  get from(): number {
    return this.view.posAtDOM(this.dom) + this.widget.lead;
  }

  /** Which comments each cell has, by row and column. */
  talks(): Map<string, { id: string; on: boolean }> {
    const { from } = this;
    const out = new Map<string, { id: string; on: boolean }>();
    const all = talksIn(this.view.state, from, from + this.grid.source.length);
    if (all.length > 0) this.grid.rows.forEach((row, y) => row.cells.forEach((cell, x) => {
      const here = all.filter((one) => one.from < from + cell.to && one.to > from + cell.from);
      const one = here.find(({ on }) => on) ?? here[0];
      if (one) out.set(`${y} ${x}`, one);
    }));
    return out;
  }

  mark(all: ReadonlyMap<string, { id: string; on: boolean }>): void {
    if (all.size === 0 && !this.dom.querySelector('[data-talk]')) return;
    for (const line of this.table.rows) for (const cell of line.cells) {
      const one = all.get(`${line.rowIndex} ${cell.cellIndex}`);
      if (one) cell.dataset['talk'] = one.id;
      else delete cell.dataset['talk'];
      cell.toggleAttribute('data-on', one?.on ?? false);
    }
  }

  holds(at: number): boolean {
    const { from } = this;
    return at >= from - this.widget.lead && at <= from + this.grid.source.length;
  }

  private adder(name: string, label: string, run: () => void): HTMLButtonElement {
    const dom = document.createElement('button');
    dom.type = 'button';
    dom.className = name;
    dom.ariaLabel = label;
    dom.title = label;
    dom.textContent = '+';
    dom.addEventListener('mousedown', (event) => event.preventDefault());
    dom.addEventListener('click', run);
    return dom;
  }

  /** The text changed, here or elsewhere. Draws what is different. */
  take(widget: TableWidget): void {
    const old = this.grid;
    this.widget = widget;
    this.dom.style.cssText = widget.style;
    const grid = gridOf(widget.source);
    if (!grid) return;
    this.grid = grid;
    const same = grid.rows.length === old.rows.length && grid.columns === old.columns && grid.align.join() === old.align.join();
    if (!same) {
      const { active } = this;
      if (!active || (active.row < grid.rows.length && active.column < grid.columns)) return this.draw();
      // The cell somebody was in is gone, so they go on in the nearest one.
      const { row, column } = active;
      const focused = active.editor.hasFocus;
      this.leave();
      this.draw();
      if (focused) queueMicrotask(() => this.enter(Math.min(row, this.grid.rows.length - 1), Math.min(column, this.grid.columns - 1), 'end'));
      return;
    }
    grid.rows.forEach((row, y) => {
      for (let x = 0; x < grid.columns; x++) if ((row.cells[x]?.text ?? '') !== (old.rows[y]?.cells[x]?.text ?? '')) this.fill(y, x);
    });
  }

  private draw(): void {
    const { rows, columns, align } = this.grid;
    const kept = this.active;
    const focused = kept?.editor.hasFocus ?? false;
    this.drawing = true;
    this.table.replaceChildren(...rows.map((_, y) => {
      const line = document.createElement('tr');
      for (let x = 0; x < columns; x++) {
        const cell = document.createElement(y === 0 ? 'th' : 'td');
        if (y === 0) cell.scope = 'col';
        const how: Align = align[x] ?? null;
        if (how) cell.style.textAlign = how;
        line.append(cell);
      }
      return line;
    }));
    for (let y = 0; y < rows.length; y++) for (let x = 0; x < columns; x++) this.fill(y, x);
    if (kept) {
      const cell = this.cell(kept.row, kept.column);
      cell?.classList.add('ed-cell-on');
      cell?.replaceChildren(kept.editor.dom);
      if (focused) kept.editor.focus();
      this.place();
    }
    this.drawing = false;
  }

  cell(row: number, column: number): HTMLElement | null {
    return this.table.rows[row]?.cells[column] ?? null;
  }

  private text(row: number, column: number): string {
    return this.grid.rows[row]?.cells[column]?.text ?? '';
  }

  private fill(row: number, column: number): void {
    const text = this.text(row, column);
    const { active } = this;
    if (active && active.row === row && active.column === column) {
      const { editor } = active;
      const old = editor.state.doc.toString();
      // Spaces at the end are still being typed.
      if (old.trim() === text) return;
      let start = 0;
      while (start < Math.min(old.length, text.length) && old[start] === text[start]) start++;
      let end = 0;
      while (end < Math.min(old.length, text.length) - start && old.at(-1 - end) === text.at(-1 - end)) end++;
      editor.dispatch({ changes: { from: start, to: old.length - end, insert: text.slice(start, text.length - end) }, annotations: [fromPage.of(true), exact.of(true)] });
      return;
    }
    this.cell(row, column)?.replaceChildren(paint(read(text, definedIn(this.view.state)), this.view));
  }

  private press(event: MouseEvent): void {
    if (this.view.state.readOnly || !(event.target instanceof Element)) return;
    const cell = event.target.closest<HTMLTableCellElement>('td, th');
    const line = cell?.parentElement;
    if (!cell || !(line instanceof HTMLTableRowElement) || !this.table.contains(cell)) return;
    const { active } = this;
    if (active?.row === line.rowIndex && active.column === cell.cellIndex) return;
    event.preventDefault();
    this.enter(line.rowIndex, cell.cellIndex, { x: event.clientX, y: event.clientY });
  }

  enter(row: number, column: number, at: Parameters<typeof cellEditor>[0]['at']): void {
    if (this.view.state.readOnly) return;
    this.leave();
    const parent = this.cell(row, column);
    if (!parent) return;
    parent.replaceChildren();
    const talking = this.view.state.facet(talkingIn);
    const editor = cellEditor({
      parent,
      text: this.text(row, column),
      page: this.view,
      at,
      onText: (text) => this.write(text),
      onLeave: (to) => this.go(to),
      extra: talking ? offerQuote({
        now: talking.now,
        words: (state) => wordsIn(selected(state)),
        place: (at) => this.from + (this.grid.rows[row]?.cells[column]?.from ?? 0) + at,
      }) : [],
    });
    this.active = { row, column, editor };
    editing.set(this.view, editor);
    parent.classList.add('ed-cell-on');
    editor.focus();
    this.place();
  }

  leave(): void {
    const { active } = this;
    if (!active) return;
    this.active = null;
    if (editing.get(this.view) === active.editor) editing.delete(this.view);
    this.more.hidden = true;
    const cell = this.cell(active.row, active.column);
    cell?.classList.remove('ed-cell-on');
    active.editor.destroy();
    this.fill(active.row, active.column);
  }

  end(): void {
    const { active } = this;
    if (!active) return;
    this.active = null;
    if (editing.get(this.view) === active.editor) editing.delete(this.view);
    // Undo took the whole table away.
    if (active.editor.hasFocus) queueMicrotask(() => this.view.focus());
    active.editor.destroy();
  }

  /** The button for rows and columns sits over the column somebody is in. */
  private place(): void {
    const { active } = this;
    const cell = active ? this.cell(0, active.column) : null;
    this.more.hidden = !cell;
    if (cell) this.more.style.left = `${cell.getBoundingClientRect().left - this.dom.getBoundingClientRect().left + cell.offsetWidth / 2}px`;
  }

  private change(changes: Change[], event: string): void {
    const { from } = this;
    const all: ChangeSpec[] = changes.map((one) => ({ from: from + one.from, to: from + one.to, insert: one.insert }));
    this.view.dispatch({ changes: all, annotations: exact.of(true), userEvent: event });
  }

  private write(text: string): void {
    const { active } = this;
    if (active) this.change(setCell(this.grid, active.row, active.column, text.trim()), 'input.type');
    this.place();
  }

  private go(to: 'next' | 'before' | 'under' | 'over' | 'out'): void {
    const { active } = this;
    if (!active) return;
    const { row, column } = active;
    const { rows, columns } = this.grid;
    if (to === 'next') {
      if (column + 1 < columns) return this.enter(row, column + 1, 'start');
      if (row + 1 >= rows.length) this.addRow(row);
      return this.enter(row + 1, 0, 'start');
    }
    if (to === 'before') {
      if (column > 0) return this.enter(row, column - 1, 'end');
      return row > 0 ? this.enter(row - 1, columns - 1, 'end') : this.out(false);
    }
    if (to === 'under' && row + 1 < rows.length) return this.enter(row + 1, column, 'end');
    if (to === 'over') return row > 0 ? this.enter(row - 1, column, 'end') : this.out(false);
    this.out(true);
  }

  /** Back to the page, under or over the table. */
  private out(under: boolean): void {
    const { from } = this;
    const end = from + this.grid.source.length;
    this.leave();
    this.view.dispatch(besideBlock(this.view.state, under ? end : from, under));
    this.view.focus();
  }

  private addRow(after: number): void {
    this.change(addRow(this.grid, after), 'input.table');
  }

  private addColumn(at: number): void {
    this.change(addColumn(this.grid, at), 'input.table');
  }

  private menu(): void {
    const { active, grid } = this;
    if (!active) return;
    const { row, column } = active;
    const back = () => this.active?.editor.focus();
    const move = (to: Place) => this.enter(Math.max(0, Math.min(this.grid.rows.length - 1, to.row)), Math.max(0, Math.min(this.grid.columns - 1, to.column)), 'end');
    const doing = (changes: () => Change[], to: Place = active) => () => {
      this.leave();
      this.change(changes(), 'input.table');
      move(to);
    };
    const align = grid.align[column] ?? null;
    openMenu(this.more, 'Rows and columns', [
      { label: 'Add a row above', off: row === 0, run: doing(() => addRow(grid, row - 1)) },
      { label: 'Add a row below', run: doing(() => addRow(grid, row), { row: row + 1, column }) },
      { label: 'Move the row up', off: row < 2, run: doing(() => moveRow(grid, row, -1), { row: row - 1, column }) },
      { label: 'Move the row down', off: row === 0 || row + 1 >= grid.rows.length, run: doing(() => moveRow(grid, row, 1), { row: row + 1, column }) },
      { label: 'Delete the row', run: doing(() => removeRow(grid, row)) },
      { label: 'Add a column before', apart: true, run: doing(() => addColumn(grid, column)) },
      { label: 'Add a column after', run: doing(() => addColumn(grid, column + 1), { row, column: column + 1 }) },
      { label: 'Move the column left', off: column === 0, run: doing(() => moveColumn(grid, column, -1), { row, column: column - 1 }) },
      { label: 'Move the column right', off: column + 1 >= grid.columns, run: doing(() => moveColumn(grid, column, 1), { row, column: column + 1 }) },
      { label: align === 'right' ? 'Align to the left' : 'Align to the right', run: doing(() => setAlign(grid, column, align === 'right' ? null : 'right')) },
      { label: 'Delete the column', off: grid.columns < 2, run: doing(() => removeColumn(grid, column)) },
      { label: 'Delete the table', apart: true, run: () => this.remove() },
    ], back);
  }

  private remove(): void {
    const { from } = this;
    this.leave();
    const { doc } = this.view.state;
    const last = doc.lineAt(from + this.grid.source.length);
    this.view.dispatch({ changes: { from: doc.lineAt(from).from, to: last.to }, selection: { anchor: doc.lineAt(from).from }, annotations: exact.of(true), userEvent: 'delete.table' });
    this.view.focus();
  }

  /** Cells from a spreadsheet go into cells. */
  private paste(event: ClipboardEvent): void {
    const { active } = this;
    const text = event.clipboardData?.getData('text/plain') ?? '';
    if (!active || !text.includes('\t')) return;
    event.preventDefault();
    event.stopPropagation();
    const cells = text.replace(/\r?\n$/, '').split(/\r?\n/).map((line) => line.split('\t').map((cell) => cell.trim().replace(/\|/g, '\\|')));
    const { row, column } = active;
    this.leave();
    this.change(fill(this.grid, row, column, cells), 'input.paste');
    this.enter(row, column, 'end');
  }
}
