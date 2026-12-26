// What a key of this keyboard is on that computer.

export interface Pressed { key: string; code: string; altKey: boolean; metaKey: boolean; ctrlKey: boolean }

/** The key that somebody means. On a Mac, Command does what Control does elsewhere,
 * and nobody should have to think about which of the two they look at. */
export function keyFor({ key, code, altKey }: Pressed, hereIsMac: boolean, system: string): string | undefined {
  const thereIsMac = system === 'macos';
  if (hereIsMac && !thereIsMac && key === 'Meta') return 'Control';
  if (!hereIsMac && thereIsMac && key === 'Control') return 'Meta';
  if (key === 'Dead' || key === 'Unidentified' || key === 'Process' || key === 'Fn') return undefined;
  // With Option held, a Mac gives another sign. The key itself is meant.
  if (hereIsMac && altKey && key.length === 1) {
    const letter = /^Key([A-Z])$/.exec(code)?.[1] ?? /^Digit([0-9])$/.exec(code)?.[1];
    if (letter) return letter.toLowerCase();
  }
  return key;
}

/** A sign that takes one more key to make, such as @ on a German keyboard: AltGr, or
 * Option on a Mac. It is typed as what it is. With that key held it would be a command. */
export function made({ key, altKey, metaKey, ctrlKey }: Pressed, altGraph: boolean, hereIsMac: boolean): string | undefined {
  if ([...key].length !== 1) return undefined;
  if (!hereIsMac) return altGraph ? key : undefined;
  // Option and a letter is a command more often than the å it gives. These are not.
  return altKey && !metaKey && !ctrlKey && /^[!-/:-@[-`{-~]$/.test(key) ? key : undefined;
}

/** Whether this is what somebody presses to paste. The browser gives the text only
 * in answer to it. */
export const pastes = ({ key, metaKey, ctrlKey, altKey }: Pressed, hereIsMac: boolean): boolean =>
  key.toLowerCase() === 'v' && !altKey && (hereIsMac ? metaKey : ctrlKey);

/** What a wheel or two fingers moved, in the steps that a wheel has. What is left
 * counts for the next time. */
export function steps(left: { x: number; y: number }, moved: { x: number; y: number; mode: number }): { x: number; y: number; left: { x: number; y: number } } {
  const step = moved.mode === 0 ? 60 : moved.mode === 1 ? 2 : 0.3;
  const [x, y] = [left.x + moved.x / step, left.y + moved.y / step];
  const [whole, high] = [Math.trunc(x), Math.trunc(y)];
  return { x: whole, y: high, left: { x: x - whole, y: y - high } };
}
