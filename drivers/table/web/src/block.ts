// A block of cells on the clipboard, the way Excel, Numbers and Google Sheets
// write and read it: tabs between cells, and quotes where a cell has a line in it.

/** One cell of a block for the clipboard. Excel reads quotes around a text with
 * a line or a tab in it. */
const quote = (text: string): string => (/[\t\n\r"]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text);
export const sayBlock = (rows: readonly (readonly string[])[]): string => rows.map((row) => row.map(quote).join('\t')).join('\n');

/** Reads such a block again, also with lines and tabs inside quotes. */
export function readBlock(text: string, mark = '\t'): string[][] {
  const rows: string[][] = [];
  let [row, cell, quoted, at]: [string[], string, boolean, number] = [[], '', false, 0];
  const clean = text.replace(/\r\n?/g, '\n').replace(/\n$/, '');
  while (at < clean.length) {
    const sign = clean[at];
    if (quoted) {
      if (sign === '"' && clean[at + 1] === '"') { cell += '"'; at += 1; }
      else if (sign === '"') quoted = false;
      else cell += sign;
    } else if (sign === '"' && cell === '') quoted = true;
    else if (sign === mark) { row.push(cell); cell = ''; }
    else if (sign === '\n') { rows.push([...row, cell]); [row, cell] = [[], '']; }
    else cell += sign;
    at += 1;
  }
  return [...rows, [...row, cell]];
}
