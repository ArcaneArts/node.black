// The Mail app: every inbox somebody can open, together or one by one.

import { type AppScreen, go, replace, toApp, useBeingAt, useEverywhere, useLinks, useOfflineStrip, useRoute, withQuery, readTyped, type Typed, useChoices, writeTyped } from '@node-black/app';
import { type Entry, newId, nodeOf, partOf, refOf, Unreachable, useAskAll, useClient, useList, useRecords } from '@node-black/client';
import { Act, ActRow, type Action, type Acts, Browse, Find, type LetterSize, Loading, Nothing, NotHere, openMenu, Screen, Split, Strip, Tabs, type Thing, useWidth, useWords } from '@node-black/ui';
import { Globe, Mail, Pencil, Plus, Settings } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { NO_ADDRESS, talkActs } from './acts.ts';
import { answerHere } from './answer.ts';
import { askFolder, askLabels, askPerson, askTurn, askWhen } from './ask.tsx';
import { askAddress } from './connect.tsx';
import { sort } from './do.ts';
import { Letters } from './letters.tsx';
import { type Folder, folderOf, type Letter, letterOf, namesOf, type Out, outOf, type Talk, talkOf } from './model.ts';
import { Outbox } from './outbox.tsx';
import { type Found, useLong } from './pages.ts';
import { useSearch } from './search.ts';
import { isOwn, sendersOf, writesFrom } from './senders.ts';
import { MailSettings } from './settings.tsx';
import { MORE, TABS, UNREAD, viewAt, viewOf } from './views.ts';
import { hourOf, soon } from './when.ts';
import { type Draft, draftOf, emptyDraft, Write } from './write.tsx';

const HAS_FILE = 'has:file';

/** `inbox/k29x/t4…`: the part of the mailbox, and the conversation that is
 * open. */
function readAt(at: string): { view: string; ref: string | undefined; thread: string | undefined } {
  const [view = 'inbox', node, thread] = at.split('/').filter(Boolean);
  return { view: view || 'inbox', ref: node && refOf(node), thread };
}

export default function MailApp({ at, open }: AppScreen) {
  const client = useClient();
  const links = useLinks();
  const words = useWords();
  const phone = useWidth() === 'phone';
  const offline = useOfflineStrip();
  const { items: nodes, loading: finding, error } = useList('find', { kind: 'inbox' });
  const inboxes = useMemo(() => nodes.filter((one) => one.level !== null), [nodes]);
  const place = readAt(at);
  // One that somebody came for from the tree. It can also be a message in it.
  const came = open ? partOf(open) : undefined;
  const cameFor = open ? refOf(nodeOf(open)) : undefined;
  // One alone is in the address, so the sidebar and Back know it too.
  const only = cameFor;
  const scope = useMemo(() => (only ? inboxes.filter((one) => one.ref === only) : inboxes), [inboxes, only]);

  const folderAnswers = useAskAll('query', scope.map((one) => ({ ref: one.ref, query: { kind: 'folder', limit: 500 } })));
  const folders = useMemo(() => folderAnswers.flatMap(({ data }, i) => (data?.items ?? []).map((one) => ({ inbox: scope[i] as Entry, folder: folderOf(one) }))), [folderAnswers, scope]);
  const own = useMemo(() => folders.filter(({ folder }) => folder.role === 'other').map(({ folder }) => folder), [folders]);
  const view = viewAt(place.view, own);
  const [text, setText] = useState('');
  const phrase = (all: Readonly<Record<string, string>>): Typed => ({ words: text, on: { ...(all.from && { from: all.from }), ...(all.when && { when: all.when }), ...(all.has && { has: all.has }) } });
  const [on, setOn] = useState<Record<string, string>>({});
  const tests = useMemo(() => [...view.only, ...(on.is === 'unread' ? [UNREAD] : []), ...(on.has === HAS_FILE ? [{ field: 'files', is: 'there' as const, value: null }] : []), ...(on.for ? [{ field: 'assigned', is: 'equal' as const, value: on.for === 'me' ? client.me : on.for }] : [])], [view, on, client.me]);
  const swipe = useSwipe(scope[0]);
  const long = useLong(scope, { kind: 'thread', only: tests, by: view.by, up: view.up ?? false });
  // Only what comes with a file is asked for without a search, so it has all.
  const searching = text.trim() !== '' || on.from !== undefined || on.when !== undefined || (on.has !== undefined && on.has !== HAS_FILE);
  const search = useSearch(scope, searching ? writeTyped(phrase(on)) : '', { unread: on.is === 'unread', assigned: on.for === 'me' ? client.me : on.for });
  const narrow = useCallback((to: { on?: Typed['on'] }) => setOn((was) => ({ ...was, ...to.on })), []);
  const choices = useChoices({ on: phrase(on).on, under: null }, narrow);
  const shared = (id: string) => choices.filters.filter((one) => one.id === id);
  const talks = useMemo(() => (searching ? search.talks : long.found.map(({ inbox, record }: Found) => talkOf(inbox, record))), [searching, search.talks, long.found]);

  // The one that is open stays open after it was archived, until another is.
  const openIn = inboxes.find((one) => one.ref === place.ref);
  useBeingAt(openIn?.ref ?? (scope.length === 1 ? (scope[0]?.ref ?? null) : null));
  const { records: chosenRecords } = useRecords(openIn && place.thread ? openIn.ref : null, { kind: 'message', only: [{ field: 'thread', is: 'equal', value: place.thread ?? '' }], limit: 1 });
  const inList = talks.find((one) => one.inbox.ref === place.ref && one.id === place.thread);
  const [last, setLast] = useState<Talk | undefined>();
  useEffect(() => { if (inList) setLast(inList); }, [inList]);
  const chosen = inList ?? (last && last.id === place.thread && last.inbox.ref === place.ref ? last : openIn && place.thread && chosenRecords[0] ? madeUp(openIn, place.thread, letterOf(openIn, chosenRecords[0])) : undefined);

  const inOne = (to: string, inbox: string | undefined) => `${toApp('mail', to)}${inbox ? `?open=${encodeURIComponent(inbox)}` : ''}`;
  const address = (to: string, talk?: Talk) => inOne(talk ? `${to}/${talk.inbox.ref.replace('node:', '')}/${talk.id}` : to, only);
  const show = (talk: Talk) => { (phone ? go : replace)(address(view.id, talk)); };
  // Somebody followed a link to one message or conversation.
  useEffect(() => {
    if (!came || came.kind !== 'record' || !cameFor) return;
    if (came.type === 'thread') replace(inOne(`all/${nodeOf(cameFor)}/${came.id}`, cameFor));
    if (came.type !== 'message') return;
    // Whoever has gone on by then stays where they are.
    let gone = false;
    client.ask('get_record', { ref: open ?? '' }).then(({ record }) => { if (!gone) replace(inOne(`all/${nodeOf(cameFor)}/${String(record.fields.thread)}`, cameFor)); }, () => {});
    return () => { gone = true; };
  }, [open]);

  const [writing, setWriting] = useState<Draft | null>(null);
  const [size, setSize] = useState<LetterSize>('corner');
  const begin = useCallback((draft: Draft, as: LetterSize) => { setSize(as); setWriting(draft); }, []);
  // Known before they are needed, for writing without a connection.
  const identities = useAskAll('query', inboxes.map((one) => ({ ref: one.ref, query: { kind: 'identity', limit: 50 } })));
  const given = useAskAll('query', inboxes.map((one) => ({ ref: one.ref, query: { kind: 'choices', limit: 1 } })));
  const senders = useMemo(() => inboxes.flatMap((one, i) => sendersOf(one, identities[i]?.data?.items ?? [], given[i]?.data?.items[0])), [inboxes, identities, given]);
  const home = refOf(client.me);
  // One that only keeps what was brought in has no address.
  const mute = useMemo(() => new Set(inboxes.filter((_, i) => identities[i]?.data?.items.length === 0).map((one) => one.ref)), [inboxes, identities]);
  const to = writesFrom(scope.filter((one) => !mute.has(one.ref)), home);
  const write = () => { if (to) begin(emptyDraft(to, senders.find((one) => one.inbox.ref === to.ref)?.signature), 'corner'); };
  // `?new` is what a phone offers when somebody holds the icon of the app. It
  // waits for the signature, which cannot be added later.
  const { query } = useRoute();
  const begins = query.has('new') && !finding && !identities.some((one) => one.loading) && !given.some((one) => one.loading);
  useEffect(() => {
    if (!begins) return;
    replace(withQuery(new URLSearchParams(location.search), { new: null }));
    write();
  }, [begins]);
  const answer = useCallback((inbox: Entry, thread: string, letter: Letter, how: 'reply' | 'all' | 'forward') => {
    // The driver knows who an answer goes to, and from which address.
    const here = () => {
      const own = senders.filter((one) => one.inbox.ref === inbox.ref);
      begin({ ...draftOf(inbox, newId(), answerHere(letter, how, own), thread), fresh: true }, 'under');
    };
    if (!client.wire.online.get()) { here(); return; }
    client.do('call', { ref: inbox.ref, action: 'answer', on: letter.id, input: { how } }).done.then(({ reply }) => {
      const { id, draft } = reply as { id: string; draft: Record<string, unknown> };
      begin(draftOf(inbox, id, draft, thread), 'under');
    }).catch((e) => { if (e instanceof Unreachable) here(); });
  }, [client, begin, senders]);
  const edit = useCallback((inbox: Entry, out: Out) => {
    void client.do('call', { ref: inbox.ref, action: 'edit', on: out.id, input: {} }).done.then(async ({ reply }) => {
      const { id } = reply as { id: string };
      const { record } = await client.ask('get_record', { ref: `${inbox.ref}#draft/${id}` });
      begin(draftOf(inbox, id, record.fields, out.thread), 'corner');
    }).catch(() => {});
  }, [client, begin]);

  const { items: users } = useList('avatars', {});
  const { items: lists } = useList('find', { shape: 'tasks' });
  const { items: calendars } = useList('find', { shape: 'events' });
  const all = useMemo(() => talkActs({
    client, links, mute,
    answer: (talk) => {
      void client.ask('query', { ref: talk.inbox.ref, query: { kind: 'message', only: [{ field: 'thread', is: 'equal', value: talk.id }], sort: [{ field: 'at', down: true }], limit: 20 } }).then(({ items }) => {
        const letters = items.map((one) => letterOf(talk.inbox, one));
        const latest = letters.find((one) => !one.mine) ?? letters[0];
        if (latest) { show(talk); answer(talk.inbox, talk.id, latest, 'reply'); }
      }).catch(() => {});
    },
    snooze: (some) => askWhen({ title: 'Snooze', quick: soon(words, client.now()), onPick: (until) => sort(client, some, { action: 'snooze', input: { until }, says: `Back ${words.moment(until)}` }) }),
    move: (some) => askFolder({ client, talks: some, folders: foldersOf(some, folders) }),
    label: (some) => askLabels({ client, talks: some, folders: foldersOf(some, folders) }),
    assign: (some) => askPerson({ client, talks: some }),
    turn: (talk, into) => {
      void client.ask('query', { ref: talk.inbox.ref, query: { kind: 'message', only: [{ field: 'thread', is: 'equal', value: talk.id }], sort: [{ field: 'at', down: true }], limit: 1 } }).catch(() => ({ items: [] })).then(({ items }) => askTurn({
        client, talk, into, places: into === 'tasks' ? lists : calendars, start: hourOf(words, client.now(), 1, 9), letter: items[0] && `${talk.inbox.ref}#message/${items[0].id}`,
      }));
    },
  }), [client, words, folders, users, lists, calendars, answer, view.id, only, phone, mute]);

  // Your own inbox needs no name. A shared one among several does.
  const named = useMemo(() => new Set(scope.length < 2 ? [] : scope.filter((one, _, all) => !isOwn(one, home) || all.filter((other) => isOwn(other, home)).length > 1).map((one) => one.ref)), [scope, home]);
  const draw = useCallback((one: Talk): Thing => {
    const name = one.who.findLast((who) => who !== 'me') ?? one.who[0] ?? 'Nobody';
    const looks = one.assigned && users.find((user) => user.id === one.assigned)?.name;
    const when = one.snoozed !== undefined ? `back ${words.ago(one.snoozed)}` : words.ago(one.at);
    return {
      id: one.key, name: one.subject, start: one.start, note: `${named.has(one.inbox.ref) ? `${one.inbox.name}: ` : ''}${namesOf(one)}, ${when}${looks ? `, for ${looks}` : ''}`, face: { name: name === 'me' ? one.inbox.name : name }, fresh: one.unread > 0,
    };
  }, [users, words, named]);

  // In an app of its own there is no other search than this one.
  const lookIn = useEverywhere();
  const everywhere = lookIn && searching ? { label: 'Look everywhere', icon: Globe, does: () => lookIn(writeTyped(phrase(on))) } : null;
  // Pulling the list asks the mail servers, and does not wait for the next round.
  // Whoever may only read cannot, and sees what is here.
  const pull = () => Promise.allSettled([client.lookAgain(), ...scope.filter((one) => one.level !== 'read').map((one) => client.do('call', { ref: one.ref, action: 'check_now', input: {} }, { quiet: true }).done)]);

  const settings = { id: 'mail.settings', label: 'Mail settings', icon: Settings, does: () => go(address('settings')) };
  const pickMore: Acts = [
    ...MORE.map((one) => ({ id: `view.${one.id}`, label: one.name, icon: one.icon, does: () => replace(address(one.id)) })),
    { id: 'view.out', label: 'On its way out', icon: Mail, does: () => replace(address('out')) },
    ...(own.length > 0 ? ['-' as const] : []),
    ...own.map((folder) => { const one = viewOf(folder); return { id: `view.${folder.id}`, label: one.name, icon: one.icon, does: () => replace(address(one.id)) }; }),
    '-', settings,
  ];

  if (finding && nodes.length === 0) return <Screen title="Mail" strip={offline}><Loading /></Screen>;
  if (error && nodes.length === 0) return <Screen title="Mail" strip={offline}><NotHere name="Mail" /></Screen>;
  if (inboxes.length === 0) return <Screen title="Mail" strip={offline}><Nothing title="No inbox yet" icon={Mail} act={{ label: 'Make an inbox', icon: Plus, does: () => askAddress({}) }}>With a new address on a domain of yours, or with one you have elsewhere. One that somebody shares with you shows up here too.</Nothing></Screen>;
  if (place.view === 'settings') return <MailSettings inboxes={scope} back={address('inbox')} strip={offline} />;

  const unread = talks.filter((one) => one.unread > 0).length;
  const isTab = TABS.some((one) => one.id === view.id);
  const title = place.view === 'out' ? 'On its way' : view.name;
  const paper = writing && <Write key={writing.id} draft={writing} senders={senders} as={size} onSize={setSize} onClose={() => setWriting(null)} />;
  const reply = all.one.find((one): one is Action<Talk> => one !== '-' && one.id === 'mail.answer') as Action<Talk>;
  const under = writing && size === 'under' && chosen && writing.thread === chosen.id;
  return (
    <Screen<Talk>
      title={title} room="full" back={phone && chosen ? { to: address(view.id), name: view.name } : undefined}
      strip={<>{offline}<Troubles inboxes={scope} onSettings={() => go(address('settings'))} /><FromAI inboxes={scope} /></>}
      acts={chosen ? all.one : []} {...(chosen && { on: chosen })}
      tools={chosen && <>{all.one.filter((one) => one !== '-' && ['mail.archive', 'mail.snooze', 'mail.trash'].includes(one.id)).map((one) => one !== '-' && <Act key={one.id} quiet do={one} on={chosen} />)}</>}
      main={phone && chosen ? <Act main do={reply} on={chosen} /> : <Act main do={{ label: 'Write', icon: Pencil, keys: 'C', not: () => (to ? undefined : scope.some((one) => mute.has(one.ref)) ? NO_ADDRESS : 'Needs Write'), does: write }} />}
    >
      <Split
        label="Conversations" pull={pull}
        list={(
          <>
            <Find
              label="Search mail" value={text}
              onFind={(typing) => {
                const { words: left, on: { kind: _, in: __, ...more } } = readTyped(typing, { typing: true });
                if (Object.keys(more).length === 0) return setText(typing);
                setText(left);
                setOn({ ...on, ...more });
              }}
              on={only ? { ...on, in: only } : on}
              onFilter={(next) => { const { in: inbox, ...rest } = next; setOn(rest); if (inbox !== only) (phone ? replace : go)(inOne(view.id.startsWith('in:') ? '' : view.id, inbox)); }}
              filters={[
                ...(inboxes.length > 1 ? [{ id: 'in', name: 'Inbox', options: inboxes.map((one) => ({ id: one.ref, name: one.name })) }] : []),
                ...shared('from'), ...shared('when'), { id: 'is', name: 'Is', options: [{ id: 'unread', name: 'Unread' }] }, ...shared('has'), { id: 'for', name: 'Handled by', options: [{ id: 'me', name: 'Me' }, ...users.filter((one) => one.id !== client.me).map((one) => ({ id: one.id, name: one.name }))] },
              ]}
            />
            {!searching && (
              <Tabs
                label="Mailbox" at={isTab && place.view !== 'out' ? view.id : 'more'} onGo={(id) => { if (id === 'more') openMore(pickMore); else replace(address(id)); }}
                tabs={[...TABS.map((one) => ({ id: one.id, name: one.name, ...(one.id === view.id && view.id === 'inbox' && unread > 0 && { count: unread }) })), { id: 'more', name: place.view === 'out' ? 'On its way' : isTab ? 'More' : view.name }]}
              />
            )}
            {place.view === 'out' ? <Outbox inboxes={scope} onEdit={edit} onDraft={(inbox, record) => begin(draftOf(inbox, record.id, record.fields), 'corner')} /> : (searching ? search.loading : long.loading) && talks.length === 0 ? <Loading /> : talks.length === 0 ? (
              searching ? <Nothing title="Nothing found" {...(everywhere && { act: everywhere })}>Try fewer words, or a name.</Nothing> : <Nothing title={view.empty.title} icon={view.icon}>{view.empty.text}</Nothing>
            ) : (
              <Browse<Talk>
                label={view.name} lines={3} things={talks} draw={draw} group={(one) => words.heading(view.by === 'snoozed' ? (one.snoozed ?? one.at) : one.at)}
                acts={all.one} many={all.many} swipe={swipe}
                chosen={chosen?.key ?? null} {...(!phone && { onChoose: show })} onOpen={phone ? show : () => {}} onEnd={searching ? () => {} : long.bringMore}
              />
            )}
            {everywhere && talks.length > 0 && <ActRow><Act do={everywhere} /></ActRow>}
          </>
        )}
      >
        {chosen ? (
          <>
            <Letters key={chosen.key} talk={chosen} mute={mute.has(chosen.inbox.ref)} folders={foldersOf([chosen], folders)} onAnswer={(letter: Letter, how) => answer(chosen.inbox, chosen.id, letter, how)} onEdit={(out) => edit(chosen.inbox, out)} writing={under === true} />
            {under ? paper : null}
          </>
        ) : null}
      </Split>
      {!under && paper}
    </Screen>
  );
}

/** The folders of the inbox that all of these are in. */
const foldersOf = (talks: readonly Talk[], all: readonly { inbox: Entry; folder: Folder }[]): Folder[] => all.filter(({ inbox }) => talks.every((one) => one.inbox.ref === inbox.ref)).map(({ folder }) => folder);

/** A conversation that is open and in no list, known from one of its messages. */
const madeUp = (inbox: Entry, id: string, letter: Letter): Talk => ({
  key: `${inbox.ref}#${id}`, id, inbox, subject: letter.subject, who: [letter.name], at: letter.at, start: letter.start, count: 1, unread: 0, starred: false, files: 0,
  folders: letter.folders, labels: letter.labels, assigned: undefined, snoozed: undefined, waiting: undefined, muted: false, record: { kind: 'thread', id, fields: {} },
});

/** Opens the rest of the mailbox under its tab, which is the last one. */
function openMore(acts: Acts): void {
  const box = [...document.querySelectorAll('[role=tablist][aria-label=Mailbox] [role=tab]')].at(-1)?.getBoundingClientRect();
  openMenu({ at: { x: box?.left ?? 0, y: (box?.bottom ?? 0) + 6 }, about: 'More', acts, on: undefined });
}

/** The time, again every second while something counts down. */
function useSeconds(on: boolean): number {
  const client = useClient();
  const [now, setNow] = useState(() => client.now());
  useEffect(() => {
    if (!on) return;
    setNow(client.now());
    const timer = setInterval(() => setNow(client.now()), 1000);
    return () => clearInterval(timer);
  }, [client, on]);
  return now;
}

/** What a finger does that swipes a row, as this person chose. */
function useSwipe(inbox: Entry | undefined): { left?: string; right?: string } {
  const { records } = useRecords(inbox?.ref ?? null, { kind: 'choices', limit: 1 });
  const of = (field: string, usual: string): string | undefined => {
    const chosen = records[0]?.fields[field] ?? usual;
    return chosen === 'none' ? undefined : `mail.${String(chosen)}`;
  };
  const [left, right] = [of('left', 'archive'), of('right', 'read')];
  return useMemo(() => ({ ...(left && { left }), ...(right && { right }) }), [left, right]);
}

/** Inboxes that do not work, or are still fetching. */
function Troubles({ inboxes, onSettings }: { inboxes: readonly Entry[]; onSettings: () => void }) {
  const all = useAskAll('get_status', inboxes.map((one) => ({ ref: one.ref })));
  return (
    <>
      {all.map(({ data }, i) => {
        const inbox = inboxes[i];
        const health = data?.health;
        if (!inbox || !health || health === 'fine') return null;
        if ('working' in health) return <Strip key={inbox.ref} tone="quiet" title={`${inbox.name}: ${health.working.what}.`} />;
        return <Strip key={inbox.ref} tone="trouble" title={`${inbox.name}: ${health.stuck.why}`} act={{ label: 'Set up', does: onSettings }} />;
      })}
    </>
  );
}

/** Mail an AI wrote that is about to go out, and the way to stop it. */
function FromAI({ inboxes }: { inboxes: readonly Entry[] }) {
  const client = useClient();
  const { moment } = useWords();
  const all = useAskAll('query', inboxes.map((one) => ({ ref: one.ref, query: { kind: 'outgoing', only: [{ field: 'state', is: 'equal' as const, value: 'waiting' }], limit: 50 } })));
  const going = all.flatMap(({ data }, i) => (data?.items ?? []).map(outOf).filter((one) => one.ai).map((one) => ({ one, inbox: inboxes[i] })));
  const now = useSeconds(going.length > 0);
  const when = (at: number) => { const left = Math.max(0, Math.ceil((at - now) / 1000)); return left > 120 ? moment(at) : left === 0 ? 'now' : `in ${left} s`; };
  return (
    <>
      {going.map(({ one, inbox }) => {
        return inbox && (
          <Strip
            key={one.id} tone="attention" title={`${one.through ?? one.rule ?? 'An AI'} sends "${one.subject}" ${when(one.at)}.`}
            {...(inbox.level !== 'read' && { act: { label: 'Do not send', does: () => { client.do('call', { ref: inbox.ref, action: 'stop', on: one.id, input: {} }); } } })}
          >
            {inbox.level === 'read' ? 'Anyone with Write here can stop it.' : undefined}
          </Strip>
        );
      })}
    </>
  );
}
