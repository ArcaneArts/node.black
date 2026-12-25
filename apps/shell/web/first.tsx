// What should always be on this computer? Asked once, after somebody signed in on it.

import { type Entry, refOf, type Wire } from '@node-black/client';
import { Ui } from '@node-black/ui';
import { invoke } from '@tauri-apps/api/core';
import { useMemo } from 'react';
import { type Choice, KeepHere, type Keeps } from '../../desktop/web/first/keep.tsx';
import { nobodyYet } from './start.tsx';

/** For more than this the page would wait too long for sizes. */
const MOST = 40;

/** Whether whoever is signed in was not asked yet. */
export const isFirst = () => invoke<boolean>('plugin:desktop|first').catch(() => false);

const keeps = (wire: Wire): Keeps => ({
  look: async () => {
    const me = await wire.run('me', {});
    const mine = refOf(me.user.id);
    const [top, shared, free] = await Promise.all([
      me.level === null ? [] : wire.run('list', { ref: me.top.ref, limit: 200 }).then((it) => it.items),
      wire.run('shared', { limit: 200 }).then((it) => it.items),
      invoke<number | null>('plugin:desktop|room'),
    ]);
    const others = [...new Map([...top, ...shared].map((one): [string, Entry] => [one.ref, one])).values()]
      .filter((one) => one.holds_nodes && one.level !== null && one.ref !== me.users && one.ref !== mine);
    // Only an Admin may ask what something takes up.
    const bytes = (ref: string) => wire.run('get_usage', { ref }).then((it) => it.now, () => null);
    const choices = await Promise.all([{ ref: mine, name: me.user.name }, ...others].slice(0, MOST).map(async ({ ref, name }): Promise<Choice> => ({ ref, name, bytes: await bytes(ref), mine: ref === mine })));
    return { choices, free };
  },
  done: (refs, starts) => invoke('plugin:desktop|keep_here', { nodes: refs.map((ref) => ref.replace(/^node:/, '')), starts }),
  bring: () => invoke<string | null>('plugin:desktop|bring', { into: null }),
});

export function First({ wire, device, onDone }: { wire: Wire; device: string; onDone: () => void }) {
  // The same one each time, or the page would forget what somebody has chosen.
  const all = useMemo(() => keeps(wire), [wire]);
  return <Ui host={nobodyYet(device)}><KeepHere device={device} keeps={all} onDone={onDone} /></Ui>;
}
