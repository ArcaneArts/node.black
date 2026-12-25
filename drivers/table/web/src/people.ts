// Whoever a row can be for: everybody who can open the table.

import { type Entry, useAsk, useClient, useList } from '@node-black/client';
import { useMemo } from 'react';

export interface People {
  ids: readonly string[];
  all: readonly { id: string; name: string }[];
  /** Also of somebody who cannot open it any more. */
  nameOf: (id: string) => string;
  now: number;
}

export function usePeople(node: Entry): People {
  const client = useClient();
  const { data } = useAsk('get_access', { ref: node.ref });
  const { items } = useList('avatars', {});
  return useMemo(() => {
    const names = new Map([...items.map((one) => [one.id, one.name] as const), ...(data?.users ?? []).map(({ user }) => [user.id, user.name] as const)]);
    const all = (data?.users ?? []).map(({ user }) => ({ id: user.id, name: user.name }));
    return { ids: all.map((one) => one.id), all, nameOf: (id) => names.get(id) ?? 'Somebody', now: client.now() };
  }, [data, items, client]);
}
