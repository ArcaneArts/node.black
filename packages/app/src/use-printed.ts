// What a job printed, and more of it as it comes.

import { type Client, Problem, useClient } from '@node-black/client';
import { useEffect, useState } from 'react';

/** How much of a long one is shown at first: the end of it. */
const FIRST = 256 << 10;
/** How much is kept. Past that the beginning goes, or the page would get slow. */
const MOST = 4 << 20;
/** How many seconds the server waits for something new. */
const WAIT = 20;
const AGAIN = 2000;

export interface Printed {
  text: string;
  /** Something came before what is here. */
  cut: boolean;
  /** Nothing more comes. */
  over: boolean;
  /** Nothing has arrived yet. */
  loading: boolean;
  /** Brings all of it. */
  whole: () => void;
}

const NOTHING = { text: '', cut: false, over: false, loading: true };
const pause = (time: number) => new Promise((done) => { setTimeout(done, time); });

async function read(client: Client, id: string, turn: number, whole: boolean, tell: (now: typeof NOTHING) => void, stopped: () => boolean): Promise<void> {
  let now = NOTHING;
  let after: number | undefined;
  while (!stopped()) {
    try {
      const got = await client.wire.run('job_output', { id, turn, ...(after === undefined ? (whole ? { after: 0 } : { last: FIRST }) : { after, wait: WAIT }) });
      if (stopped()) return;
      let text = now.text + got.text;
      let cut = after === undefined ? got.from > 0 : now.cut;
      // It may begin in the middle of a line.
      if (after === undefined && cut) text = text.slice(text.indexOf('\n') + 1);
      if (text.length > MOST) {
        text = text.slice(text.indexOf('\n', text.length - MOST) + 1);
        cut = true;
      }
      now = { text, cut, over: got.over, loading: false };
      after = got.next;
      tell(now);
      if (got.over) return;
    } catch (e) {
      // Without access there is nothing more to ask. Without a connection there is.
      if (e instanceof Problem) return tell({ ...now, over: true, loading: false });
      await pause(AGAIN);
    }
  }
}

export function usePrinted(id: string, turn: number | null): Printed {
  const client = useClient();
  const [whole, setWhole] = useState(false);
  const [now, setNow] = useState(NOTHING);
  useEffect(() => setWhole(false), [id, turn]);
  useEffect(() => {
    setNow(NOTHING);
    if (turn === null) return;
    let stopped = false;
    void read(client, id, turn, whole, setNow, () => stopped);
    return () => { stopped = true; };
  }, [client, id, turn, whole]);
  return { ...now, whole: () => setWhole(true) };
}
