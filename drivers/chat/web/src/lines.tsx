// Records as messages, and what can be done to one.

import { askWhen, type Links, toRef } from '@node-black/app';
import { type Client, type Entry, refOf, refToRecord, useAsk, useAskAll, useClient, useList } from '@node-black/client';
import { type Acts, acts, copyText, type Message, type Offer, say, Text, useWords } from '@node-black/ui';
import { AlarmClock, Clock, Copy, Link2, Lock, MailOpen, MessageSquare, Pencil, Pin, PinOff, RotateCw, SendHorizontal, Trash2, Undo2 } from 'lucide-react';
import { useMemo } from 'react';
import { Carried, OnTheirWay } from './carried.tsx';
import * as doing from './doing.ts';
import { aboutCall, callsFor, inShort, type Later, readSaid, type Said, type Sign } from './model.ts';
import { outboxOf, type Shown } from './outbox.ts';
import { PollIn } from './polls.tsx';

/** A message as `Thread` draws it, with what it was made from. */
export type Line = Message & { said?: Said; out?: Shown; later?: Later };

/** The first words of messages that others answer, wherever those are. */
function useAnswered(ref: string, said: readonly Said[]): (id: string) => Said | undefined {
  const here = useMemo(() => new Map(said.map((one) => [one.id, one])), [said]);
  const away = useMemo(() => [...new Set(said.flatMap((one) => (one.answers && !here.has(one.answers) ? [one.answers] : [])))], [said, here]);
  const found = useAskAll('get_record', away.map((id) => ({ ref: refToRecord(ref, 'message', id) })));
  return useMemo(() => {
    const more = new Map(found.flatMap(({ data }) => (data ? [[data.record.id, readSaid(data.record)] as const] : [])));
    return (id) => here.get(id) ?? more.get(id);
  }, [here, found]);
}

export function useLines(node: Entry, { said, signs, outs }: { said: readonly Said[]; signs: ReadonlyMap<string, readonly Sign[]>; outs: readonly Shown[] }, laters: readonly Later[], inThread: boolean): readonly Line[] {
  const { me, now } = useClient();
  const { moment } = useWords();
  const answered = useAnswered(node.ref, said);
  const { items: users } = useList('users', {});
  const nameOf = (id: string) => users.find((one) => one.id === id)?.name ?? 'somebody';
  const quote = (id: string | undefined) => {
    const of = id === undefined ? undefined : answered(id);
    return of && { who: of.brought ? { name: of.brought.name, address: '' } : of.from, text: of.gone ? 'A deleted message' : inShort(of) };
  };
  return useMemo(() => [
    ...said.map((one): Line => (one.call && !one.gone ? { id: one.id, who: one.from, at: one.at, said: one, note: true, body: aboutCall(one.call, one.from, nameOf) } : {
      id: one.id, who: one.brought ? { name: one.brought.name, address: '' } : one.from, aside: one.brought && `from ${one.brought.service}, brought in by ${nameOf(one.from)}`, through: one.ai ? (one.through ?? 'AI') : undefined, at: one.at, said: one,
      body: one.gone ? <Text quiet>This message was deleted.</Text> : one.text, pinned: one.pinnedBy,
      under: !one.gone && one.options.length > 0 ? <PollIn node={node} said={one} /> : !one.gone && (one.files.length + one.attached.length > 0 || one.text.includes('](node:') || one.text.includes('://')) && <Carried node={node} said={one} />,
      edited: one.edited && !one.gone, loud: callsFor(one, me), answers: quote(one.answers), reactions: one.gone ? undefined : withThose(signs.get(one.id), one.brought),
      replies: !inThread && one.replies > 0 ? { count: one.replies, who: one.people.filter((id) => id !== one.from).slice(0, 3), last: one.lastAt ?? one.at } : undefined,
    })),
    ...outs.map((one): Line => ({ id: one.id, who: me, at: one.at, body: one.text, out: one, under: one.coming && <OnTheirWay all={one.coming} />, answers: quote(one.answers), state: one.state === 'sent' ? undefined : one.state })),
    ...laters.map((one): Line => ({
      id: `later-${one.id}`, who: me, through: one.through, at: one.at ?? now(), body: one.text, later: one, answers: quote(one.answers),
      under: one.files.length + one.attached.length > 0 && <><Carried node={node} said={{ ...one, attached: [] }} /><OnTheirWay all={one.attached.map(({ name, bytes = 0 }) => ({ name, bytes }))} /></>,
      state: one.at === null ? { tone: 'trouble', text: `Not sent. ${one.why ?? ''}` } : { tone: 'quiet', text: `Goes out ${moment(one.at)}` },
    })),
  ], [said, signs, outs, laters, answered, me, inThread, node, users, moment]);
}

/** What people here thought of it, after what people thought of it elsewhere. */
function withThose(here: readonly Sign[] | undefined, brought: Said['brought']): Message['reactions'] {
  if (!brought || brought.reactions.length === 0) return here;
  const left = new Map((here ?? []).map((one) => [one.sign, one]));
  const both = brought.reactions.map(({ emoji, count, names }) => {
    const mine = left.get(emoji);
    left.delete(emoji);
    return { sign: emoji, who: mine?.who ?? [], others: { count: Math.max(count, names.length), names } };
  });
  return [...both, ...left.values()];
}

/** The number of the last message that somebody saw, where the last line they saw
 * is something else, such as one of their own that goes out later. */
export function numberAt(lines: readonly Line[], id: string, of: (said: Said) => number | undefined): number | undefined {
  for (let i = lines.findIndex((one) => one.id === id); i >= 0; i--) {
    const said = lines[i]?.said;
    const n = said && of(said);
    if (n) return n;
  }
  return undefined;
}

export interface Doings {
  /** Asks for a moment. */
  when: (title: string, onPick: (at: number) => void) => void;
  moment: (at: number) => string;
  onReply?: ((said: Said) => void) | undefined;
  onEdit: (said: Said) => void;
  links: Links;
}

/** For the entries that ask for a moment. */
export function useWhen(): Pick<Doings, 'when' | 'moment'> {
  const client = useClient();
  const words = useWords();
  return useMemo(() => ({ moment: words.moment, when: (title, onPick) => askWhen({ title, words, now: client.now(), onPick }) }), [client, words]);
}

/** What can be done to a message, most used first. */
export function lineActs(client: Client, node: Entry, { onReply, onEdit, links, when, moment }: Doings): Acts<Line> {
  const { ref } = node;
  const box = outboxOf(client);
  // Nobody changes the words of somebody who is not here.
  const mine = (line: Line) => line.said?.from === client.me;
  const own = (line: Line) => mine(line) && line.said?.brought === undefined && line.said?.call === undefined;
  const there = (line: Line) => line.said !== undefined && !line.said.gone;
  const not = () => (node.level === 'read' ? 'Needs Write' : undefined);
  const copy = (text: string) => void copyText(text).then((worked) => say(worked ? 'Text copied' : 'This browser does not let us copy it'));
  const on = (does: (said: Said) => void) => ({ said }: Line) => { if (said) does(said); };
  const more = ({ thread, answers, files, attached }: Later) => ({ thread, answers, files, attached });
  const of = acts<Line>()('message', {
    now: { label: 'Send now', icon: SendHorizontal, fits: ({ later }) => later !== undefined, not, does: ({ later }) => { if (later) { box.send(ref, later.text, more(later)); doing.cancelLater(client, ref, later.id); } } },
    time: {
      label: 'Another time', icon: Clock, fits: ({ later }) => later !== undefined, not,
      does: ({ later }) => { if (later) when('Send later', (at) => { void box.later(ref, later.text, at, more(later)).then((it) => it.done).then(() => { doing.cancelLater(client, ref, later.id); say(`Goes out ${moment(at)}`); }, () => {}); }); },
    },
    never: { label: 'Do not send', icon: Undo2, fits: ({ later }) => later !== undefined, does: ({ later }) => { if (later) say('Not sent', doing.cancelLater(client, ref, later.id).undo); } },
    again: { label: 'Try again', icon: RotateCw, fits: ({ out }) => out?.state === 'failed', does: ({ id }) => box.again(ref, id) },
    drop: {
      label: ({ out }) => (out?.state === 'failed' ? 'Remove' : 'Do not send'), icon: Undo2, fits: ({ out }) => out !== undefined && out.state !== 'sent',
      does: ({ id, out }) => { box.drop(ref, id); say('Not sent', out && !out.coming ? () => { box.send(ref, out.text, { thread: out.thread, answers: out.answers, files: out.files, attached: out.attached }); } : undefined); },
    },
    reply: { label: 'Reply', icon: MessageSquare, fits: (line) => line.said !== undefined && onReply !== undefined, not, does: on((said) => onReply?.(said)) },
    edit: { label: 'Edit', icon: Pencil, fits: (line) => own(line) && there(line) && line.said?.options.length === 0, not, does: on(onEdit) },
    pin: { label: 'Pin', icon: Pin, fits: (line) => there(line) && line.said?.pinnedBy === undefined, not, does: on((said) => say('Pinned. It is in About, for everybody here', doing.pin(client, ref, said, true).undo)) },
    unpin: { label: 'Unpin', icon: PinOff, fits: (line) => there(line) && line.said?.pinnedBy !== undefined, not, does: on((said) => say('Not pinned any more', doing.pin(client, ref, said, false).undo)) },
    over: { label: 'Close the poll', icon: Lock, fits: (line) => there(line) && (line.said?.options.length ?? 0) > 0 && line.said?.closed === undefined && (mine(line) || node.level === 'admin'), not, does: on((said) => say('The poll is over', doing.closePoll(client, ref, said).undo)) },
    remind: { label: 'Remind me', icon: AlarmClock, fits: there, does: on((said) => when('Remind me', (at) => say(`You get a notice ${moment(at)}`, doing.remind(client, ref, said, at).undo))) },
    copy: { label: 'Copy text', icon: Copy, fits: (line) => line.out !== undefined || there(line), does: ({ said, out }) => copy(said?.text ?? out?.text ?? '') },
    link: { label: 'Copy link', icon: Link2, fits: (line) => line.said !== undefined, does: on((said) => links.copy(toRef(refToRecord(ref, 'message', said.id)))) },
    unread: { label: 'Mark as unread', icon: MailOpen, fits: (line) => line.said !== undefined, does: on((said) => { doing.markUnread(client, ref, said); say('It is new again when you come back'); }) },
    remove: {
      label: 'Delete', icon: Trash2, fits: (line) => there(line) && (mine(line) || node.level === 'admin'), not,
      does: on((said) => say('Message deleted', doing.remove(client, ref, said).undo)),
    },
  });
  return [of.again, of.drop, of.now, of.time, of.never, of.reply, of.edit, of.pin, of.unpin, of.over, of.remind, '-', of.copy, of.link, of.unread, '-', of.remove];
}

/** Whom somebody can call, offered after an `@`. */
export function usePeople(node: Entry): { ids: readonly string[]; suggest: (typed: string) => readonly Offer[] } {
  const { data } = useAsk('get_access', { ref: node.ref });
  const { me } = useClient();
  return useMemo(() => {
    const people = (data?.users ?? []).map((one) => one.user);
    const all: Offer[] = [
      ...people.filter((one) => one.id !== me).map((one) => ({ id: one.id, name: one.name, face: one.id, address: refOf(one.id), note: one.avatar ? 'AI' : undefined })),
      { id: 'everyone', name: 'everyone', note: people.length === 1 ? 'Only you' : `All ${people.length} people` },
      { id: 'here', name: 'here', note: 'Whoever is here now' },
    ];
    return { ids: people.map((one) => one.id), suggest: (typed) => all.filter((one) => one.name.toLowerCase().split(' ').some((word) => word.startsWith(typed.toLowerCase()))) };
  }, [data, me]);
}
