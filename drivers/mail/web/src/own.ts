// Addresses on a domain that is kept here.

import type { Entry, NodeRecord } from '@node-black/client';

/** A domain that can have mail here. */
export interface Domain {
  ref: string;
  /** Such as `example.org`, whatever its node is called. */
  name: string;
}

export function domainOf(node: Pick<Entry, 'ref' | 'name'>, said: unknown): Domain {
  const name = (said as { name?: unknown } | undefined)?.name;
  return { ref: node.ref, name: typeof name === 'string' ? name : node.name };
}

/** What stands in front of the @. People also type all of it. */
export const frontOf = (typed: string, domain: string): string => {
  const plain = typed.trim().toLowerCase();
  const end = `@${domain}`;
  return plain.endsWith(end) ? plain.slice(0, -end.length) : plain;
};

/** Whether a sender address belongs to a domain that is kept here, which then says
 * where it leads. */
export const isOurs = (identity: NodeRecord): boolean => identity.fields.own === true;
