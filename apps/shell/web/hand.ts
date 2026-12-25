// Hands bytes to Rust, as a file. Any size: a piece at a time is in memory, and the next one waits
// until the last is written.

import { invoke } from '@tauri-apps/api/core';

const PIECE = 1 << 20;

/** Android's own way, from `Handed.kt`. */
interface Hand {
  postMessage(piece: string | ArrayBuffer): void;
  onmessage: ((answer: MessageEvent<string>) => void) | null;
}

let last: Promise<unknown> = Promise.resolve();

/** Gives the name of the file, for the commands that take one. */
export function hand(what: Blob, onProgress?: (sent: number, all: number) => void): Promise<string> {
  const name = crypto.randomUUID();
  const android = (window as { nbkHand?: Hand }).nbkHand;
  const run = async () => {
    const send = android ? await through(android, name) : (piece: ArrayBuffer) => invoke('hand', piece, { headers: { name } });
    // An empty file is a file too.
    for (let from = 0; from === 0 || from < what.size; from += PIECE) {
      await send(await what.slice(from, from + PIECE).arrayBuffer());
      onProgress?.(Math.min(from + PIECE, what.size), what.size);
    }
    return name;
  };
  // One after the other, because Android has one line for all of them.
  const mine = last.then(run, run);
  last = mine;
  return mine;
}

async function through(line: Hand, name: string) {
  const say = (piece: string | ArrayBuffer) => new Promise<void>((done, fail) => {
    line.onmessage = ({ data }) => (data === 'ok' ? done() : fail(new Error('The phone could not keep this. It may be full.')));
    line.postMessage(piece);
  });
  await say(name);
  return say;
}
