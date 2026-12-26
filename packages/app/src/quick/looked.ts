// What it counts for that somebody looked at something without going there.

import { useClient, useHere } from '@node-black/client';
import { useEffect, useState } from 'react';

/** Whoever goes through ten of them has not opened any. */
const STAYS = 2000;

/** For a quick look that shows the same as the page, such as a file or a note. After
 * two seconds it counts as opened, for Recent and for the others who are there. One
 * that only shows a part, such as the next days of a calendar, never does. */
export function useLooked(ref: string): void {
  const client = useClient();
  const [stayed, setStayed] = useState<string | null>(null);
  // What a driver lists in something is not a place to go back to.
  const node = ref.includes('/') ? null : ref;
  useEffect(() => {
    if (node === null || client.me === '') return;
    const timer = setTimeout(() => {
      setStayed(node);
      client.wire.run('visit', { ref: node }).then(() => client.renew('suggest'), () => {});
    }, STAYS);
    return () => clearTimeout(timer);
  }, [client, node]);
  useHere(stayed === node ? node : null);
}
