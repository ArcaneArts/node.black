// Saying what was done, before the server has said so.

import { say } from '@node-black/ui';

interface Going { done: Promise<unknown>; undo: () => void }

/** Says what somebody just did, with a way back. It is on the screen at once and may
 * still be refused. Then these words go again, because they are not true, and why
 * comes by itself. If only some of it was refused they stay, for the way back. */
export function sayDone(text: string, all: readonly Going[]): void {
  const close = say(text, () => { for (const it of all) it.undo(); });
  void Promise.allSettled(all.map((it) => it.done)).then((ends) => { if (ends.every((one) => one.status === 'rejected')) close(); });
}
