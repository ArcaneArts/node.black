// The Chat app: every channel and conversation somebody can open, wherever it
// is, with what is new first.

import { type AppScreen, go, replace, toApp, useAddress, useCalls, useKinds, useMe, useNodeActs, useOfflineStrip, useRoute, useSetup, withQuery } from '@node-black/app';
import { type Action, Act, ActMenu, type Acts, acts, Browse, Dialog, Form, type Lead, Loading, Nothing, NotHere, say, Screen, show, Split, type Thing, useOffer, useWidth, useWords } from '@node-black/ui';
import { type Entry, nodeOf, type Part, partOf, refOf, refToRecord, useAskAll, useClient, useGoing, useList, useNode } from '@node-black/client';
import { ArrowDown, ArrowUp, BellOff, CheckCheck, ChevronsDown, ChevronsUp, Folder, Lock, MessagesSquare, Pencil, Plus, Rows3, UsersRound } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { askChannel, askWhere, askWhom } from './begin.tsx';
import Channel from './channel.tsx';
import * as doing from './doing.ts';
import { giveTo, taken } from './given.ts';
import { inFull, isNew, type Listed, listOf, moved, NEW, nextTo, rankOf, sectionsOf, type Talk, talkOf } from './list.ts';
import { inShort, LAST, readSaid } from './model.ts';

const HOME = { to: toApp('chat'), name: 'Chat' };
const toTalk = (ref: string, message?: string): string => toApp('chat', message ? `${nodeOf(ref)}/${message}` : nodeOf(ref));

/** All of one kind. The list needs every one to say what is new. */
function useEvery(kind: string) {
  const all = useList('find', { kind });
  const { more, loading, bringMore } = all;
  useEffect(() => { if (more && !loading) bringMore(); }, [more, loading, bringMore]);
  return all;
}

function useTalks() {
  const { me } = useClient();
  const channels = useEvery('channel');
  const directs = useEvery('direct');
  const { items: users } = useList('avatars', {});
  const nodes = useMemo(() => [...channels.items, ...directs.items].filter((one) => one.level !== null), [channels.items, directs.items]);
  const abouts = useAskAll('get_record', nodes.map(({ ref }) => ({ ref: refToRecord(ref, 'about', 'about') })));
  const statuses = useAskAll('get_status', nodes.map(({ ref }) => ({ ref })));
  const nameOf = useCallback((id: string) => users.find((one) => one.id === id)?.name ?? 'Somebody', [users]);
  const talks = useMemo(() => inFull(nodes.map((node, i) => talkOf(node, abouts[i]?.data?.record, statuses[i]?.data, me, nameOf))), [nodes, abouts, statuses, me, nameOf]);
  return { talks, nameOf, users, loading: talks.length === 0 && (channels.loading || directs.loading), error: talks.length === 0 ? (channels.error ?? directs.error) : undefined };
}

/** In an app of its own: read what is new with one move, or hear nothing more of
 * it. */
const SWIPE = { right: 'talk.read', left: 'talk.quiet' };

const KEY = 'chat.last';
/** The one this browser had open last. */
const last = {
  get: (me: string) => { try { return localStorage.getItem(`${KEY}.${me}`) ?? undefined; } catch { return undefined; } },
  set: (me: string, id: string) => { try { localStorage.setItem(`${KEY}.${me}`, id); } catch { /* It opens with the list. */ } },
};

export default function ChatApp({ at, open }: AppScreen) {
  const client = useClient();
  const { me } = client;
  const width = useWidth();
  const offline = useOfflineStrip();
  const { ago } = useWords();
  const { leadOf, lookOf } = useKinds();
  const { only } = useSetup();
  const top = useMe()?.top.ref;
  const { talks, nameOf, users, loading, error } = useTalks();
  const [id, message] = at.split('/').filter(Boolean);

  // One that was made a moment ago, or that a link leads to.
  const known = talks.find((one) => one.id === id);
  const { data: node, error: missing } = useNode(id && !known ? refOf(id) : null);
  const talk = known ?? (node && node.level !== null ? talkOf(node, undefined, undefined, me, nameOf) : undefined);

  // Somebody came for one from the tree, a notice or a link.
  useEffect(() => {
    if (!open) return;
    const part = partOf(open);
    replace(toTalk(open, part.kind === 'record' && part.type === 'message' ? part.id : undefined));
  }, [open]);
  // With room for both there is always one open: the last one.
  useEffect(() => { if (id) last.set(me, id); }, [me, id]);
  const [unasked, setUnasked] = useState<string>();
  const online = useGoing().online;
  useEffect(() => {
    // The first one in the list is only known with everything that is new.
    if (id || open || width !== 'desktop' || talks.length === 0 || (online && !talks.every((one) => one.known))) return;
    const first = talks.find((one) => one.id === last.get(me)) ?? listOf(talks)[0]?.talk;
    if (!first) return;
    setUnasked(first.id);
    replace(toTalk(first.node.ref));
  }, [id, open, width, talks, me, online]);

  const [opened, setOpened] = useState<{ id: string; rank: number }>();
  if (known?.known && opened?.id !== known.id) setOpened({ id: known.id, rank: rankOf(known) });
  else if (!id && opened) setOpened(undefined);
  const list = useMemo(() => listOf(talks, opened), [talks, opened]);

  const show1 = useCallback((ref: string) => go(toTalk(ref)), []);
  const now = useRef({ list, id });
  now.current = { list, id };
  const offers = useMemo((): Acts => {
    const jump = (step: 1 | -1, fresh: boolean) => () => {
      const to = nextTo(now.current.list, now.current.id, step, fresh);
      if (to) show1(to.node.ref);
      else if (fresh) say('Nothing new');
    };
    const all = acts()('chat', {
      write: { label: 'New message', icon: Pencil, keys: 'C', does: () => askWhom({ client, talks, people: users.map((one) => one.id), nameOf, onOpen: show1 }) },
      channel: { label: 'New channel', icon: Plus, does: () => void folderOf(client, talk ?? talks.find((one) => !one.direct)).then((folder) => askChannel({ client, top, folder, onOpen: show1 })) },
      next: { label: 'Next conversation', icon: ArrowDown, keys: 'Alt+ArrowDown', does: jump(1, false) },
      before: { label: 'Conversation before', icon: ArrowUp, keys: 'Alt+ArrowUp', does: jump(-1, false) },
      nextNew: { label: 'Next with something new', icon: ChevronsDown, keys: 'Alt+Shift+ArrowDown', does: jump(1, true) },
      beforeNew: { label: 'The one before with something new', icon: ChevronsUp, keys: 'Alt+Shift+ArrowUp', does: jump(-1, true) },
      read: { label: 'Mark everything as read', icon: CheckCheck, fits: () => talks.some(isNew), does: () => { for (const one of talks) if (isNew(one)) doing.readAll(client, one.node.ref); } },
    });
    return [all.write, all.channel, '-', all.next, all.before, all.nextNew, all.beforeNew, '-', all.read];
  }, [client, talks, users, nameOf, talk, top, show1]);
  useOffer(offers, undefined, 'Chat');
  const [write, channel] = offers as [Action, Action];
  const lead = useCallback((one: Talk): Lead => (one.direct ? (one.people.length > 1 ? { icon: UsersRound } : { face: one.people[0] ?? me }) : one.node.limited ? { icon: Lock, ...lookOf(one.node) } : leadOf(one.node)), [leadOf, lookOf, me]);
  // `?new` is what a phone offers when somebody holds the icon of the app.
  const { query } = useRoute();
  const begins = query.has('new') && !loading;
  useEffect(() => {
    if (!begins) return;
    replace(withQuery(new URLSearchParams(location.search), { new: null }));
    const given = taken();
    if (given) askWhere({ talks, lead, onOther: () => askWhom({ client, talks, people: users.map((one) => one.id), nameOf, onOpen: (ref) => { giveTo(ref, given); show1(ref); } }), onPick: (ref) => { giveTo(ref, given); show1(ref); } });
    else write.does();
  }, [begins]);

  // The last words, where there is a line for them.
  const narrow = width === 'phone';
  const heard = useMemo(() => (narrow ? list.filter(({ talk: one, under }) => one.direct || under === NEW).slice(0, 30).map(({ talk: one }) => one.node.ref) : []), [narrow, list]);
  const lasts = useAskAll('query', heard.map((ref) => ({ ref, query: LAST })));
  const calls = useCalls();
  const draw = useCallback(({ talk: one, under }: Listed): Thing => {
    const inCall = calls.get(one.node.ref);
    const [record] = lasts[heard.indexOf(one.node.ref)]?.data?.items ?? [];
    const said = record && readSaid(record);
    const words = said && (said.gone ? 'Deleted a message' : inShort(said));
    return {
      id: one.node.ref, name: under === NEW ? one.full : one.name, ...lead(one), ...(inCall && { who: [...new Set(inCall)], live: { tone: 'someone', text: `In a call: ${[...new Set(inCall)].map(nameOf).join(', ')}` } as const }), fresh: isNew(one), dim: one.quiet, count: one.calls, loud: true,
      note: said ? `${said.brought ? `${said.brought.name}: ` : said.from === me ? 'You: ' : one.direct && one.people.length < 2 ? '' : `${nameOf(said.from)}: `}${words}` : one.topic || (one.at ? ago(one.at) : ''),
    };
  }, [lead, lasts, heard, me, nameOf, ago, calls]);
  const rows = useRowActs(talks);

  if (loading) return <Screen title="Chat" strip={offline}><Loading /></Screen>;
  if (error) return <Screen title="Chat" strip={offline}><NotHere name="Chat" /></Screen>;
  if (talks.length === 0 && !id) {
    return (
      <Screen title="Chat" strip={offline} main={<Act main do={write} on={undefined} />}>
        <Nothing title="Nobody has said anything yet" icon={MessagesSquare} act={{ label: channel.label as string, does: () => channel.does() }}>Write to somebody, or make a channel in a folder. Everyone who can open the folder is in it.</Nothing>
      </Screen>
    );
  }
  const part: Part = message ? { kind: 'record', type: 'message', id: message } : { kind: 'node' };
  return (
    <Split
      label="Conversations" title="Chat" main={<ActMenu acts={[write, channel]} on={undefined} about="Chat" label="New" icon={Plus} />}
      list={<>{!id && offline}<Browse<Listed> label="Conversations" things={list} draw={draw} group={({ under }) => under} acts={rows} {...(only && { swipe: SWIPE })} chosen={talk?.node.ref ?? null} onOpen={({ talk: one }) => { setUnasked(undefined); if (one.id !== id) show1(one.node.ref); }} /></>}
      none={<Nothing title="Pick a conversation" icon={MessagesSquare} act={{ label: write.label as string, does: () => write.does() }}>Or write to somebody new.</Nothing>}
    >
      {talk ? <Channel key={talk.id} node={talk.node} at={part} home={{ to: toTalk(talk.node.ref), name: talk.full, lead: lead(talk), back: HOME, unasked: unasked === talk.id }} />
        : id ? (
          <Screen title="Chat" back={HOME} strip={offline}>
            {missing || node ? <Nothing title="This conversation is not here">It may have been removed, or it was never shared with you.</Nothing> : <Loading />}
          </Screen>
        ) : null}
    </Split>
  );
}

/** The folder a channel is in, to make the next one beside it. */
const folderOf = async (client: ReturnType<typeof useClient>, talk: Talk | undefined): Promise<Entry | undefined> =>
  (talk?.server ? client.ask('get', { ref: talk.server.ref }).catch(() => undefined) : undefined);

/** What can be done to one in the list. */
function useRowActs(talks: readonly Talk[]): Acts<Listed> {
  const client = useClient();
  const address = useAddress();
  const nodes = useNodeActs();
  return useMemo(() => {
    const runs = ({ talk }: Listed) => !talk.direct && talk.node.level === 'admin';
    const move = (step: 1 | -1) => ({
      fits: (on: Listed) => runs(on) && moved(talks, on.talk, step).length > 0,
      does: ({ talk }: Listed) => { for (const one of moved(talks, talk, step)) client.do('call', { ref: one.talk.node.ref, action: 'arrange', on: null, input: { position: one.position } }, { waits: true }); },
    });
    const of = acts<Listed>()('talk', {
      read: { label: 'Mark as read', icon: CheckCheck, fits: ({ talk }) => isNew(talk), does: ({ talk }) => { doing.readAll(client, talk.node.ref); } },
      quiet: {
        label: 'Quiet for me', icon: BellOff, on: ({ talk }) => talk.quiet,
        does: ({ talk }) => {
          const it = doing.hear(client, talk.node.ref, talk.quiet ? (talk.direct ? 'all' : 'mentions') : 'nothing');
          say(talk.quiet ? `You hear of ${talk.name} again` : `You hear nothing of ${talk.name}`, it.undo);
        },
      },
      folder: { label: 'Open the folder', icon: Folder, fits: ({ talk }) => talk.server !== undefined, does: ({ talk }) => { const { above } = talk.node; const folder = above.at(-1); if (folder) go(address({ ...folder, above: above.slice(0, -1), kind: 'folder' })); } },
      up: { label: 'Move up', icon: ArrowUp, ...move(-1) },
      down: { label: 'Move down', icon: ArrowDown, ...move(1) },
      section: { label: 'Section', icon: Rows3, fits: runs, does: ({ talk }) => show((close) => <InSection talk={talk} sections={sectionsOf(talks, talk.server?.ref)} onClose={close} />) },
    });
    /** What any node can do, for the ones that fit here. */
    const node = (id: string, fits: (talk: Talk) => boolean = () => true): Acts<Listed> => nodes.flatMap((one) => (one === '-' || one.id !== id ? [] : [{
      ...one, keys: undefined,
      label: ({ talk }: Listed) => (typeof one.label === 'function' ? one.label(talk.node) : one.label),
      command: one.command && (({ talk }: Listed) => (typeof one.command === 'function' ? one.command(talk.node) : (one.command ?? ''))),
      fits: ({ talk }: Listed) => fits(talk) && (one.fits?.(talk.node) ?? true), not: ({ talk }: Listed) => one.not?.(talk.node), on: undefined, more: one.more && (({ talk }: Listed) => one.more?.(talk.node) ?? { acts: [] }), does: ({ talk }: Listed) => one.does(talk.node),
    }]));
    const channels = (talk: Talk) => !talk.direct;
    return [of.read, of.quiet, '-', ...node('node.share', channels), ...node('node.copy'), of.folder, '-', of.up, of.down, of.section, ...node('node.rename', channels), '-', ...node('node.trash', channels)];
  }, [client, address, nodes, talks]);
}

function InSection({ talk, sections, onClose }: { talk: Talk; sections: readonly string[]; onClose: () => void }) {
  const client = useClient();
  return (
    <Dialog title={`Section for ${talk.name}`} onClose={onClose}>
      <Form
        start={{ section: talk.section }} does="Save" onCancel={onClose}
        fields={[{ id: 'section', name: 'Section', holds: 'text', help: sections.length > 0 ? `Already there: ${sections.join(', ')}. Leave it empty for none.` : 'Channels with the same section stand together.' }]}
        onSave={({ section }) => {
          client.do('call', { ref: talk.node.ref, action: 'arrange', on: null, input: { section: String(section ?? '').trim() } }, { waits: true });
          onClose();
          return undefined;
        }}
      />
    </Dialog>
  );
}
