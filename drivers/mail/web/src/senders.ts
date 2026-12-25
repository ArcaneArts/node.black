// Who a letter can be from, for somebody who has more than one inbox.

import type { Entry, NodeRecord } from '@node-black/client';

/** An address somebody can write from, and the inbox it belongs to. */
export interface Sender {
  id: string;
  inbox: Entry;
  address: string;
  name: string;
  /** What goes below a letter from there: their own, or else the one of the
   * address. The driver does the same. */
  signature: string;
}

/** Whether an inbox is in somebody's own folder. `home` is that folder. */
export const isOwn = (inbox: Pick<Entry, 'above'>, home: string): boolean => inbox.above.some((one) => one.ref === home);

/** The inbox for a new letter: their own, so that nobody writes in the name of a
 * shared one without meaning to. */
export const writesFrom = <T extends Pick<Entry, 'above' | 'level'>>(inboxes: readonly T[], home: string): T | undefined => {
  const can = inboxes.filter((one) => one.level === 'write' || one.level === 'admin');
  return can.find((one) => isOwn(one, home)) ?? can[0];
};

const text = (value: unknown): string => (typeof value === 'string' ? value : '');

/** Every address of an inbox, the one it uses by itself first. */
export function sendersOf(inbox: Entry, identities: readonly NodeRecord[], choices: NodeRecord | undefined): Sender[] {
  if (inbox.level !== 'write' && inbox.level !== 'admin') return [];
  const all = [...identities].sort((a, b) => Number(b.fields.first === true) - Number(a.fields.first === true));
  return all.map(({ fields }) => {
    const [address, name] = [text(fields.address), text(fields.name)];
    return { id: `${inbox.ref} ${address}`, inbox, address, name: name ? `${name} <${address}>` : address, signature: text(choices?.fields.signature) || text(fields.signature) };
  });
}

/** The same text with another signature. One that somebody changed stays. */
export const signedBy = (written: string, was: string, now: string): string => {
  const [old, next] = [was && `\n\n${was}`, now && `\n\n${now}`];
  return written.endsWith(old) ? written.slice(0, written.length - old.length) + next : written;
};
