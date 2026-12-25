// Every version of something, the one that is shown, and its place in the
// address.

import { type Entry, useClient, useDo, useList } from '@node-black/client';
import { say, useWords } from '@node-black/ui';
import { useEffect, useMemo, useState } from 'react';
import { useSaid } from '../node-screen.tsx';
import { replace, useRoute, withQuery } from '../route.ts';
import { type FileVersion, versionAt, versionsOf } from './versions.ts';

const NONE: readonly FileVersion[] = [];

export interface Versions {
  versions: readonly FileVersion[];
  /** The one that is shown. */
  index: number;
  /** That one, if it is not the newest. */
  past: FileVersion | undefined;
  /** The one before it, to show what it changed. */
  before: FileVersion | undefined;
  loading: boolean;
  show: (index: number) => void;
  /** Makes the one that is shown the newest again. */
  bringBack: () => void;
}

export function useVersions(node: Entry): Versions {
  const client = useClient();
  const act = useDo();
  const said = useSaid();
  const { moment } = useWords();
  const { query } = useRoute();
  /** Something a driver lists has no versions of its own here. */
  const stored = node.rev !== null;
  const { items, loading } = useList('history', stored ? { ref: node.ref, limit: 1000 } : null);
  const versions = useMemo(() => (stored ? versionsOf(items, (one) => one.said.map(said).join(', ')) : NONE), [items, stored]);
  const last = versions.length - 1;
  const [rev, setRev] = useState<number | null>(() => Number(query.get('rev')) || null);
  const index = rev === null ? last : versionAt(versions, rev);
  const past = rev !== null && index < last ? versions[index] : undefined;
  // The address follows, once the hand that drags the history rests.
  useEffect(() => {
    const timer = setTimeout(() => {
      const next = withQuery(query, { rev: past ? String(past.rev) : null });
      if (!loading && next !== `${location.pathname}${location.search}`) replace(next);
    }, 300);
    return () => clearTimeout(timer);
  }, [past?.rev, loading, query]);

  const bringBack = async () => {
    if (!past) return;
    // By what is in it. The server takes the ID of a blob only from whoever
    // uploaded it, or knowing one would be enough to get at a file.
    const old = { ref: node.ref, rev: past.rev };
    const { text } = await client.ask('read', old);
    const bytes = text === null || text === undefined ? await fetch(client.wire.address(old)).then((got) => (got.ok ? got.blob() : Promise.reject(new Error('This version could not be read')))) : undefined;
    const it = act('write', { ref: node.ref, ...(!bytes && { text }) }, { bytes });
    setRev(null);
    say(`${node.name.length > 50 ? 'The file' : node.name} is back to ${moment(past.at)}`, it.undo);
  };
  return {
    versions, index, past, before: past && versions[index - 1], loading: loading && stored,
    show: (to) => setRev(to >= last ? null : (versions[to]?.rev ?? null)),
    bringBack: () => { bringBack().catch((e: unknown) => say(e instanceof Error ? e.message : 'That did not work')); },
  };
}
