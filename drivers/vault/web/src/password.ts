// New passwords, made by the browser's own random numbers.

export interface Wish {
  length: number;
  digits: boolean;
  signs: boolean;
}
export const WISH: Wish = { length: 20, digits: true, signs: true };
export const SHORTEST = 8;
export const LONGEST = 128;

// Without the ones that look alike, for whoever has to type it from a screen.
const SMALL = 'abcdefghijkmnopqrstuvwxyz';
const LARGE = 'ABCDEFGHJKLMNPQRSTUVWXYZ';
const DIGITS = '23456789';
const SIGNS = '-_.!*+=?@#%';

/** A number below another one, each as likely as the next. */
function below(end: number): number {
  const fair = Math.floor(2 ** 32 / end) * end;
  for (;;) {
    const [number = 0] = crypto.getRandomValues(new Uint32Array(1));
    if (number < fair) return number % end;
  }
}

/** At least one of each sort that is wanted, because many sites ask for that. */
export function newPassword({ length, digits, signs }: Wish): string {
  const sorts = [SMALL, LARGE, ...(digits ? [DIGITS] : []), ...(signs ? [SIGNS] : [])];
  const all = sorts.join('');
  const long = Math.max(SHORTEST, Math.min(LONGEST, Math.round(length)));
  // Tried until it fits. Putting one of each in would make some places easier to
  // guess than others.
  for (;;) {
    const made = Array.from({ length: long }, () => all[below(all.length)]).join('');
    if (sorts.every((sort) => [...made].some((letter) => sort.includes(letter)))) return made;
  }
}
