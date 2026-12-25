// What a channel has from the folder it is in: the actions of the things beside
// it, after a slash, and what happens to them, between the messages.

import { callAction, toRef, useKinds, useSaid } from '@node-black/app';
import { type Entry, type Happened, nodeOf, refOf, refToRecord, useAsk, useClient, useList } from '@node-black/client';
import { Go, type Offer, say } from '@node-black/ui';
import { ChartNoAxesColumn } from 'lucide-react';
import { useCallback, useMemo } from 'react';
import { type Command, commandIn, commandsOf, fill, matching } from './commands.ts';
import type { Line } from './lines.tsx';
import { askPoll } from './polls.tsx';

const POLL = 'poll';

export interface Commands {
  suggest: (typed: string) => readonly Offer[];
  /** Does what a line says, if it is a command. */
  run: (text: string) => boolean;
  is: (text: string) => boolean;
}

export function useCommands(node: Entry, thread?: string): Commands {
  const client = useClient();
  const { kind, leadOf } = useKinds();
  const folder = node.kind === 'direct' ? undefined : node.above.at(-1);
  const { items } = useList('list', folder ? { ref: folder.ref } : null);
  // Talking has a bar of its own, so the other channels have nothing to offer.
  const all = useMemo(() => commandsOf(items.filter((one) => one.kind !== 'channel' && one.kind !== 'direct' && !one.trashed), kind), [items, kind]);
  return useMemo(() => {
    const poll: Offer = { id: POLL, name: POLL, note: 'Ask everybody', icon: ChartNoAxesColumn };
    const offer = ({ node: on, action, words }: Command): Offer => ({ id: `${on.ref} ${action.id}`, name: words, note: action.name, ...leadOf(on) });
    const isPoll = (text: string) => /^\/poll(\s|$)/i.test(text);
    return {
      suggest: (typed) => [...(POLL.startsWith(typed.toLowerCase()) ? [poll] : []), ...matching(all, typed).map(offer)],
      is: (text) => isPoll(text) || commandIn(text, all) !== undefined,
      run: (text) => {
        if (isPoll(text)) {
          askPoll({ client, node, thread, start: text.slice(5).trim() });
          return true;
        }
        const found = commandIn(text, all);
        if (found) use(found.command, found.rest);
        return found !== undefined;
      },
    };
    function use({ node: on, kind: its, action }: Command, rest: string) {
      const { values, whole } = fill(action.input, rest);
      const ask = () => callAction({ client, kind: its, action, node: on, start: values });
      if (!whole) return ask();
      const it = client.do('call', { ref: on.ref, action: action.id, on: null, input: values }, { waits: action.can_wait });
      // It said itself what is wrong. What was written is not lost.
      it.done.then(() => say(`${action.name}: ${on.name}`, action.undo === 'automatic' ? it.undo : undefined), ask);
    }
  }, [client, node, thread, all, leadOf]);
}

const MOST = 100;
/** Closer together than this, the same person doing the very same is one line.
 * Two events that somebody added are two lines. */
const TOGETHER = 10 * 60_000;

/** What happened lately in the folder, if an Admin wants it between the messages.
 * Whoever asks only hears about what they can open. */
export function useHappened(node: Entry): readonly Line[] {
  const { data: about } = useAsk('get_record', { ref: refToRecord(node.ref, 'about', 'about') });
  const folder = node.above.at(-1);
  const on = about?.record.fields.lines === true && folder !== undefined;
  const { items } = useList('activity', on ? { under: folder.ref, limit: MOST } : null);
  // What is said is there already, in this channel or the next.
  const { items: channels } = useList('find', on ? { kind: 'channel', under: folder.ref } : null);
  const said = useSaid();
  const talks = useMemo(() => new Set(channels.map((one) => one.ref)), [channels]);
  const line = useCallback((one: Happened, times: number): Line => {
    const words = one.said.map(said).join(', ');
    const there = <Go to={toRef(one.ref)}>{one.name}</Go>;
    const often = times > 1 && `, ${times} times`;
    // Often the words have the name already, or say "it" for it.
    const plain = one.said.every(({ values }) => Object.keys(values).length === 0);
    const name = one.name && words.includes(one.name) ? one.name : plain && /\bit\b/.test(words) ? 'it' : undefined;
    const at = name === 'it' ? words.search(/\bit\b/) : words.indexOf(name ?? '');
    return {
      id: `did-${one.at}-${one.change ?? one.ref}`, at: one.at, note: true, who: one.who.user?.id ?? { name: one.who.through?.name ?? 'node.black' },
      body: name ? <>{words.slice(0, at)}{there}{words.slice(at + name.length)}{often}</> : <>{words} in {there}{often}</>,
    };
  }, [said]);
  return useMemo(() => {
    const out: { one: Happened; times: number }[] = [];
    for (const one of [...items].reverse()) {
      if (one.ref === node.ref || talks.has(refOf(nodeOf(one.ref))) || one.said.length === 0) continue;
      const last = out.at(-1);
      const same = last && last.one.ref === one.ref && last.one.who.user?.id === one.who.user?.id && one.at - last.one.at < TOGETHER && JSON.stringify(last.one.said) === JSON.stringify(one.said);
      if (same) out[out.length - 1] = { one, times: last.times + 1 };
      else out.push({ one, times: 1 });
    }
    return out.map(({ one, times }) => line(one, times));
  }, [items, talks, line, node.ref]);
}

/** Both in the order they happened. `all` is whether the talk is there from its
 * very beginning, and `now` whether it is there to its end. In between, nothing
 * is known of the time before and after. */
export function between(lines: readonly Line[], happened: readonly Line[], { all, now }: { all: boolean; now: boolean }): readonly Line[] {
  if (happened.length === 0) return lines;
  const said = lines.filter((one) => one.later === undefined);
  const [first, last] = [said[0]?.at, said.at(-1)?.at];
  const fits = happened.filter(({ at }) => (all || (first !== undefined && at >= first)) && (now || (last !== undefined && at <= last)));
  const out: Line[] = [];
  let i = 0;
  for (const one of lines) {
    while (i < fits.length && (one.later !== undefined || (fits[i] as Line).at < one.at)) out.push(fits[i++] as Line);
    out.push(one);
  }
  return [...out, ...fits.slice(i)];
}
