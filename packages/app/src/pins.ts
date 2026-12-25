// Which places are pinned, in which order, and which count as recent. Without a
// screen, so it can be tested alone.

/** The ID in a ref, also in one that leads to something in a node. */
const idOf = (ref: string) => ref.replace(/^node:/, '').split(/[/#]/)[0] ?? '';

/** Each is a choice of its own, so two devices that were both offline can each pin
 * something. The number says where it stands. */
const PINS = 'pins/';
export const pinOf = (ref: string) => `${PINS}${idOf(ref)}`;

export interface Pinned {
  ref: string;
  at: number;
}
/** In their order, from what is kept. */
export function pinnedIn(values: Readonly<Record<string, unknown>>): Pinned[] {
  const all = Object.entries(values).flatMap(([name, at]) => (name.startsWith(PINS) && typeof at === 'number' ? [{ ref: `node:${name.slice(PINS.length)}`, at }] : []));
  // Two devices may have given out the same number.
  return all.sort((a, b) => a.at - b.at || (a.ref < b.ref ? -1 : 1));
}

/** What to change so that one of them stands somewhere else. Usually that is only
 * its own number, between those of its new neighbors. */
export function movedTo(all: readonly Pinned[], ref: string, to: number): Record<string, number> {
  const rest = all.filter((one) => one.ref !== ref);
  const [before, after] = [rest[to - 1]?.at, rest[to]?.at];
  const at = before === undefined ? (after ?? 1) - 1 : after === undefined ? before + 1 : (before + after) / 2;
  // There is no number left between the two.
  if (at === before || at === after) return Object.fromEntries([...rest.slice(0, to), { ref }, ...rest.slice(to)].map((one, i) => [pinOf(one.ref), i + 1]));
  return { [pinOf(ref)]: at };
}

/** What each is called beside the others. Many folders have a channel called `chat`, so
 * where two have the same name, both say which folder they are in: `launch / chat`. */
export function toldApart(all: readonly { ref: string; name: string; above: readonly { name: string }[] }[]): Map<string, string> {
  const refs = new Map<string, Set<string>>();
  for (const { ref, name } of all) refs.set(name, (refs.get(name) ?? new Set()).add(ref));
  return new Map(all.map(({ ref, name, above }) => {
    const folder = above.at(-1)?.name;
    return [ref, folder !== undefined && (refs.get(name)?.size ?? 0) > 1 ? `${folder} / ${name}` : name];
  }));
}

/** Where somebody was, the latest first. A folder that only led to something in it
 * is left out, or every way down would fill the list with itself. */
export function placesOf<T extends { ref: string; kind: string; above: readonly { ref: string }[] }>(lately: readonly T[], without: (one: T) => boolean): T[] {
  const inside = new Set<string>();
  return lately.filter((one) => {
    const led = one.kind === 'folder' && inside.has(one.ref);
    for (const up of one.above) inside.add(up.ref);
    return !led && !without(one);
  });
}
