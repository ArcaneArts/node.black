// What somebody typed without a connection, on a page that is closed by now. It
// has to get to the server without anybody opening that page again.

import { EditorState, type TransactionSpec } from '@codemirror/state';
import { alone, type Keep } from './alone.ts';
import { Live, type LiveOptions } from './live.ts';
import type { Why } from './say.ts';
import { type Kept, unkeep } from './text.ts';

export type Left =
  /** There was nothing, or another page has it and sends it itself. */
  | { how: 'nothing' }
  /** Everything is on the server's disk. */
  | { how: 'sent' }
  /** Nobody answered. It stays on this device. */
  | { how: 'waits' }
  /** The server does not take it: the page is gone, or it may only be read by
   * now. This is the whole text, to put somewhere else. It stays here until
   * `forget` is called. */
  | { how: 'refused'; text: string; forget: () => Promise<void> };

/** Sends it, and says how that went. With null in place of a connection, it is
 * known already that the server does not take it. */
export async function sendLeft(keep: Keep, id: string, connect: LiveOptions['connect'] | null, patience = 20_000): Promise<Left> {
  const store = alone(keep, id);
  const kept = await store.read().catch(() => null);
  if (kept === null) {
    store.close();
    return { how: 'nothing' };
  }
  let state = EditorState.create();
  const how = connect === null ? 'gone' : await new Promise<'sent' | 'waits' | Why | 'locked'>((done) => {
    const timer = setTimeout(() => done('waits'), patience);
    const live = new Live({
      connect,
      store,
      patience,
      onNow: (now) => {
        const end = now.how === 'over' ? (now.why ?? 'gone') : now.how === 'away' ? 'waits' : now.how !== 'live' ? null : !now.canWrite ? 'locked' : now.safe ? 'sent' : null;
        if (end === null) return;
        clearTimeout(timer);
        // Once it has written down what is left.
        queueMicrotask(() => { live.end(); done(end); });
      },
    });
    const begun = live.start('', kept);
    state = EditorState.create({ doc: begun.text, extensions: begun.extension });
    live.attach({ get state() { return state; }, dispatch: (spec: TransactionSpec) => { state = state.update(spec).state; } });
  });
  if (connect === null) state = EditorState.create({ doc: unkeep(JSON.parse(kept) as Kept).text });
  const forget = async () => {
    const mine = alone(keep, id);
    await mine.read().catch(() => null);
    await mine.write(null).catch(() => {});
    mine.close();
  };
  store.close();
  if (how === 'sent' || how === 'waits') return { how };
  return how === 'stopped' ? { how: 'waits' } : { how: 'refused', text: state.doc.toString(), forget };
}
