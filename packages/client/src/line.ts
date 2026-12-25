// The lasting connection to the server, for hearing what changes. There is one,
// however many watch. It comes back by itself after a break.

import type { Event, Input } from './generated.ts';

/** As much of a `WebSocket` as this needs. */
export type Socket = Pick<WebSocket, 'send' | 'close' | 'readyState' | 'onopen' | 'onmessage' | 'onclose'>;

interface Watch {
  input: Input<'watch'>;
  hear: (event: Event) => void;
  /** The server has listened for this one before, so there was a break. */
  before: boolean;
}

/** Closed by the server because the key does not work any more: signed out, or
 * cut off by somebody. */
const OUT = [4401, 4403];
export const OPEN = 1;
/** How long to wait before trying again, at first and at most. */
const FIRST = 500;
const LONGEST = 30_000;
/** How long an answer may take before the connection counts as dead. */
const ANSWER = 5_000;
/** How often it may fail to open at all, before this gives up on it. A proxy in
 * between may not know what a WebSocket is. */
const TRIES = 3;

export interface LineOptions {
  open: () => Socket;
  /** It is there. */
  opened: () => void;
  /** It broke, or could not be opened. Says whether the server answers in
   * another way. */
  broke: () => Promise<boolean>;
  /** The server answers, and this will not work here at all. */
  useless: () => void;
}

export function openLine({ open, opened, broke, useless }: LineOptions) {
  const watches = new Map<number, Watch>();
  let socket: Socket | undefined;
  let next = 1;
  let again = FIRST;
  let failed = 0;
  let worked = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let answer: ReturnType<typeof setTimeout> | undefined;

  const say = (what: object) => socket?.readyState === OPEN && socket.send(JSON.stringify(what));
  const ask = (id: number, { input }: Watch) => say({ ...input, id, op: 'watch' });

  function connect() {
    clearTimeout(timer);
    if (socket || watches.size === 0) return;
    const mine = open();
    socket = mine;
    mine.onopen = () => {
      [again, worked] = [FIRST, true];
      opened();
      for (const [id, watch] of watches) ask(id, watch);
    };
    mine.onmessage = ({ data }) => {
      const { id, ok, event } = JSON.parse(String(data)) as { id: number; ok?: unknown; event?: Event };
      clearTimeout(answer);
      const watch = watches.get(id);
      if (!watch) return;
      if (event) return watch.hear(event);
      if (ok === undefined) return;
      // It listens from here on. Whatever was in between is asked for again.
      if (watch.before) watch.hear({ type: 'behind' });
      watch.before = true;
    };
    mine.onclose = async ({ code }) => {
      if (socket !== mine) return;
      socket = undefined;
      clearTimeout(answer);
      if (watches.size === 0) return;
      // The key does not work any more. Nothing on screen would say so before
      // somebody presses something, so all of it is asked for again.
      if (OUT.includes(code)) for (const watch of [...watches.values()]) watch.hear({ type: 'behind' });
      const answers = await broke();
      // Somebody else may have connected in the meantime, or nobody watches.
      if (socket || watches.size === 0) return;
      if (!worked && answers && !OUT.includes(code) && ++failed >= TRIES) return useless();
      if (OUT.includes(code)) again = LONGEST;
      // Not everybody at the same moment, after a server was started again.
      timer = setTimeout(connect, again * (0.5 + Math.random() / 2));
      again = Math.min(again * 2, LONGEST);
    };
  }

  function drop() {
    const old = socket;
    socket = undefined;
    clearTimeout(answer);
    old?.close();
  }

  return {
    watch(input: Input<'watch'>, hear: (event: Event) => void): () => void {
      const id = next++;
      const watch = { input, hear, before: false };
      watches.set(id, watch);
      if (socket) ask(id, watch);
      else connect();
      return () => {
        if (!watches.delete(id)) return;
        say({ id, stop: true });
        if (watches.size === 0) drop();
      };
    },
    /** The window came back, or the network did. A connection can be dead
     * without anybody having noticed, so this asks for a sign of life. */
    wake() {
      again = FIRST;
      if (!socket) return connect();
      if (socket.readyState !== OPEN) return;
      clearTimeout(answer);
      answer = setTimeout(() => {
        drop();
        void broke();
        connect();
      }, ANSWER);
      say({ id: 0, op: 'me' });
    },
    close: () => {
      watches.clear();
      clearTimeout(timer);
      drop();
    },
  };
}
