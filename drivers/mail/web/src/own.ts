// Addresses on a domain that is kept here.

import type { Entry, NodeRecord } from '@node-black/client';

/** A domain that can have mail here. */
export interface Domain {
  ref: string;
  /** Such as `example.org`, whatever its node is called. */
  name: string;
  /** It has mail here already. */
  on: boolean;
}

/** What a domain said about itself, or nothing if it cannot have addresses here. */
export function domainOf(node: Pick<Entry, 'ref' | 'name'>, said: unknown): Domain | undefined {
  const { name, on, elsewhere } = (said ?? {}) as { name?: unknown; on?: unknown; elsewhere?: unknown };
  return elsewhere === true ? undefined : { ref: node.ref, name: typeof name === 'string' ? name : node.name, on: on === true };
}

/** Those that have mail first, because a new address is most likely there. */
export const inTurn = (all: readonly (Domain | undefined)[]): Domain[] => all.filter((one) => one !== undefined).sort((a, b) => Number(b.on) - Number(a.on) || a.name.localeCompare(b.name));

/** What stands in front of the @. People also type all of it. */
export const frontOf = (typed: string, domain: string): string => {
  const plain = typed.trim().toLowerCase();
  const end = `@${domain}`;
  return plain.endsWith(end) ? plain.slice(0, -end.length) : plain;
};

/** Whether a sender address belongs to a domain that is kept here, which then says
 * where it leads. */
export const isOurs = (identity: NodeRecord): boolean => identity.fields.own === true;
