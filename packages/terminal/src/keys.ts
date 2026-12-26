// The keys that a phone does not have, and what a terminal gets for them.

export type Held = 'no' | 'once' | 'on';
/** Control and Alt, held for the next key or until pressed again. */
export interface Holding {
  ctrl: Held;
  alt: Held;
}
export const NOTHING_HELD: Holding = { ctrl: 'no', alt: 'no' };

/** Pressed once it counts for one key, and pressed again until the next time. */
export const pressed = (held: Held): Held => (held === 'no' ? 'once' : held === 'once' ? 'on' : 'no');
/** What is still held after a key. */
export const after = (it: Holding): Holding => ({ ctrl: it.ctrl === 'once' ? 'no' : it.ctrl, alt: it.alt === 'once' ? 'no' : it.alt });

/** What is typed, with what is held. Only one key can be held together with others:
 * a word that a keyboard suggests comes in one piece and stays as it is. */
export function typed(text: string, { ctrl, alt }: Holding): string {
  if ([...text].length !== 1) return text;
  let out = text;
  if (ctrl !== 'no') {
    const code = text.toUpperCase().charCodeAt(0);
    // From @ to _, and what people press for the ones that are hard to reach.
    if (code >= 0x40 && code <= 0x5f) out = String.fromCharCode(code & 0x1f);
    else if (text === ' ' || text === '2') out = '\u0000';
    else if (text === '/' || text === '-') out = '\u001f';
    else if (text === '?') out = '\u007f';
  }
  return alt === 'no' ? out : `\u001b${out}`;
}

export type Special = 'Escape' | 'Tab' | 'Up' | 'Down' | 'Left' | 'Right' | 'Home' | 'End' | 'PageUp' | 'PageDown' | 'Delete';
const LETTER: Partial<Record<Special, string>> = { Up: 'A', Down: 'B', Right: 'C', Left: 'D', Home: 'H', End: 'F' };
const NUMBER: Partial<Record<Special, number>> = { Delete: 3, PageUp: 5, PageDown: 6 };

/** What a special key sends. `application` is a state that programs which fill the
 * screen switch on. */
export function special(key: Special, { ctrl, alt }: Holding, application: boolean): string {
  if (key === 'Escape') return '\u001b';
  if (key === 'Tab') return alt === 'no' ? '\t' : '\u001b[Z';
  const held = 1 + (alt === 'no' ? 0 : 2) + (ctrl === 'no' ? 0 : 4);
  const letter = LETTER[key];
  if (letter) return held > 1 ? `\u001b[1;${held}${letter}` : `\u001b${application ? 'O' : '['}${letter}`;
  return held > 1 ? `\u001b[${NUMBER[key]};${held}~` : `\u001b[${NUMBER[key]}~`;
}
