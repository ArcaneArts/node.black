// Things somebody can see the name of, and not open.

import { type Entry, Problem, refOf, useAsk, useClient, useList, useNode } from '@node-black/client';
import { useMemo } from 'react';
import { useMe } from './setup.tsx';

/** What something is called if not even its name is known. */
export const UNNAMED = 'This';

/** What little is known about something that cannot be opened: its name, from the
 * folder it is in or the list of people. The server says no more. */
export function useClosed(target: string | null): Entry | undefined {
  const client = useClient();
  const me = useMe();
  const { data: people } = useNode(target && me ? me.users : null);
  const { items: users, loading: asking } = useList('avatars', target ? {} : null);
  const path = target?.startsWith('/') ? target : null;
  const folder = path && (path.slice(0, path.lastIndexOf('/')) || '/');
  const inside = useAsk('list', folder ? { ref: folder, limit: 1000 } : null);
  return useMemo(() => {
    if (!target) return undefined;
    const name = path?.slice(path.lastIndexOf('/') + 1).toLowerCase();
    const listed = path ? inside.data?.items.find((one) => one.name.toLowerCase() === name) : client.entry(target);
    // It may be remembered from when it was still open.
    if (listed && listed.level === null) return listed;
    if (!listed && (asking || (path && inside.loading))) return undefined;
    const user = users.find((one) => refOf(one.id) === target);
    const nothing = { holds_nodes: false, level: null, rev: null, inside: null, bytes: null, total: null, made: null, changed: null, changed_by: null, hash: null, limited: false, link: null, look: null, filled: null, trashed: null, away: null, facts: {} };
    if (listed) return { ...nothing, ref: listed.ref, name: listed.name, kind: listed.kind, above: listed.above };
    if (user) return { ...nothing, ref: refOf(user.id), name: user.handle, kind: 'user', above: people ? [...people.above, { ref: people.ref, name: people.name }] : [] };
    return { ...nothing, ref: target as Entry['ref'], name: path?.slice(path.lastIndexOf('/') + 1) || UNNAMED, kind: 'file', above: [] };
  }, [target, path, inside.data, inside.loading, users, asking, people, client]);
}

/** Whether a problem says that there is nothing with that name. Every other one is
 * about the server or the way to it, and then nobody knows what is there. */
export const isNotThere = (error: Error): boolean => error instanceof Problem && ['not_found', 'bad_input', 'unsupported'].includes(error.wrong.error);
