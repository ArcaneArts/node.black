// Every note somebody can open, the latest first, each with how it begins.

import { useClient, useList } from '@node-black/client';
import { useEffect, useMemo, useState } from 'react';
import { latestFirst, type Note, noteOf } from './about.ts';

/** How notes begin, kept on this device so that the list is whole without a
 * connection. Each account has its own: somebody else may sign in here next. */
const keptFor = (me: string) => `notes.starts ${me}`;
type Starts = Record<string, string>;
function read(me: string): Starts {
  try {
    return JSON.parse(localStorage.getItem(keptFor(me)) ?? '{}') as Starts;
  } catch {
    return {};
  }
}

export function useNotes(): { notes: readonly Note[]; loading: boolean; error: Error | undefined } {
  const { me } = useClient();
  const { items, more, bringMore, loading, error } = useList('find', { kind: 'note', limit: 1000 });
  useEffect(() => { if (more) bringMore(); }, [more, items.length, bringMore]);
  // The search has the beginning of each text, so nothing has to be opened.
  const { items: hits } = useList('search', { text: '', kind: 'note', limit: 200 });
  // Without what people said about them.
  const found = useMemo(() => hits.filter((one) => one.ref === one.entry.ref), [hits]);
  const [starts, setStarts] = useState(() => read(me));
  useEffect(() => {
    if (found.length === 0) return;
    setStarts((old) => {
      const next = { ...old };
      for (const one of found) next[one.ref] = one.text;
      try {
        // The latest ones, which come first.
        const few = Object.fromEntries(found.map((one) => [one.ref, one.text.slice(0, 160)]));
        localStorage.setItem(keptFor(me), JSON.stringify(few));
      } catch { /* No room, or a private window. */ }
      return next;
    });
  }, [found, me]);
  const notes = useMemo(() => items.filter((one) => one.level !== null && !one.trashed).map((one) => noteOf(one, starts[one.ref])).sort(latestFirst), [items, starts]);
  return { notes, loading, error };
}
