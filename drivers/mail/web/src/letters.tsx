// One conversation: its messages, what is on its way out, and answering.

import { callAction, useKinds } from '@node-black/app';
import { type Entry, refInto, useAsk, useClient, useGoing, useList, useRecords, useSignals } from '@node-black/client';
import { Act, type Action, ActRow, type Acts, Facts, Heading, List, Loading, type Message, size, Strip, Tag, Text, Thread, useWidth, useWords } from '@node-black/ui';
import { Ban, CalendarCheck, Download, Forward, Mail, MailX, Pencil, Reply, ReplyAll, RotateCw, Star, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { NO_ADDRESS } from './acts.ts';
import { sort } from './do.ts';
import { Notes } from './notes.tsx';
import { type FileIn, type Folder, type Letter, letterOf, type Out, outOf, personOf, type Talk } from './model.ts';
import { Framed } from './frame.tsx';
import { inWords, type Invite, type Moment, type Page } from './page.ts';

type Shown = Message & { letter?: Letter; out?: Out };

export function Letters({ talk, mute, folders, onAnswer, onEdit, writing }: { talk: Talk; mute: boolean; folders: readonly Folder[]; onAnswer: (letter: Letter, how: 'reply' | 'all' | 'forward') => void; onEdit: (out: Out) => void; writing: boolean }) {
  const client = useClient();
  const { moment } = useWords();
  const { inbox } = talk;
  const { online } = useGoing();
  const { records, loading } = useRecords(inbox.ref, { kind: 'message', only: [{ field: 'thread', is: 'equal', value: talk.id }], sort: [{ field: 'at' }], limit: 200 });
  const { records: outbox } = useRecords(inbox.ref, { kind: 'outgoing', only: [{ field: 'thread', is: 'equal', value: talk.id }], sort: [{ field: 'at' }], limit: 20 });
  const { items: users } = useList('avatars', {});
  const letters = useMemo(() => records.map((one) => letterOf(inbox, one)), [records, inbox]);
  const outs = useMemo(() => outbox.map(outOf), [outbox]);

  // Looking at it for a moment is reading it. Only for somebody who may say so,
  // because it is marked on the server, for everyone who shares the inbox.
  const unread = letters.some((one) => one.unread);
  useEffect(() => {
    if (!unread || inbox.level === 'read') return;
    const timer = setTimeout(() => sort(client, [talk], { action: 'read', says: '' }, true), 800);
    return () => clearTimeout(timer);
  }, [client, talk.key, unread, inbox.level]);

  const nameOfUser = (id: string | undefined) => users.find((one) => one.id === id)?.name ?? 'somebody';
  const can = inbox.level !== 'read';
  const letterActs = useMemo((): Acts<Shown> => {
    const on = (does: (letter: Letter) => void) => (one: Shown) => { if (one.letter) does(one.letter); };
    const isLetter = (one: Shown) => one.letter !== undefined;
    const call = (action: string) => (one: Shown) => { if (one.out) client.do('call', { ref: inbox.ref, action, on: one.out.id, input: {} }); };
    const not = () => (can ? undefined : 'Needs Write');
    const notSent = () => (mute ? NO_ADDRESS : not());
    return [
      { id: 'letter.reply', label: 'Reply', icon: Reply, fits: isLetter, not: notSent, does: on((letter) => onAnswer(letter, 'reply')) },
      { id: 'letter.all', label: 'Reply to all', icon: ReplyAll, fits: (one) => (one.letter ? one.letter.to.length + one.letter.cc.length > 1 : false), not: notSent, does: on((letter) => onAnswer(letter, 'all')) },
      { id: 'letter.forward', label: 'Forward', icon: Forward, fits: isLetter, not: notSent, does: on((letter) => onAnswer(letter, 'forward')) },
      '-',
      { id: 'letter.star', label: 'Star', icon: Star, fits: isLetter, on: (one) => one.letter?.starred ?? false, not, does: on((letter) => sort(client, [talk], letter.starred ? { action: 'unstar', only: letter.id, says: 'Star removed' } : { action: 'star', only: letter.id, says: 'Starred' })) },
      { id: 'letter.unread', label: 'Mark as unread', icon: Mail, fits: isLetter, not, does: on((letter) => sort(client, [talk], { action: 'unread', only: letter.id, says: 'Marked as unread' })) },
      { id: 'letter.file', label: 'Save as a file', icon: Download, fits: isLetter, does: on((letter) => { open(client.wire.address({ ref: refInto(inbox.ref, `${letter.id}/message.eml`) }, { download: true }), '_blank', 'noopener'); }) },
      { id: 'letter.trash', label: 'Move to trash', icon: Trash2, fits: isLetter, not, does: on((letter) => sort(client, [talk], { action: 'trash', only: letter.id, says: 'In the trash' })) },
      { id: 'out.stop', label: 'Do not send', icon: Ban, fits: (one) => one.out?.state === 'waiting', not, does: call('stop') },
      { id: 'out.edit', label: 'Change it', icon: Pencil, fits: (one) => one.out !== undefined && one.out.state !== 'sending', not, does: (one) => { if (one.out) onEdit(one.out); } },
      { id: 'out.again', label: 'Send again', icon: RotateCw, fits: (one) => one.out !== undefined && ['failed', 'unknown', 'stopped'].includes(one.out.state), not, does: call('retry') },
    ];
  }, [client, inbox, can, mute, talk, onAnswer, onEdit]);
  const quick = letterActs.filter((one): one is Action<Shown> => one !== '-' && ['letter.reply', 'out.stop'].includes(one.id));

  // A file can say anything, so each letter from one says who took it from there.
  const { records: sources } = useRecords(letters.some((one) => one.brought) ? inbox.ref : null, { kind: 'brought', limit: 100 });
  const sayBrought = (letter: Letter) => {
    const it = sources.find((one) => one.id === letter.brought)?.fields;
    return it ? <Text quiet small>{`Brought in from ${String(it.source)} by ${nameOfUser(typeof it.who === 'string' ? it.who : undefined)}. It was not received here.`}</Text> : null;
  };
  const messages = useMemo((): Shown[] => [
    ...letters.map((one): Shown => ({
      id: one.id, who: { name: one.name, address: one.from }, at: one.at, to: toWords(one), start: one.start, letter: one,
      body: <>{sayBrought(one)}<Body inbox={inbox} letter={one} /></>,
    })),
    ...outs.map((one): Shown => ({
      id: `out-${one.id}`, who: one.who ?? { name: one.rule ?? inbox.name }, at: one.at, to: one.to.map((each) => personOf(each).name).join(', '), start: one.text.slice(0, 160), out: one,
      ...(one.state === 'failed' ? { state: 'failed' as const } : one.state === 'sending' ? { state: 'sending' as const } : {}),
      body: <OutBody out={one} says={sayOut(one, moment, nameOfUser(one.who))} />,
    })),
  ], [letters, outs, inbox, users, moment, sources]);

  // Answering means the last one that somebody else wrote.
  const newest = messages.findLast((one) => one.letter && !one.letter.mine) ?? messages.findLast((one) => one.letter);
  if (loading && letters.length === 0) return <Loading as="page" />;
  const labels = folders.filter((one) => one.label && talk.labels.includes(one.id));
  return (
    <>
      <Heading name={talk.subject}>{(labels.length > 0 || talk.assigned) && <>{labels.map((one) => <Tag key={one.id}>{one.name}</Tag>)}{talk.assigned && <Tag>{`${nameOfUser(talk.assigned)} answers this`}</Tag>}</>}</Heading>
      {messages.length === 0 && !online && <Text quiet>There is no connection, and this was never opened on this device. It is here as soon as there is one.</Text>}
      <Replying inbox={inbox} thread={talk.id} />
      <Thread label={talk.subject} as="letters" messages={messages} acts={letterActs} quick={quick} />
      {!writing && newest && <ActRow>{letterActs.map((one) => one !== '-' && ['letter.reply', 'letter.all', 'letter.forward'].includes(one.id) && (one.fits?.(newest) ?? true) && <Act key={one.id} do={one} on={newest} />)}</ActRow>}
      {!writing && <Notes inbox={inbox} letters={letters} />}
    </>
  );
}

/** Who it went to. The address only where there is no name. */
const toWords = (letter: Letter): string => {
  const all = [...letter.to, ...letter.cc].map((one) => personOf(one).name);
  return all.length > 4 ? `${all.slice(0, 3).join(', ')} and ${all.length - 3} others` : all.join(', ');
};

/** What is going on with something in the outbox. */
export function sayOut(out: Out, moment: (at: number) => string, name: string): string {
  const by = out.ai ? (out.through ?? out.rule ?? name) : name;
  switch (out.state) {
    case 'waiting': return out.left && out.left.length > 0 ? `It reached the others. ${out.left.join(', ')} ${out.left.length === 1 ? 'does' : 'do'} not have it yet, and it is tried again ${moment(out.at)}. ${out.problem ?? ''}`.trim() : out.problem ? `It did not work yet, and is tried again ${moment(out.at)}. ${out.problem}` : out.ai ? `${by} wrote this. It goes out ${moment(out.at)}, unless somebody with Write stops it.` : `Goes out ${moment(out.at)}.`;
    case 'sending': return 'On its way.';
    case 'sent': return 'Sent.';
    case 'unknown': return `It is not known whether this went out. ${out.problem ?? ''} Ask, or send it again.`;
    case 'failed': return `This did not go out. ${out.problem ?? ''}`;
    case 'stopped': return `${out.ai ? `${by} wrote this. ` : ''}It does not go out until somebody sends it.`;
    default: {
      const never: never = out.state;
      return never;
    }
  }
}

function OutBody({ out, says }: { out: Out; says: string }) {
  return (
    <>
      <Strip tone={out.state === 'failed' || out.state === 'unknown' ? 'trouble' : out.ai && out.state === 'waiting' ? 'attention' : 'quiet'} title={says} />
      <Framed page={{ text: out.text }} label={out.subject} />
    </>
  );
}

/** Somebody else is writing an answer right now. */
function Replying({ inbox, thread }: { inbox: Entry; thread: string }) {
  const { items: users } = useList('avatars', {});
  const client = useClient();
  const [who, setWho] = useState<{ user: string; at: number } | null>(null);
  useSignals(inbox.ref, (signal) => {
    if (signal.message !== 'replying' || signal.values.thread !== thread) return;
    const user = signal.who.user?.id;
    if (user && user !== client.me) setWho({ user, at: Date.now() });
  });
  useEffect(() => {
    if (!who) return;
    const timer = setTimeout(() => setWho(null), 10_000);
    return () => clearTimeout(timer);
  }, [who]);
  const name = users.find((one) => one.id === who?.user)?.name;
  return name ? <Strip tone="attention" title={`${name} is writing an answer.`} /> : null;
}

/** The text of a message, and everything that came with it. */
function Body({ inbox, letter }: { inbox: Entry; letter: Letter }) {
  const client = useClient();
  const { kind } = useKinds();
  // A page can look different on a narrow screen.
  const width = useWidth() === 'phone' ? 400 : 700;
  const { data, error, loading } = useAsk('read', letter.tooBig ? null : { ref: refInto(inbox.ref, `${letter.id}/page-${width}.json`) });
  const sender = useAsk('query', { ref: inbox.ref, query: { kind: 'person', only: [{ field: 'email', is: 'equal', value: letter.from.toLowerCase() }], limit: 1 } }).data?.items[0];
  const [asked, setAsked] = useState(false);
  const page = useMemo((): Page | undefined => {
    if (!data?.text) return undefined;
    try {
      return JSON.parse(data.text) as Page;
    } catch {
      return undefined;
    }
  }, [data]);
  const pictures = asked || sender?.fields.pictures === true;
  const address = useCallback((path: string) => client.wire.address({ ref: refInto(inbox.ref, `${letter.id}/${path}`) }), [client, inbox.ref, letter.id]);
  const call = (action: string, input: Record<string, unknown>, on: string | null = letter.id) => client.do('call', { ref: inbox.ref, action, on, input });
  if (letter.tooBig) return <Text quiet>This message is too large to keep here. Its first words are all there is.</Text>;
  if (loading) return <Loading />;
  if (!page) return <><Text>{letter.start}</Text>{error && <Text quiet small>The rest could not be fetched: {error.message}</Text>}</>;
  return (
    <>
      {letter.doubt && letter.folders.includes('spam') && <Strip tone="attention" title={`${letter.doubt.replace(/\.$/, '')}. That is why it is among the spam.`} />}
      {page.warnings?.map((one, i) => <Strip key={i} tone="attention" title={inWords(one)} />)}
      {page.invite && <Invited invite={page.invite} onAnswer={(answer) => call('reply_invite', { answer })} can={inbox.level !== 'read'} />}
      <Framed page={page} label={letter.subject} address={address} outside={pictures} />
      {(page.outside ?? 0) > 0 && !pictures && (
        <ActRow>
          <Act plain do={{ label: 'Show pictures', does: () => setAsked(true) }} />
          <Act plain do={{ label: `Always for ${letter.name}`, does: () => { setAsked(true); call('sender', { email: letter.from, pictures: true }, null); } }} />
        </ActRow>
      )}
      {letter.files.length > 0 && <Files inbox={inbox} letter={letter} />}
      {page.unsubscribe && letter.bulk && (
        <Act
          plain do={{
            label: 'Unsubscribe', icon: MailX, does: () => {
              if (page.unsubscribe?.how === 'page' && page.unsubscribe.page) { open(page.unsubscribe.page, '_blank', 'noopener'); return; }
              const manifest = kind(inbox.kind);
              const action = manifest?.actions.find((one) => one.id === 'unsubscribe');
              if (manifest && action) callAction({ client, kind: manifest, action, node: inbox, on: letter.id });
            },
          }}
        />
      )}
    </>
  );
}

function Files({ inbox, letter }: { inbox: Entry; letter: Letter }) {
  const client = useClient();
  const address = (one: FileIn) => client.wire.address({ ref: refInto(inbox.ref, `${letter.id}/${one.index}-${one.name}`) });
  return (
    <List
      label="Files" onOpen={(one) => one.does()}
      rows={letter.files.map((one) => ({
        id: String(one.index), name: one.name, note: size(one.bytes), ...(one.media.startsWith('image/') ? { picture: address(one) } : { icon: Download }),
        does: () => { open(address(one), '_blank', 'noopener'); },
      }))}
    />
  );
}

/** A moment from a calendar file. One with a place is said as it is there. */
export function sayMoment(moment: Moment, words: { moment: (at: number) => string; day: (at: number) => string; fromDate: (date: string) => number | null }): string {
  if (!moment) return '';
  if ('at' in moment) return words.moment(moment.at);
  if ('day' in moment) return words.day(words.fromDate(moment.day) ?? 0);
  const [date = '', time = ''] = moment.clock.split('T');
  const day = words.fromDate(date);
  return `${day === null ? date : words.day(day)}, ${time.slice(0, 5)}`;
}

/** Whose clock that is, if it is not the one here: `New York time`. */
const zoneOf = (moment: Moment, here: string): string => (moment && 'clock' in moment && moment.zone && moment.zone !== here ? `, ${moment.zone.split('/').at(-1)?.replaceAll('_', ' ')} time` : '');

/** From when to when. The day is said once if it is the same. */
export function saySpan(start: Moment, end: Moment, words: Parameters<typeof sayMoment>[1], here = Intl.DateTimeFormat().resolvedOptions().timeZone): string {
  const [from, to] = [sayMoment(start, words), sayMoment(end, words)];
  const [first, last] = [zoneOf(start, here), zoneOf(end, here)];
  if (!to || to === from) return `${from}${first}`;
  if (first !== last) return `${from}${first} to ${to}${last}`;
  const day = from.slice(0, from.indexOf(','));
  return `${from.includes(',') && to.startsWith(`${day}, `) ? `${from} to ${to.slice(day.length + 2)}` : `${from} to ${to}`}${last}`;
}

function Invited({ invite, onAnswer, can }: { invite: Invite; onAnswer: (answer: 'yes' | 'maybe' | 'no') => void; can: boolean }) {
  const words = useWords();
  const [said, setSaid] = useState<string | null>(null);
  const answer = (id: 'yes' | 'maybe' | 'no', label: string): Omit<Action, 'id'> => ({ label, ...(id === 'yes' && { icon: CalendarCheck }), not: () => (can ? undefined : 'Needs Write'), does: () => { setSaid(label); onAnswer(id); } });
  const when = saySpan(invite.start, invite.end, words);
  return (
    <>
      <Facts
        facts={[
          { name: invite.method === 'CANCEL' ? 'Called off' : invite.method === 'REPLY' ? 'Answer to' : 'Invitation', value: invite.title ?? 'No title' },
          ...(when ? [{ name: 'When', value: when }] : []),
          ...(invite.place ? [{ name: 'Where', value: invite.place }] : []),
          ...(invite.from ? [{ name: 'From', value: invite.from.name ?? invite.from.address }] : []),
          ...(invite.who.length > 0 ? [{ name: 'With', value: invite.who.slice(0, 8).map((one) => one.name ?? one.address).join(', ') }] : []),
        ]}
      />
      {invite.method === 'REQUEST' && (said ? <Text quiet>You said: {said}</Text> : <ActRow><Act do={answer('yes', 'Accept')} /><Act do={answer('maybe', 'Maybe')} /><Act do={answer('no', 'Decline')} /></ActRow>)}
    </>
  );
}
