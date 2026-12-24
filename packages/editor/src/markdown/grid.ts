// A table as the lines it is written on. Changing one cell changes that cell,
// and the spaces beside it if the columns were lined up by hand.

export type Align = 'left' | 'center' | 'right' | null;

export interface Cell {
  /** Its words, as places in the table's text. */
  from: number;
  to: number;
  /** With the spaces around them. */
  outerFrom: number;
  outerTo: number;
  text: string;
}

export interface Row {
  from: number;
  to: number;
  /** What comes before the table on this line, such as "> ". */
  lead: string;
  cells: Cell[];
}

export interface Grid {
  source: string;
  /** The first is the header. */
  rows: Row[];
  /** The line of dashes. */
  rule: Row;
  align: Align[];
  columns: number;
}

export interface Change {
  from: number;
  to: number;
  insert: string;
}

function rowOf(source: string, from: number, to: number, lead: string): Row {
  const cells: Cell[] = [];
  let at = from + lead.length;
  const text = source.slice(0, to);
  const start = at + (/^\s*\|/.exec(text.slice(at))?.[0].length ?? 0);
  at = start;
  let begin = start;
  const push = (end: number) => {
    const raw = text.slice(begin, end);
    const words = raw.trim();
    const pad = raw.length - raw.trimStart().length;
    const left = words ? begin + pad : begin + Math.min(1, raw.length);
    cells.push({ from: left, to: left + words.length, outerFrom: begin, outerTo: end, text: words });
  };
  for (; at < to; at++) {
    const char = text[at];
    if (char === '\\') at += 1;
    else if (char === '|') {
      push(at);
      begin = at + 1;
    }
  }
  if (text.slice(begin, to).trim() || cells.length === 0) push(to);
  return { from, to, lead, cells };
}

export function gridOf(source: string): Grid | null {
  const lines: Row[] = [];
  let at = 0;
  const texts = source.split('\n');
  texts.forEach((line, i) => {
    // The first line begins where the table does, the others with their lead.
    const lead = i === 0 ? '' : (/^[\s>]*/.exec(line)?.[0] ?? '');
    lines.push(rowOf(source, at, at + line.length, lead));
    at += line.length + 1;
  });
  const [head, rule, ...body] = lines;
  if (!head || !rule) return null;
  const align = rule.cells.map(({ text }): Align => (/^:-*:$/.test(text) ? 'center' : text.endsWith(':') ? 'right' : text.startsWith(':') ? 'left' : null));
  return { source, rows: [head, ...body], rule, align, columns: head.cells.length };
}

/** New words in a cell. */
export function setCell(grid: Grid, row: number, column: number, text: string): Change[] {
  const line = grid.rows[row];
  if (!line) return [];
  const cell = line.cells[column];
  if (!cell) {
    // The line ends before this column, so it grows until it gets there.
    const closed = /\|\s*$/.test(grid.source.slice(line.from + line.lead.length, line.to));
    const missing = column - line.cells.length;
    return [{ from: line.to, to: line.to, insert: `${closed ? '' : ' |'}${'   |'.repeat(missing)} ${text} |` }];
  }
  const width = cell.outerTo - cell.outerFrom;
  const ruled = grid.rule.cells[column];
  const lined = ruled !== undefined && ruled.outerTo - ruled.outerFrom === width && width > cell.text.length;
  const before = cell.text ? cell.from - cell.outerFrom : Math.min(1, width);
  if (!lined) {
    const pad = cell.text || width > 1 ? '' : ' ';
    return cell.text ? [{ from: cell.from, to: cell.to, insert: text }] : [{ from: cell.outerFrom, to: cell.outerTo, insert: text ? ` ${text} ` : `${pad} ` }];
  }
  const spare = Math.max(0, width - text.length);
  const left = grid.align[column] === 'right' ? Math.max(1, spare - Math.max(1, cell.outerTo - cell.to)) : Math.max(1, Math.min(before, Math.max(1, spare - 1)));
  const right = Math.max(1, spare - left);
  return [{ from: cell.outerFrom, to: cell.outerTo, insert: `${' '.repeat(left)}${text}${' '.repeat(right)}` }];
}

const widths = (grid: Grid) => Array.from({ length: grid.columns }, (_, i) => {
  const cell = grid.rule.cells[i];
  return cell ? Math.max(3, cell.outerTo - cell.outerFrom - 2) : 3;
});

/** An empty row after this one. */
export function addRow(grid: Grid, after: number): Change[] {
  const line = after <= 0 ? grid.rule : grid.rows[after];
  if (!line) return [];
  const lead = grid.rule.lead;
  return [{ from: line.to, to: line.to, insert: `\n${lead}|${widths(grid).map((width) => `${' '.repeat(width + 2)}|`).join('')}` }];
}

/** The header cannot go. Its words become those of the row under it. */
export function removeRow(grid: Grid, row: number): Change[] {
  const line = grid.rows[row];
  if (!line) return [];
  if (row > 0) return [{ from: line.from - 1, to: line.to, insert: '' }];
  const next = grid.rows[1];
  if (!next) return grid.rows[0]?.cells.flatMap((_, i) => setCell(grid, 0, i, '')) ?? [];
  return [{ from: line.from, to: line.to, insert: grid.source.slice(next.from + next.lead.length, next.to) }, { from: next.from - 1, to: next.to, insert: '' }];
}

export function moveRow(grid: Grid, row: number, by: 1 | -1): Change[] {
  const a = grid.rows[row];
  const b = grid.rows[row + by];
  if (!a || !b) return [];
  const text = (line: Row) => grid.source.slice(line.from + line.lead.length, line.to);
  return [{ from: a.from + a.lead.length, to: a.to, insert: text(b) }, { from: b.from + b.lead.length, to: b.to, insert: text(a) }];
}

const lines = (grid: Grid) => [...grid.rows, grid.rule];

/** An empty column before this one, or after the last. */
export function addColumn(grid: Grid, column: number): Change[] {
  return lines(grid).map((line) => {
    const words = line === grid.rule ? ' --- ' : '     ';
    const cell = line.cells[column];
    if (cell) return { from: cell.outerFrom, to: cell.outerFrom, insert: `${words}|` };
    const missing = column - line.cells.length;
    const closed = /\|\s*$/.test(grid.source.slice(line.from + line.lead.length, line.to));
    return { from: line.to, to: line.to, insert: `${closed ? '' : ' |'}${'     |'.repeat(missing)}${words}|` };
  });
}

export function removeColumn(grid: Grid, column: number): Change[] {
  return lines(grid).flatMap((line) => {
    const cell = line.cells[column];
    if (!cell) return [];
    const next = grid.source[cell.outerTo] === '|';
    if (next) return [{ from: cell.outerFrom, to: cell.outerTo + 1, insert: '' }];
    return [{ from: Math.max(line.from, cell.outerFrom - 1), to: cell.outerTo, insert: '' }];
  });
}

export function moveColumn(grid: Grid, column: number, by: 1 | -1): Change[] {
  return lines(grid).flatMap((line) => {
    const a = line.cells[column];
    const b = line.cells[column + by];
    if (!a || !b) return [];
    const text = (cell: Cell) => grid.source.slice(cell.outerFrom, cell.outerTo);
    return [{ from: a.outerFrom, to: a.outerTo, insert: text(b) }, { from: b.outerFrom, to: b.outerTo, insert: text(a) }];
  });
}

export function setAlign(grid: Grid, column: number, align: Align): Change[] {
  const cell = grid.rule.cells[column];
  if (!cell) return [];
  const width = Math.max(3, cell.text.length);
  const left = align === 'left' || align === 'center' ? ':' : '';
  const right = align === 'right' || align === 'center' ? ':' : '';
  return [{ from: cell.from, to: cell.to, insert: `${left}${'-'.repeat(Math.max(1, width - left.length - right.length))}${right}` }];
}

/** A pasted block of cells, such as from a spreadsheet, put down here. */
export function fill(grid: Grid, row: number, column: number, cells: readonly (readonly string[])[]): Change[] {
  // Written again as a whole, because it may need more rows and columns.
  const wide = Math.max(grid.columns, column + Math.max(...cells.map((line) => line.length)));
  const high = Math.max(grid.rows.length, row + cells.length);
  const all = Array.from({ length: high }, (_, y) => Array.from({ length: wide }, (_unused, x) => cells[y - row]?.[x - column] ?? grid.rows[y]?.cells[x]?.text ?? ''));
  return [{ from: 0, to: grid.source.length, insert: written(all, grid.align, grid.rule.lead) }];
}

/** Rows as a new table, its columns lined up. */
export function written(rows: readonly (readonly string[])[], align: readonly Align[] = [], lead = ''): string {
  const columns = Math.max(1, ...rows.map((row) => row.length));
  const size = Array.from({ length: columns }, (_, i) => Math.min(40, Math.max(3, ...rows.map((row) => row[i]?.length ?? 0))));
  const line = (row: readonly string[]) => `| ${size.map((width, i) => (align[i] === 'right' ? (row[i] ?? '').padStart(width) : (row[i] ?? '').padEnd(width))).join(' | ')} |`;
  const rule = `| ${size.map((width, i) => {
    const how = align[i];
    const left = how === 'left' || how === 'center' ? ':' : '';
    const right = how === 'right' || how === 'center' ? ':' : '';
    return `${left}${'-'.repeat(width - left.length - right.length)}${right}`;
  }).join(' | ')} |`;
  const [head = [], ...body] = rows;
  return [line(head), rule, ...body.map(line)].join(`\n${lead}`);
}
