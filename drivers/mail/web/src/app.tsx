// The Mail app: every inbox somebody can open, together or one by one.

import { type AppScreen, go, replace, toApp, useKinds, useOfflineStrip } from '@node-black/app';
import { type Entry, nodeOf, partOf, refOf, useAskAll, useClient, useList, useRecords } from '@node-black/client';
import { Act, type Acts, ActMenu, Browse, Find, type LetterSize, Loading, Nothing, NotHere, Screen, Split, Strip, Tabs, type Thing, useWidth, useWords } from '@node-black/ui';
import { Mail, Pencil, Settings } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { talkActs } from './acts.ts';
import { askFolder, askLabels, askPerson, askTurn, askWhen, clockAt, soon } from './ask.tsx';
import { sort } from './do.ts';
import { Letters } from './letters.tsx';
import { type Folder, folderOf, type Letter, letterOf, namesOf, type Out, outOf, type Talk, talkOf } from './model.ts';
import { Outbox } from './outbox.tsx';
import { type Found, useLong } from './pages.ts';
import { useSearch } from './search.ts';
import { MailSettings } from './settings.tsx';
import { MORE, TABS, UNREAD, viewAt, viewOf } from './views.ts';
import { type Draft, draftOf, emptyDraft, Write } from './write.tsx';

/** `inbox/k29x/t4…`: the part of the mailbox, and the conversation that is
 * open. */
function readAt(at: string): { view: string; ref: string | undefined; thread: string | undefined } {
  const [view = 'inbox', node, thread] = at.split('/').filter(Boolean);
  return { view: view || 'inbox', ref: node && refOf(node), thread };
}

export default function MailApp({ at, open }: AppScreen) {
  const client = useClient();
  const words = useWords();
  const phone = useWidth() === 'phone';
  const offline = useOfflineStrip();
  const { kind } = useKinds();
  const { items: nodes, loading: finding, error } = useList('find', { kind: 'inbox' });
  const inboxes = useMemo(() => nodes.filter((one) => one.level !== null), [nodes]);
  const place = readAt(at);
  // One that somebody came for from the tree. It can also be a message in it.
  const came = open ? partOf(open) : undefined;
  const cameFor = open ? refOf(nodeOf(open)) : undefined;
  const [only, setOnly] = useState<string | undefined>(cameFor);
  useEffect(() => { if (cameFor) setOnly(cameFor); }, [cameFor]);
  const scope = useMemo(() => (only ? inboxes.filter((one) => one.ref === only) : inboxes), [inboxes, only]);

  const folderAnswers = useAskAll('query', scope.map((one) => ({ ref: one.ref, query: { kind: 'folder', limit: 500 } })));
  const folders = useMemo(() => folderAnswers.flatMap(({ data }, i) => (data?.items ?? []).map((one) => ({ inbox: scope[i] as Entry, folder: folderOf(one) }))), [folderAnswers, scope]);
  const own = useMemo(() => folders.filter(({ folder }) => folder.role === 'other').map(({ folder }) => folder), [folders]);
  const view = viewAt(place.view, own);
  const [text, setText] = useState('');
  const [on, setOn] = useState<Record<string, string>>({});
  const tests = useMemo(() => [...view.only, ...(on.is === 'unread' ? [UNREAD] : []), ...(on.has === 'files' ? [{ field: 'files', is: 'there' as const, value: null }] : []), ...(on.for ? [{ field: 'assigned', is: 'equal' as const, value: on.for === 'me' ? client.me : on.for }] : [])], [view, on, client.me]);
  const swipe = useSwipe(scope[0]);
  const long = useLong(scope, { kind: 'thread', only: tests, by: view.by, up: view.up ?? false });
  const search = useSearch(scope, text, on);
  const searching = text.trim() !== '';
  const talks = useMemo(() => (searching ? search.talks : long.found.map(({ inbox, record }: Found) => talkOf(inbox, record))), [searching, search.talks, long.found]);

  // The one that is open stays open after it was archived, until another is.
  const openIn = inboxes.find((one) => one.ref === place.ref);
  const { records: chosenRecords } = useRecords(openIn && place.thread ? openIn.ref : null, { kind: 'message', only: [{ field: 'thread', is: 'equal', value: place.thread ?? '' }], limit: 1 });
  const inList = talks.find((one) => one.inbox.ref === place.ref && one.id === place.thread);
  const [last, setLast] = useState<Talk | undefined>();
  useEffect(() => { if (inList) setLast(inList); }, [inList]);
  const chosen = inList ?? (last && last.id === place.thread && last.inbox.ref === place.ref ? last : openIn && place.thread && chosenRecords[0] ? madeUp(openIn, place.thread, letterOf(openIn, chosenRecords[0])) : undefined);

  const address = (to: string, talk?: Talk) => `${toApp('mail', talk ? `${to}/${talk.inbox.ref.replace('node:', '')}/${talk.id}` : to)}${only ? `?open=${encodeURIComponent(only)}` : ''}`;
  const show = (talk: Talk) => { (phone ? go : replace)(address(view.id, talk)); };
  // Somebody followed a link to one message or conversation.
  useEffect(() => {
    if (!came || came.kind !== 'record' || !cameFor) return;
    if (came.type === 'thread') replace(`${toApp('mail', `all/${nodeOf(cameFor)}/${came.id}`)}`);
    if (came.type === 'message') void client.ask('get_record', { ref: open ?? '' }).then(({ record }) => replace(toApp('mail', `all/${nodeOf(cameFor)}/${String(record.fields.thread)}`))).catch(() => {});
  }, [open]);

  const [writing, setWriting] = useState<Draft | null>(null);
  const [size, setSize] = useState<LetterSize>('corner');
  const begin = useCallback((draft: Draft, as: LetterSize) => { setSize(as); setWriting(draft); }, []);
  const to = scope.find((one) => one.level !== 'read');
  const write = () => {
    if (!to) return;
    void client.ask('query', { ref: to.ref, query: { kind: 'choices', limit: 1 } }).then(({ items }) => begin(emptyDraft(to, String(items[0]?.fields.signature ?? '')), 'corner')).catch(() => begin(emptyDraft(to), 'corner'));
  };
  const answer = useCallback((inbox: Entry, thread: string, letter: string, how: 'reply' | 'all' | 'forward') => {
    // The driver knows who an answer goes to, and from which address.
    void client.do('call', { ref: inbox.ref, action: 'answer', on: letter, input: { how } }).done.then(({ reply }) => {
      const { id, draft } = reply as { id: string; draft: Record<string, unknown> };
      begin(draftOf(inbox, id, draft, thread), 'under');
    }).catch(() => {});
  }, [client, begin]);
  const edit = useCallback((inbox: Entry, out: Out) => {
    void client.do('call', { ref: inbox.ref, action: 'edit', on: out.id, input: {} }).done.then(async ({ reply }) => {
      const { id } = reply as { id: string };
      const { record } = await client.ask('get_record', { ref: `${inbox.ref}#draft/${id}` });
      begin(draftOf(inbox, id, record.fields, out.thread), 'corner');
    }).catch(() => {});
  }, [client, begin]);

  const { items: users } = useList('users', {});
  const { items: lists } = useList('find', { shape: 'tasks' });
  const { items: calendars } = useList('find', { shape: 'events' });
  const all = useMemo(() => talkActs({
    client,
    answer: (talk) => {
      void client.ask('query', { ref: talk.inbox.ref, query: { kind: 'message', only: [{ field: 'thread', is: 'equal', value: talk.id }], sort: [{ field: 'at', down: true }], limit: 20 } }).then(({ items }) => {
        const letters = items.map((one) => letterOf(talk.inbox, one));
        const latest = letters.find((one) => !one.mine) ?? letters[0];
        if (latest) { show(talk); answer(talk.inbox, talk.id, latest.id, 'reply'); }
      }).catch(() => {});
    },
    snooze: (some) => askWhen({ title: 'Snooze', quick: soon(Date.now(), clockAt(words, Date.now())), onPick: (until) => sort(client, some, { action: 'snooze', input: { until }, says: `Back ${words.moment(until)}` }) }),
    move: (some) => askFolder({ client, talks: some, folders: foldersOf(some, folders) }),
    label: (some) => askLabels({ client, talks: some, folders: foldersOf(some, folders) }),
    assign: (some) => askPerson({ client, talks: some, people: users.map((one) => one.id) }),
    turn: (talk, into) => {
      void client.ask('query', { ref: talk.inbox.ref, query: { kind: 'message', only: [{ field: 'thread', is: 'equal', value: talk.id }], sort: [{ field: 'at', down: true }], limit: 1 } }).catch(() => ({ items: [] })).then(({ items }) => askTurn({
        client, talk, into, places: into === 'tasks' ? lists : calendars, start: clockAt(words, Date.now())(1, 9), letter: items[0] && `${talk.inbox.ref}#message/${items[0].id}`,
        shape: (id) => {
          const found = kind(id)?.provides.find((one) => one.shape === into);
          return found && { record: found.record, fields: found.fields };
        },
      }));
    },
  }), [client, words, folders, users, lists, calendars, kind, answer, view.id, only, phone]);

  const draw = useCallback((one: Talk): Thing => {
    const name = one.who.findLast((who) => who !== 'me') ?? one.who[0] ?? 'Nobody';
    const looks = one.assigned && users.find((user) => user.id === one.assigned)?.name;
    const when = one.snoozed !== undefined ? `back ${words.ago(one.snoozed)}` : words.ago(one.at);
    return {
      id: one.key, name: one.subject, note: `${namesOf(one)}, ${when}`, face: { name: name === 'me' ? one.inbox.name : name }, fresh: one.unread > 0,
      live: looks ? { tone: 'quiet', text: looks } : undefined,
    };
  }, [users, words]);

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
  if (inboxes.length === 0) return <Screen title="Mail" strip={offline}><Nothing title="No inbox yet" icon={Mail}>Make one in any folder with Add, and connect an address to it. One that somebody shares with you shows up here too.</Nothing></Screen>;
  if (place.view === 'settings') return <MailSettings inboxes={scope} back={address('inbox')} strip={offline} />;

  const unread = talks.filter((one) => one.unread > 0).length;
  const isTab = TABS.some((one) => one.id === view.id);
  const title = phone && chosen ? chosen.subject : view.name;
  const paper = writing && <Write key={writing.id} draft={writing} as={size} onSize={setSize} onClose={() => setWriting(null)} />;
  const under = writing && size === 'under' && chosen && writing.thread === chosen.id;
  return (
    <Screen<Talk>
      title={title} room="full" back={phone && chosen ? { to: address(view.id), name: view.name } : undefined}
      strip={<>{offline}<Troubles inboxes={scope} onSettings={() => go(address('settings'))} /><FromAI inboxes={scope} /></>}
      acts={chosen ? all.one : []} {...(chosen && { on: chosen })}
      tools={chosen && <>{all.one.filter((one) => one !== '-' && ['mail.archive', 'mail.snooze', 'mail.trash'].includes(one.id)).map((one) => one !== '-' && <Act key={one.id} quiet do={one} on={chosen} />)}</>}
      main={<Act main do={{ label: 'Write', icon: Pencil, keys: 'C', not: () => (to ? undefined : 'Needs Write'), does: write }} />}
    >
      <Split
        label="Conversations"
        list={(
          <>
            <Find
              label="Search mail" value={text} onFind={setText} on={only ? { ...on, in: only } : on}
              onFilter={(next) => { const { in: inbox, ...rest } = next; setOn(rest); setOnly(inbox); }}
              filters={[
                ...(inboxes.length > 1 ? [{ id: 'in', name: 'Inbox', options: inboxes.map((one) => ({ id: one.ref, name: one.name })) }] : []),
                { id: 'is', name: 'Is', options: [{ id: 'unread', name: 'Unread' }] }, { id: 'has', name: 'Has', options: [{ id: 'files', name: 'Files' }] }, { id: 'for', name: 'Handled by', options: [{ id: 'me', name: 'Me' }, ...users.filter((one) => one.id !== client.me).map((one) => ({ id: one.id, name: one.name }))] },
              ]}
            />
            {!searching && (
              <Tabs
                label="Mailbox" at={isTab ? view.id : 'more'} onGo={(id) => { if (id !== 'more') replace(address(id)); }}
                tabs={[...TABS.map((one) => ({ id: one.id, name: one.name, ...(one.id === view.id && view.id === 'inbox' && unread > 0 && { count: unread }) })), ...(isTab ? [] : [{ id: 'more', name: view.name }])]}
              />
            )}
            {!searching && <ActMenu label="More" about="More" acts={pickMore} on={undefined} />}
            {place.view === 'out' ? <Outbox inboxes={scope} onEdit={edit} onDraft={(inbox, record) => begin(draftOf(inbox, record.id, record.fields), 'corner')} /> : (searching ? search.loading : long.loading) && talks.length === 0 ? <Loading /> : talks.length === 0 ? (
              searching ? <Nothing title="Nothing found">Try fewer words, or a name.</Nothing> : <Nothing title={view.empty.title} icon={view.icon}>{view.empty.text}</Nothing>
            ) : (
              <Browse<Talk>
                label={view.name} lines={2} things={talks} draw={draw} group={(one) => words.heading(view.by === 'snoozed' ? (one.snoozed ?? one.at) : one.at)}
                acts={all.one} many={all.many} swipe={swipe}
                chosen={chosen?.key ?? null} onChoose={show} onOpen={show} onEnd={searching ? () => {} : long.bringMore}
              />
            )}
          </>
        )}
      >
        {chosen ? (
          <>
            <Letters key={chosen.key} talk={chosen} folders={foldersOf([chosen], folders)} onAnswer={(letter: Letter, how) => answer(chosen.inbox, chosen.id, letter.id, how)} onEdit={(out) => edit(chosen.inbox, out)} />
            {under && paper}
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
  const { ago } = useWords();
  const all = useAskAll('query', inboxes.map((one) => ({ ref: one.ref, query: { kind: 'outgoing', only: [{ field: 'state', is: 'equal' as const, value: 'waiting' }], limit: 50 } })));
  return (
    <>
      {all.flatMap(({ data }, i) => (data?.items ?? []).map(outOf).filter((one) => one.ai).map((one) => {
        const inbox = inboxes[i];
        return inbox && (
          <Strip
            key={one.id} tone="attention" title={`${one.through ?? one.rule ?? 'An AI'} sends "${one.subject}" ${ago(one.at)}.`}
            {...(inbox.level !== 'read' && { act: { label: 'Do not send', does: () => { client.do('call', { ref: inbox.ref, action: 'stop', on: one.id, input: {} }); } } })}
          >
            {inbox.level === 'read' ? 'Anyone with Write here can stop it.' : undefined}
          </Strip>
        );
      }))}
    </>
  );
}
