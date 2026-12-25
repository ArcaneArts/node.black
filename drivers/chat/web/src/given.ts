// What somebody shared from another app of their phone, on its way into a
// message.

export interface Given {
  text: string;
  files: readonly File[];
}

let given: Given | undefined;
const chosen = new Map<string, Given>();

/** Keeps it until the app opens at `?new`. */
export const give = (it: Given): void => { given = it; };
export function taken(): Given | undefined {
  const it = given;
  given = undefined;
  return it;
}
/** They said where it goes. The bar for writing there takes it. */
export const giveTo = (ref: string, it: Given): void => { chosen.set(ref, it); };
export function takenFor(ref: string): Given | undefined {
  const it = chosen.get(ref);
  chosen.delete(ref);
  return it;
}
