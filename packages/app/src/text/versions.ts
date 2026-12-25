// The history of a file as versions somebody would tell apart.

import type { Happened } from '@node-black/client';
import type { Version } from '@node-black/ui';

export interface FileVersion extends Version {
  rev: number;
}

/** Text is saved while somebody types, so one sitting makes many versions.
 * Those less than this apart, by the same person, are one. */
const SITTING = 10 * 60_000;

/** Oldest first, from what `history` gives, which is newest first. */
export function versionsOf(happened: readonly Happened[], said: (one: Happened) => string): FileVersion[] {
  const out: FileVersion[] = [];
  let before: Happened | undefined;
  for (const one of happened.toReversed()) {
    if (one.rev === null || (one.what !== 'made' && one.what !== 'contents')) continue;
    const next: FileVersion = { id: String(one.rev), rev: one.rev, who: one.who.user?.id ?? '', at: one.at, did: said(one), much: one.what === 'made' ? 1 : 0.4 };
    const same = before && before.what === 'contents' && one.what === 'contents' && before.who.user?.id === one.who.user?.id && before.who.through?.id === one.who.through?.id && one.at - before.at < SITTING;
    if (same) out[out.length - 1] = { ...next, much: Math.min(1, (out.at(-1)?.much ?? 0) + 0.1) };
    else out.push(next);
    before = one;
  }
  return out;
}

/** Which version a revision belongs to: the newest that is not newer. */
export const versionAt = (versions: readonly FileVersion[], rev: number): number => Math.max(0, versions.findLastIndex((one) => one.rev <= rev));
