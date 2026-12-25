// The places an app asks for, as they are for whoever opens it.

import type { Entry } from '@node-black/client';
import type { Place } from '../kit/plan.ts';
import type { Use } from '../kit/read.ts';

export interface Found {
  use: Use;
  entry: Entry | undefined;
  /** Set if the app may use it, once the person agrees. */
  place: Place | undefined;
  /** Why it cannot be used. */
  not: string | undefined;
}

/** Kinds that hold what is nobody else's business, whatever a person says to
 * the question: accounts, letters and private conversations. And other apps,
 * because an app that can change those would get what was agreed to for them. */
const NEVER: Readonly<Record<string, string>> = {
  user: "An app cannot use somebody's own folder",
  inbox: 'An app cannot use mail',
  direct: 'An app cannot use private messages',
  applet: 'An app cannot use another app',
};

export function placeOf(use: Use, entry: Entry | undefined, { me, users, top }: { me: string; users: ReadonlySet<string>; top: string | undefined }): Found {
  const no = (not: string): Found => ({ use, entry, place: undefined, not });
  if (!entry || entry.level === null || entry.trashed) return no('Not here, or closed to you');
  if (Object.hasOwn(NEVER, entry.kind)) return no(NEVER[entry.kind] as string);
  if (entry.ref === top || entry.name === 'users' && entry.above.length === 1) return no('An app cannot use everything at once');
  // The ID of somebody's own folder is their ID.
  if (entry.above.some((one) => one.ref !== `node:${me}` && users.has(one.ref.replace(/^node:/, '')))) return no("An app cannot use somebody else's folder");
  return { use, entry, place: { ref: entry.ref, kind: entry.kind, may: use.may }, not: use.may === 'write' && entry.level === 'read' ? 'You can only read this, so the app can too' : undefined };
}
