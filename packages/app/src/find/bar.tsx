// The command bar, on the server.

import { type Entry, TOP, useClient } from '@node-black/client';
import { CommandBar, type Hit, type Inside } from '@node-black/ui';
import { FolderSearch, Globe, Search } from 'lucide-react';
import { useCallback, useMemo } from 'react';
import { useContrast } from '../colors.tsx';
import { toSearch, useRoute } from '../route.ts';
import { useHome, useKinds } from '../setup.tsx';
import { ahead, once, useLines } from './lines.ts';

/** Said when an answer may be missing something. */
export const NOT_YET = 'Not everything has been read yet, so more may turn up.';

/** The folder somebody is in, or the one that what they look at is in. */
function useHere(): Entry | undefined {
  const client = useClient();
  const route = useRoute();
  const target = route.is === 'tree' ? route.path : route.is === 'node' ? route.ref : undefined;
  const entry = target === undefined ? undefined : client.entry(target);
  const holder = entry && entry.bytes !== null ? client.entry(entry.above.at(-1)?.ref ?? '') : entry;
  return holder?.ref === TOP ? undefined : holder;
}

export function FindBar() {
  const client = useClient();
  const { suggested, inside: insideOf } = useLines();
  const here = useHere();
  // An app for one job looks at what belongs to it.
  const { own } = useKinds();
  const { name } = useHome();
  const of = useMemo(() => (own ? { kinds: own } : {}), [own]);
  const names = useCallback(async (text: string): Promise<readonly Hit[]> => {
    const found = await client.ask('suggest', { text, limit: 7, ...of, ...(own && { what: 'nodes' as const }) });
    // Before anything is typed, where somebody is already is no help.
    return found.map(suggested).filter((one) => text !== '' || !location.pathname.startsWith(one.to));
  }, [client, suggested, of, own]);
  const inside = useCallback(async (text: string): Promise<Inside> => {
    const { items, reading } = await client.ask('search', { text, ahead: ahead(), limit: 10, ...of });
    return { hits: once(items).map(insideOf), says: reading ? NOT_YET : undefined };
  }, [client, insideOf, of]);
  const all = useMemo(() => (text: string): readonly Hit[] => [
    { id: 'all', name: `All results for "${text}"${own ? ` in ${name}` : ''}`, icon: Search, to: toSearch(text) },
    ...(own ? [{ id: 'everywhere', name: `Look everywhere for "${text}"`, icon: Globe, to: toSearch(text, null, true) }] : []),
    ...(here ? [{ id: 'all-here', name: `Only in ${here.name}`, icon: FolderSearch, to: toSearch(text, here.ref) }] : []),
  ], [here?.ref, here?.name, own, name]);
  return <CommandBar names={names} inside={inside} all={all} always={[useContrast()]} />;
}
