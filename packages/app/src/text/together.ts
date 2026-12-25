// Several people in one text. The server holds it while somebody has it open and
// saves it. What was typed without a connection waits on this device, and gets
// there also if nobody opens that page again.

import { beside, type Client, isRef, nodeOf, Problem } from '@node-black/client';
import type { LiveOptions } from '@node-black/editor';
import { wordsIn } from '@node-black/editor/small';
import { headOf, nameFor } from './names.ts';

/** Where the words wait. */
export const WAITING = 'text';

/** Whether something was made here and the server does not know it yet. */
const isNew = (client: Client, ref: string): boolean => client.onTheWay().some((one) => one.op === 'create' && one.input.id === nodeOf(ref));

/** Waits until the server knows it. */
async function arrived(client: Client, ref: string): Promise<void> {
  await client.woken;
  while (isNew(client, ref)) await new Promise<void>((done) => { const stop = client.onStatus(() => { stop(); done(); }); });
}

/** Connects to a text as soon as that can work. `none` is told if there can be no
 * lasting connection from here, such as through some company networks. */
export function connectTo(client: Client, ref: string, none: () => void): LiveOptions['connect'] {
  return (hears) => {
    const { wire } = client;
    let line: ReturnType<NonNullable<typeof wire.text>>;
    let over = false;
    const begin = () => {
      if (over || line || !wire.online.get() || isNew(client, ref)) return;
      stop();
      line = wire.text?.({ ref } as Parameters<NonNullable<typeof wire.text>>[0], hears);
      if (!line) none();
    };
    const waits = [wire.online.subscribe(begin), client.onStatus(begin)];
    const stop = () => { for (const one of waits.splice(0)) one(); };
    // Whoever asked has to have this first.
    queueMicrotask(begin);
    return {
      send: (text) => line?.send(text),
      close: () => {
        over = true;
        stop();
        line?.close();
      },
    };
  };
}

/** Sends what a page left on this device when it was closed. */
export async function sendWaiting(client: Client, ref: string): Promise<void> {
  const { wire } = client;
  if (!wire.text) return;
  await arrived(client, ref);
  // Once it is back, `sendAllWaiting` is called.
  if (!wire.online.get()) return;
  const { sendLeft } = await import('@node-black/editor');
  const node = await wire.run('get', { ref } as Parameters<typeof wire.run<'get'>>[1]).catch((e: unknown) => e);
  // Nobody answered, or they have to sign in first. It waits.
  if (node instanceof Error && !(node instanceof Problem && ['not_found', 'no_access'].includes(node.wrong.error))) return;
  const entry = node instanceof Error ? undefined : (node as Awaited<ReturnType<typeof wire.run<'get'>>>);
  const left = await sendLeft(client.place(WAITING), ref, entry && !entry.trashed ? connectTo(client, ref, () => {}) : null);
  if (left.how !== 'refused') return;
  const mine = client.entry(`node:${client.me}`)?.name ?? 'another device';
  const name = entry?.name ?? client.entry(ref)?.name;
  await client.rescue(name ? beside(name, mine) : nameFor(headOf(left.text, (line) => wordsIn(line, 'file'))), left.text);
  await left.forget();
}

/** The same for every page. Call it when the app starts and when the server is
 * back. */
export async function sendAllWaiting(client: Client): Promise<void> {
  if (!client.wire.online.get()) return;
  const all = await client.place(WAITING).keys().catch(() => []);
  await Promise.all(all.filter(isRef).map((ref) => sendWaiting(client, ref).catch(() => {})));
}
