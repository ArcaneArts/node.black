import type { Entry } from '@node-black/client';
import { useClient, useList } from '@node-black/client';
import { useEffect } from 'react';
import { homeOf, postOf, takeIn } from './post.ts';

/** Taken in already since the app was opened. Doing it twice changes nothing. */
const taken = new Set<string>();

/** People who cannot open a calendar answer with a file. It is taken in as soon
 * as whoever invited has the calendar open. The notice about it stays. */
export function useAnswers(calendars: readonly Entry[]): void {
  const client = useClient();
  const { items } = useList('notices', { unseen: true, kinds: ['calendar'], limit: 50 });
  useEffect(() => {
    for (const { id, file, said } of items) {
      if (!file || said.id !== 'answered' || taken.has(id)) continue;
      taken.add(id);
      client.ask('read_notice', { id }).then(async ({ text }) => {
        const post = text ? postOf(text) : null;
        const home = post?.method === 'REPLY' ? homeOf(post.uid) : null;
        if (text && home && calendars.some((one) => one.ref === home.calendar)) await takeIn(client, home.calendar, text);
        else taken.delete(id);
      }).catch(() => taken.delete(id));
    }
  }, [client, items, calendars]);
}
