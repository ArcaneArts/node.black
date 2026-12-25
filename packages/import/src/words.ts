// How an import is told.

import type { Import, ImportPart } from '@node-black/client';

export const capital = (text: string): string => text.slice(0, 1).toUpperCase() + text.slice(1);
export const number = (count: number): string => count.toLocaleString('en');

/** `3 channels, 4,310 messages and 38 people` */
export function listed(all: readonly { what: string; count: number }[]): string {
  const said = all.map(({ what, count }) => `${number(count)} ${what}`);
  const last = said.pop();
  return said.length > 0 ? `${said.join(', ')} and ${last}` : (last ?? '');
}

/** What comes along, by what is ticked. */
export function chosen(parts: readonly ImportPart[], without: ReadonlySet<string>, closed: boolean): ImportPart[] {
  return parts.filter((part) => !without.has(part.id) && (closed || !part.closed));
}

/** How far it is. It only says of what if there is one kind of thing to count,
 * and not cards and their comments together. */
export function howFar({ done, total, parts }: Pick<Import, 'done' | 'total' | 'parts'>): string {
  const all = new Set(parts.filter((part) => part.on).flatMap((part) => part.holds.filter((one) => one.count > 1).map((one) => one.what)));
  const [what] = all;
  return `${number(done)} of ${number(total)}${all.size === 1 ? ` ${what}` : ''}`;
}
