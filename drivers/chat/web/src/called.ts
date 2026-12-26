// What a conversation is called outside of the app. Its node has the name that
// whoever began it gave it, which is mostly that of whoever reads it.

import type { KindWeb } from '@node-black/app';
import { refToRecord, useAskAll, useClient, useList } from '@node-black/client';
import { UsersRound } from 'lucide-react';
import { useMemo } from 'react';
import { calledAfter, othersIn } from './list.ts';

export const useNames: NonNullable<KindWeb['useNames']> = (refs) => {
  const { me } = useClient();
  const abouts = useAskAll('get_record', refs.map((ref) => ({ ref: refToRecord(ref, 'about', 'about') })));
  const { items: users, loading } = useList('avatars', refs.length > 0 ? {} : null);
  const key = refs.join(' ');
  return useMemo(() => {
    const nameOf = (id: string) => users.find((one) => one.id === id)?.name ?? 'Somebody';
    return new Map(key.split(' ').map((ref, i) => {
      const about = abouts[i];
      if (about?.loading || (loading && users.length === 0)) return [ref, null] as const;
      const people = othersIn(about?.data?.record, me);
      return about?.data ? [ref, { name: calledAfter(people, me, nameOf), ...(people.length > 1 ? { icon: UsersRound } : { face: people[0] ?? me }) }] as const : undefined;
    }).filter((one) => one !== undefined));
  }, [key, abouts, users, loading, me]);
};
