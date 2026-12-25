// What is selected in a grid: one cell, and perhaps a block around it. Lines
// that are no rows, such as the head of a group, are stepped over.

export interface Cell {
  /** The number of the line. */
  line: number;
  /** The number of the column. */
  column: number;
}
export interface Selection {
  /** Where it began. This cell is the one that is edited. */
  from: Cell;
  /** The other corner. */
  to: Cell;
}
export interface Room {
  lines: number;
  columns: number;
  /** Whether there are cells in a line. */
  cells: (line: number) => boolean;
  /** How many lines fit on the screen. */
  page: number;
}
export type Step = 'up' | 'down' | 'left' | 'right' | 'home' | 'end' | 'top' | 'bottom' | 'page_up' | 'page_down';

export const one = (line: number, column: number): Selection => ({ from: { line, column }, to: { line, column } });
export const isOne = ({ from, to }: Selection): boolean => from.line === to.line && from.column === to.column;

/** The corners, sorted. */
export function block({ from, to }: Selection): { top: number; bottom: number; left: number; right: number } {
  return { top: Math.min(from.line, to.line), bottom: Math.max(from.line, to.line), left: Math.min(from.column, to.column), right: Math.max(from.column, to.column) };
}

/** The nearest line with cells, looking this way and then the other. */
export function near(line: number, way: 1 | -1, { lines, cells }: Room): number | undefined {
  for (let at = line; at >= 0 && at < lines; at += way) if (cells(at)) return at;
  for (let at = line - way; at >= 0 && at < lines; at -= way) if (cells(at)) return at;
  return undefined;
}

function go({ line, column }: Cell, step: Step, room: Room): Cell {
  const last = room.columns - 1;
  const to = (target: number, way: 1 | -1): Cell => ({ line: near(Math.max(0, Math.min(room.lines - 1, target)), way, room) ?? line, column });
  switch (step) {
    case 'left': return { line, column: Math.max(0, column - 1) };
    case 'right': return { line, column: Math.min(last, column + 1) };
    case 'home': return { line, column: 0 };
    case 'end': return { line, column: last };
    // From the first row up there is nowhere to go, and it must not jump back.
    case 'up': { const next = to(line - 1, -1); return next.line < line ? next : { line, column }; }
    case 'down': { const next = to(line + 1, 1); return next.line > line ? next : { line, column }; }
    case 'top': return to(0, 1);
    case 'bottom': return to(room.lines - 1, -1);
    case 'page_up': return to(line - room.page, 1);
    case 'page_down': return to(line + room.page, -1);
  }
}

/** Where the arrow keys lead. With Shift the block grows from where it began. */
export function move(now: Selection, step: Step, grow: boolean, room: Room): Selection {
  if (grow) return { from: now.from, to: go(now.to, step, room) };
  const next = go(now.from, step, room);
  return { from: next, to: next };
}

/** Enter and Tab go through the cells of a block, one after the other, and stay
 * in it. In a single cell they go on to the next one. */
export function walk(now: Selection, key: 'enter' | 'tab', back: boolean, room: Room): Selection {
  if (isOne(now)) return move(now, key === 'enter' ? (back ? 'up' : 'down') : back ? 'left' : 'right', false, room);
  const { top, bottom, left, right } = block(now);
  const lines: number[] = [];
  for (let line = top; line <= bottom; line += 1) if (room.cells(line)) lines.push(line);
  const width = right - left + 1;
  const row = Math.max(0, lines.indexOf(now.from.line));
  const total = lines.length * width;
  const index = key === 'enter' ? (now.from.column - left) * lines.length + row : row * width + now.from.column - left;
  const next = (index + (back ? total - 1 : 1)) % total;
  const cell = key === 'enter'
    ? { line: lines[next % lines.length] ?? top, column: left + Math.floor(next / lines.length) }
    : { line: lines[Math.floor(next / width)] ?? top, column: left + (next % width) };
  // The block stays, and only the cell in it moves on.
  return { from: cell, to: { line: cell.line === top ? bottom : cell.line === bottom ? top : now.to.line, column: cell.column === left ? right : cell.column === right ? left : now.to.column } };
}
