// The places an app asks for, as they are for whoever opens it.

import type { Entry } from '@node-black/client';
import { type Place, whyNot } from '../kit/plan.ts';
import type { Use } from '../kit/read.ts';

export interface Found {
  use: Use;
  entry: Entry | undefined;
  /** Set if the app may use it, once the person agrees. */
  place: Place | undefined;
  /** Why it cannot be used. */
  not: string | undefined;
}

export function placeOf(use: Use, entry: Entry | undefined, known: { me: string; users: ReadonlySet<string>; top: string | undefined }): Found {
  const not = whyNot(entry, known);
  if (!entry || not) return { use, entry, place: undefined, not };
  return { use, entry, place: { ref: entry.ref, kind: entry.kind, may: use.may }, not: use.may === 'write' && entry.level === 'read' ? 'You can only read this, so the app can too' : undefined };
}
