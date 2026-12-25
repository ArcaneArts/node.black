// The colors that programs print in, as ours.

/** How a few letters look. The numbers are what programs use for colors. */
export interface Look {
  color?: string | undefined;
  strong?: boolean | undefined;
  faint?: boolean | undefined;
}
export interface Bit extends Look {
  text: string;
}

/** In the order that programs number them. Black and white are the color of the
 * text, because nobody knows on which ground they were meant to stand. */
const COLORS = [undefined, 'red', 'green', 'yellow', 'blue', 'purple', 'teal', undefined] as const;
function turned(look: Look, codes: string): Look {
  const all = codes === '' ? [0] : codes.split(/[;:]/).map(Number);
  let now = { ...look };
  for (let i = 0; i < all.length; i += 1) {
    const code = all[i] ?? 0;
    if (code === 0) now = {};
    else if (code === 1) now.strong = true;
    else if (code === 2) now.faint = true;
    else if (code === 22) now = { ...now, strong: undefined, faint: undefined };
    else if (code >= 30 && code <= 37) now.color = COLORS[code - 30];
    else if (code >= 90 && code <= 97) now.color = COLORS[code - 90];
    else if (code === 39) now.color = undefined;
    // One of 256, or a color by its parts. They were chosen for another ground.
    else if (code === 38 || code === 48) i += all[i + 1] === 5 ? 2 : all[i + 1] === 2 ? 4 : 0;
  }
  return now;
}

/** Takes a text apart at its colors, and says which one is on at the end. */
export function inColors(text: string, from: Look = {}): { bits: readonly Bit[]; look: Look } {
  const bits: Bit[] = [];
  let look = from;
  let at = 0;
  for (const found of text.matchAll(/\u001b\[([\d;:]*)m/g)) {
    if (found.index > at) bits.push({ ...look, text: text.slice(at, found.index) });
    look = turned(look, found[1] ?? '');
    at = found.index + found[0].length;
  }
  if (at < text.length) bits.push({ ...look, text: text.slice(at) });
  return { bits, look };
}
