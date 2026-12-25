// What may go from the clipboard into a terminal. A page can put anything into the
// clipboard of whoever copies from it, also what nobody sees: a sequence that ends
// the paste, and a command with a new line after it, which would run by itself.

/** A text without anything that a terminal would obey. New lines and tabs stay. */
export const plain = (text: string): string => text.replace(/\r\n?/g, '\n').replace(/[\u0000-\u0008\u000b-\u001f\u007f-\u009f]/g, '');

export interface Paste {
  /** What to send, once it is decided. */
  bytes: string;
  /** Each of its lines would run at once. Somebody has to say yes to that. */
  runs: boolean;
}

/** What becomes of a paste. `marked` is whether the program asked to be told where a
 * paste begins and ends, as most shells do. Then nothing in it runs before somebody
 * presses Enter. */
export function pasteOf(text: string, marked: boolean): Paste {
  const fine = plain(text);
  if (marked) return { bytes: `\u001b[200~${fine.replace(/\n/g, '\r')}\u001b[201~`, runs: false };
  // The new line at the end would run the last one, and nobody sees that it is there.
  const lines = fine.replace(/\n+$/, '');
  return { bytes: lines.replace(/\n/g, '\r'), runs: lines.includes('\n') };
}
