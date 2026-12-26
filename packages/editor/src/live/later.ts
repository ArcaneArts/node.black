// What somebody typed without a connection, on a page that is closed by now. It
// has to get to the server without anybody opening that page again.

import { EditorState, type TransactionSpec } from '@codemirror/state';
import { alone, givesWay, type Keep } from './alone.ts';
import { Live, type LiveOptions } from './live.ts';
import type { Why } from './say.ts';
import { type Kept, unkeep } from './text.ts';

export type Left =
  /** There was nothing, or another page has it and sends it itself. */
  | { how: 'nothing' }
  /** Everything is on the server's disk. */
  | { how: 'sent' }
  /** Nobody answered, or somebody opened that page. It stays on this device. */
  | { how: 'waits' }
  /** The server does not take it: the page is gone, or it may only be read by
   * now. This is the whole text, to put somewhere else. It stays here until
   * `forget` is called. */
  | { how: 'refused'; text: string; forget: () => Promise<void> };

type End = 'sent' | 'waits' | Why | 'locked';

/** Sends it, and says how that went. With null in place of a connection, it is
 * known already that the server does not take it. */
export async function sendLeft(keep: Keep, id: string, connect: LiveOptions['connect'] | null, patience = 20_000): Promise<Left> {
  const store = alone(keep, id);
  let isAsked = false;
  let over: (how: End) => void = () => {};
  let isFree = () => {};
  const free = new Promise<void>((done) => (isFree = done));
  const ended = givesWay(id, () => { isAsked = true; over('waits'); return free; });
  try {
    const kept = await store.read().catch(() => null);
    if (kept === null) return { how: 'nothing' };
    if (isAsked) return { how: 'waits' };
    let state = EditorState.create();
    const how = connect === null ? 'gone' : await new Promise<End>((done) => {
      over = (end) => { clearTimeout(timer); live.end(); done(end); };
      const timer = setTimeout(() => over('waits'), patience);
      const live = new Live({
        connect,
        store,
        patience,
        onNow: (now) => {
          const end = now.how === 'over' ? (now.why ?? 'gone') : now.how === 'away' ? 'waits' : now.how !== 'live' ? null : !now.canWrite ? 'locked' : now.safe ? 'sent' : null;
          // Once it has written down what is left.
          if (end !== null) queueMicrotask(() => over(end));
        },
      });
      const begun = live.start('', kept);
      state = EditorState.create({ doc: begun.text, extensions: begun.extension });
      live.attach({ get state() { return state; }, dispatch: (spec: TransactionSpec) => { state = state.update(spec).state; } });
    });
    if (how === 'sent' || how === 'waits') return { how };
    if (how === 'stopped') return { how: 'waits' };
    if (connect === null) state = EditorState.create({ doc: unkeep(JSON.parse(kept) as Kept).text });
    const forget = async () => {
      const mine = alone(keep, id);
      await mine.read().catch(() => null);
      await mine.write(null).catch(() => {});
      mine.close();
    };
    return { how: 'refused', text: state.doc.toString(), forget };
  } finally {
    ended();
    store.close();
    isFree();
  }
}
