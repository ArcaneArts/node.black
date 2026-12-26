// One import, as it is right now. The server does not say when it goes on, so
// this asks while something happens, and stops as soon as nothing does.

import { type Import, Problem, useClient } from '@node-black/client';
import { useCallback, useEffect, useRef, useState } from 'react';

const OFTEN = 700;
const busy = (one: Import | undefined) => one?.state === 'reading' || one?.state === 'running';
export const wordsOf = (e: unknown): string => (e instanceof Error ? e.message : String(e));

export interface Going {
  /** Undefined until the server has answered once. */
  it: Import | undefined;
  /** Why the last thing did not work. */
  wrong: string | undefined;
  run: (input: { to?: string; without?: string[]; closed?: boolean }) => Promise<boolean>;
  stop: () => Promise<void>;
  /** Looks into the file from the start, for one that was brought in before. */
  again: () => void;
}

export function useImport(file: string): Going {
  const { wire } = useClient();
  const [it, setIt] = useState<Import>();
  const [wrong, setWrong] = useState<string>();
  const [round, setRound] = useState(0);
  /** Whether what was here before is wanted, or a new look. */
  const fresh = useRef(false);

  useEffect(() => {
    let on = true;
    const look = async () => {
      try {
        if (!fresh.current) {
          const known = (await wire.run('imports', {})).find((one) => [one.file, ...one.with].some((each) => each.ref === file) && one.state !== 'failed' && one.state !== 'ready');
          if (known) return on && setIt(known);
        }
        const found = await wire.run('read_export', { ref: file });
        if (on) setIt(found);
      } catch (e) {
        if (on) setWrong(wordsOf(e));
      }
    };
    setIt(undefined);
    setWrong(undefined);
    void look();
    return () => { on = false; };
  }, [wire, file, round]);

  const id = it?.id;
  const waits = busy(it);
  useEffect(() => {
    if (id === undefined || !waits) return;
    let on = true;
    const ask = async () => {
      while (on) {
        await new Promise((done) => { setTimeout(done, OFTEN); });
        if (!on) return;
        try {
          const [now] = await wire.run('imports', { id });
          if (on && now) setIt(now);
        } catch (e) {
          // Without a connection it goes on at the server, and so does this.
          if (e instanceof Problem) return on && setWrong(wordsOf(e));
        }
      }
    };
    void ask();
    return () => { on = false; };
  }, [wire, id, waits]);

  const run = useCallback(async (input: { to?: string; without?: string[]; closed?: boolean }) => {
    if (id === undefined) return false;
    try {
      setIt(await wire.run('run_import', { id, ...input }));
      setWrong(undefined);
      return true;
    } catch (e) {
      setWrong(wordsOf(e));
      return false;
    }
  }, [wire, id]);
  const stop = useCallback(async () => {
    if (id === undefined) return;
    await wire.run('stop_import', { id }).then(setIt, (e: unknown) => setWrong(wordsOf(e)));
  }, [wire, id]);
  const again = useCallback(() => { fresh.current = true; setRound((now) => now + 1); }, []);
  return { it, wrong, run, stop, again };
}
