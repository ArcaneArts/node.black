// What goes from the form for an address to the driver, and what comes back.

import type { NodeRecord, Problem } from '@node-black/client';
import type { Field, Values } from '@node-black/ui';

export const PARTS = ['imap', 'smtp'] as const;

/** What went wrong, by the field somebody can change. One that is not on the
 * screen cannot say it, so then it stands below all of them. */
export function wrongIn(e: unknown, fields: readonly Field[], values: Values): Record<string, string> {
  const wrong = e instanceof Error && 'wrong' in e ? (e as Problem).wrong : undefined;
  if (wrong?.error !== 'bad_input') return { '': e instanceof Error ? e.message : String(e) };
  const { field, why } = wrong;
  const seen = fields.some((one) => one.id === field && (one.when?.(values) ?? true));
  return { [seen ? field : '']: `${why.charAt(0).toUpperCase()}${why.slice(1)}` };
}

/** What `connect` takes. The form asks for more, such as which way somebody wants. */
const TAKES: ReadonlySet<string> = new Set(['address', 'password', 'name', 'user', ...PARTS.flatMap((one) => [`${one}_host`, `${one}_port`, `${one}_tls`])]);

/** What the driver gets: only what it knows, and of that what was filled in. */
export const givenOf = (values: Values): Values => Object.fromEntries(Object.entries(values).filter(([name, value]) => TAKES.has(name) && value !== '' && value !== null && value !== undefined));

/** What is known about an address that was connected before. */
export function startOf(account: NodeRecord | undefined): Values {
  const known = ['address', 'name', ...PARTS.flatMap((one) => [`${one}_host`, `${one}_port`, `${one}_tls`])];
  return Object.fromEntries(known.flatMap((id) => { const value = account?.fields[id]; return typeof value === 'string' || typeof value === 'number' ? [[id, value]] : []; }));
}
