// What was typed and never reached the server stays on this device. Only one
// open page may use it at a time: two that go on from the same kept words would
// count as one editor, and the server could take the words of one for those of
// the other.

/** Keeps things on this device. `browserKeep` in packages/client is one. */
export interface Keep {
  get: (key: string) => Promise<unknown>;
  set: (key: string, value: unknown) => Promise<void>;
  remove: (key: string) => Promise<void>;
}

export interface Store {
  /** What was kept, unless another page has it. */
  read: () => Promise<string | null>;
  /** Fails if another page has it. */
  write: (text: string | null) => Promise<void>;
  /** Lets another page have it. */
  close: () => void;
}

/** Pages in this window that are letting go, so that the next one waits. */
const closing = new Map<string, Promise<unknown>>();
/** Whatever sends the words of a closed page. It stops for somebody who opens that
 * page: without the words they would not see what they wrote, and what they type
 * would be kept nowhere. */
const sending = new Map<string, () => Promise<void>>();
/** `stop` ends once the words are free for the next one. Gives what forgets it. */
export function givesWay(key: string, stop: () => Promise<void>): () => void {
  sending.set(key, stop);
  return () => { if (sending.get(key) === stop) sending.delete(key); };
}

/** With `first`, for a page that somebody has in front of them. */
export function alone(keep: Keep, key: string, first = false): Store {
  let mine = false;
  let free = () => {};
  const until = new Promise<void>((done) => (free = done));
  let reading: Promise<unknown> = Promise.resolve();
  let released: Promise<unknown> = Promise.resolve();
  let last: Promise<unknown> = Promise.resolve();
  const read = async () => {
    if (first) await sending.get(key)?.();
    await closing.get(key);
    mine = await new Promise<boolean>((resolve) => {
      // Missing on plain HTTP, where nothing opens without a connection anyway.
      if (!('locks' in navigator)) return resolve(false);
      released = navigator.locks.request(`node.black text ${key}`, { ifAvailable: true }, (lock) => {
        resolve(lock !== null);
        return lock ? until : undefined;
      }).catch(() => resolve(false));
    });
    const kept = mine ? await keep.get(key) : null;
    return typeof kept === 'string' ? kept : null;
  };
  return {
    read: () => {
      const now = read();
      reading = now.catch(() => null);
      return now;
    },
    write: async (text) => {
      if (!mine) throw new Error('another page keeps the words of this text');
      const now = last.then(() => (text === null ? keep.remove(key) : keep.set(key, text)));
      last = now.catch(() => {});
      await now;
    },
    close: () => {
      const done = last.then(free).then(() => reading).then(() => released);
      closing.set(key, done);
      void done.then(() => closing.get(key) === done && closing.delete(key));
    },
  };
}
