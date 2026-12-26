// The page of a channel, and of a conversation between a few people.

import { CallButton, CallStrip, go, type KindScreen, NodeScreen, toRef, useAddress, pathLinks, useLinks, useOfflineStrip, useRoute, withQuery, toSearch } from '@node-black/app';
import { type Entry, refToRecord, Unreachable, useAsk, useClient } from '@node-black/client';
import { Act, type Acts, acts, Compose, type ComposeHandle, DropArea, type Lead, Loading, Nothing, NotHere, type Panel, say, Screen, Thread, type ThreadHandle, useWidth, WithFoot } from '@node-black/ui';
import { ArrowUpToLine, ChartNoAxesColumn, Info, MessageSquare, MessageSquareDot, Search } from 'lucide-react';
import { Activity, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { About } from './about.tsx';
import * as doing from './doing.ts';
import { between, useCommands, useHappened } from './folder.tsx';
import { lineActs, type Line, numberAt, useLines, usePeople, useWhen } from './lines.tsx';
import { takenFor } from './given.ts';
import { inShort, type Said } from './model.ts';
import { outboxOf } from './outbox.ts';
import { askPoll } from './polls.tsx';
import { useBegin, useFolder, useLaters, useNewThread, useTalk, useWanted } from './talk.ts';
import { Closed, useThreadPage } from './thread.tsx';

/** Where the page is shown in the Chat app: beside the list, or after it. */
export interface Home {
  /** Its own address there. */
  to: string;
  name: string;
  lead: Lead;
  back: { to: string; name: string };
  /** Nobody asked for this one: it is only what the app begins with. It is read
   * once somebody does something in it. */
  unasked?: boolean;
}

export default function Channel({ node, at, home }: KindScreen & { home?: Home }) {
  const { query } = useRoute();
  const roomy = useWidth() === 'desktop';
  const id = at.kind === 'record' && at.type === 'message' ? at.id : undefined;
  const wanted = useWanted(node.ref, id);
  const thread = query.get('thread') ?? wanted?.thread;
  const alone = thread !== undefined && !roomy;
  // The channel stays as it was behind a thread, so coming back is where
  // somebody left. If they came straight to the thread, there is nothing to keep.
  const [been, setBeen] = useState(!alone);
  if (!alone && !been) setBeen(true);
  return (
    <>
      {alone && <Alone key={thread} node={node} root={thread} at={id} home={home} />}
      {been && <Activity mode={alone ? 'hidden' : 'visible'}><Room node={node} home={home} wanted={wanted} thread={alone ? undefined : thread} threadAt={id} /></Activity>}
    </>
  );
}

/** A name can have 200 characters, and the bar has one line. */
const short = (name: string) => (name.length > 32 ? `${name.slice(0, 31).trimEnd()}…` : name);

/** Says how far somebody has read. Not before they have touched the talk, if they
 * did not ask for it. */
function useSeen(reading: (n: number) => void, unasked: boolean): (n: number) => void {
  const [waits, setWaits] = useState(unasked);
  if (waits && !unasked) setWaits(false);
  const last = useRef(0);
  useEffect(() => {
    if (!waits) {
      if (last.current > 0) reading(last.current);
      return;
    }
    const touch = ({ target }: Event) => {
      const talk = document.querySelector('[data-message]')?.closest('[data-scroll]')?.parentElement;
      if (target instanceof Node && talk?.contains(target)) setWaits(false);
    };
    const all = ['pointerdown', 'wheel', 'keydown'] as const;
    for (const one of all) addEventListener(one, touch, { capture: true, passive: true });
    return () => { for (const one of all) removeEventListener(one, touch, { capture: true }); };
  }, [waits, reading]);
  return useCallback((n) => {
    last.current = n;
    if (!waits) reading(n);
  }, [waits, reading]);
}

/** A thread on a phone. */
function Alone({ node, root, at, home }: { node: Entry; root: string; at: string | undefined; home: Home | undefined }) {
  const address = useAddress();
  const { talk, bar } = useThreadPage(node, root, at);
  return (
    <Screen title="Thread" back={{ to: home?.to ?? address(node), name: home?.name ?? node.name }} strip={useOfflineStrip()} foot={bar}>
      {talk}
    </Screen>
  );
}

function Beside({ node, root, at }: { node: Entry; root: string; at: string | undefined }) {
  const { talk, bar } = useThreadPage(node, root, at);
  return <WithFoot foot={bar}>{talk}</WithFoot>;
}

function Room({ node, home, wanted, thread, threadAt }: { node: Entry; home: Home | undefined; wanted: ReturnType<typeof useWanted>; thread: string | undefined; threadAt: string | undefined }) {
  const client = useClient();
  const links = useLinks();
  const { me } = client;
  const { ref } = node;
  const { query } = useRoute();
  const roomy = useWidth() === 'desktop';
  const direct = node.kind === 'direct';
  const { begin, newFrom: first } = useBegin(ref, wanted);
  const talk = useTalk(ref, begin);
  const laters = useLaters(ref);
  const messages = useLines(node, talk, laters, false);
  const happened = useHappened(node);
  const lines = useMemo(() => between(messages, happened, { all: !talk.older, now: !talk.newer }), [messages, happened, talk.older, talk.newer]);
  const commands = useCommands(node);
  const { suggest } = usePeople(node);
  const when = useWhen();
  const { typing, tell, wrote } = doing.useTyping(ref);
  const seen = useSeen(doing.useReading(ref), home?.unasked ?? false);
  const draft = doing.useDraft(ref);
  const { data: status } = useAsk('get_status', { ref });
  const handle = useRef<ThreadHandle>(null);
  const bar = useRef<ComposeHandle>(null);
  const [editing, setEditing] = useState<Said | null>(null);
  doing.useBackInBar(bar, editing);
  const [answering, setAnswering] = useState<Said | null>(null);
  const [about, setAbout] = useState(false);
  const paths = useMemo(() => pathLinks(client, (words, by) => bar.current?.swap(words, by)), [client]);
  const into = useFolder(node);

  // The line above what is new stays while somebody reads. It moves when they
  // come back to a window that went on without them.
  const [since, setSince] = useState<string | null>(null);
  const newFrom = since ?? first;
  const left = useRef<number | null>(null);
  const { said, last } = talk;
  useEffect(() => {
    const leave = () => { left.current ??= last; };
    const back = () => { left.current = null; };
    addEventListener('blur', leave);
    addEventListener('focus', back);
    return () => { removeEventListener('blur', leave); removeEventListener('focus', back); };
  }, [last]);
  useEffect(() => {
    const from = left.current;
    const next = from === null ? undefined : said.find((one) => (one.line ?? 0) > from && one.from !== me);
    if (next) setSince(next.id);
  }, [said, me]);
  const newest = said.at(-1);
  useEffect(() => { if (newest) wrote(newest.from); }, [newest?.id, wrote]);

  // What they shared from another app goes into the bar, and not out by itself.
  const writes = draft.start !== null;
  useEffect(() => {
    const given = writes ? takenFor(ref) : undefined;
    if (!given) return;
    if (given.text) bar.current?.put(given.text);
    bar.current?.add(given.files);
    bar.current?.focus();
  }, [writes, ref]);

  // Somebody came for another message while this was open already.
  const came = useRef(wanted?.id);
  useEffect(() => {
    if (!wanted || came.current === wanted.id) return;
    came.current = wanted.id;
    talk.to(wanted.line);
    handle.current?.goTo(wanted.id);
  }, [wanted, talk.to]);

  const openThread = useCallback((id: string) => go(withQuery(new URLSearchParams(location.search), { thread: id })), []);
  const onReply = useCallback((one: Said) => {
    // Between a few people an answer stays in line. In a channel it goes in a
    // thread, so the rest can talk on.
    if (!direct) return openThread(one.thread ?? one.id);
    setEditing(null);
    setAnswering(one);
    requestAnimationFrame(() => bar.current?.focus());
  }, [direct, openThread]);
  const lineDoes = useMemo(() => lineActs(client, node, { onReply, onEdit: (one) => { setAnswering(null); setEditing(one); }, links, ...when }), [client, node, onReply, links, when]);
  const reply = lineDoes.find((one) => one !== '-' && one.id === 'message.reply');
  const pageActs = useMemo((): Acts<Entry> => {
    const of = acts<Entry>()('channel', {
      new: { label: 'Go to the first new message', icon: ArrowUpToLine, keys: 'U', fits: () => newFrom !== undefined, does: () => { if (newFrom) { if (begin !== 'end' && begin !== null && since === null) talk.to(begin); handle.current?.goTo(newFrom); } } },
    });
    return [of.new];
  }, [newFrom, begin, since, talk.to]);

  const count = (what: string) => status?.stats.find((one) => one.id === what)?.count ?? 0;
  const unread = count('unread');
  const newThread = useNewThread(ref, count('threads') > 0);
  const mayWrite = node.level === 'write' || node.level === 'admin';
  const panel: Panel = thread
    ? { name: 'Thread', icon: MessageSquare, open: true, onOpen: (open) => { if (!open) go(withQuery(query, { thread: null })); }, children: <Beside key={thread} node={node} root={thread} at={threadAt} /> }
    : {
      name: 'About', icon: Info, open: about, onOpen: setAbout,
      // On a phone it lies over the talk that somebody wants to go to.
      children: <About node={node} onMessage={(id) => { if (!roomy) setAbout(false); go(home ? `${home.to}/${id}` : toRef(refToRecord(ref, 'message', id))); }} />,
    };

  const foot = node.level === 'read' ? <Compose label="" not={<Closed node={node} />} onSend={() => false} />
    : !mayWrite || draft.start === null ? undefined
    : (
      <Compose
        ref={bar} key={editing ? `edit-${editing.id}` : 'message'} suggest={{ '@': suggest, '/': commands.suggest }}
        label={editing ? 'Edit' : direct ? (home ? `Message ${short(home.name)}` : 'Message') : home?.name.includes(' / ') ? `Message ${short(home.name)}` : `Message #${short(node.name)}`}
        {...(editing ? { start: editing.text, about: 'Editing', onNotAbout: () => setEditing(null) }
          : { start: draft.start, onText: (text) => { draft.keep(text); if (!commands.is(text)) paths.look(text); }, onTyping: tell, ...(answering && { about: inShort(answering), onNotAbout: () => setAnswering(null) }) })}
        onUp={() => { const own = said.findLast((one) => one.from === me && !one.gone && !one.brought && one.options.length === 0 && !one.call); if (own && !editing) setEditing(own); }}
        files={!editing}
        {...(!editing && {
          onLater: (text, files, sent) => when.when('Send later', (at) => {
            sent();
            setAnswering(null);
            void outboxOf(client).later(ref, text, at, answering ? { answers: answering.id } : {}, files, into).then((it) => say(`Goes out ${when.moment(at)}`, it.undo), () => {});
          }),
        })}
        tools={!editing && <Act quiet do={{ label: 'Ask everybody', icon: ChartNoAxesColumn, does: () => askPoll({ client, node }) }} />}
        onSend={(text, files) => {
          if (editing) {
            if (text === '') return false;
            if (text !== editing.text) doing.edit(client, ref, editing, text);
            setEditing(null);
            return undefined;
          }
          if (files.length === 0 && commands.run(text)) return undefined;
          outboxOf(client).send(ref, paths.finish(text), answering ? { answers: answering.id } : {}, files, into);
          setAnswering(null);
          handle.current?.goToEnd();
          return undefined;
        }}
      />
    );

  return (
    <DropArea says={() => (into ? 'Drop to add it to the folder and send it' : 'Drop to send it')} {...(mayWrite && !editing && { onFiles: (files: File[]) => { bar.current?.add(files); bar.current?.focus(); } })}>
    <NodeScreen
      node={node} acts={pageActs} panel={panel} foot={foot && <><CallStrip node={node} />{foot}</>} {...(home && { title: home.name, lead: home.lead, back: home.back })}
      tools={(
        <>
          {newThread && newThread !== thread && <Act quiet do={{ label: 'New in a thread', icon: MessageSquareDot, does: () => openThread(newThread) }} />}
          <Act quiet do={{ label: 'Search', icon: Search, does: () => go(toSearch('', ref)) }} />
          <CallButton node={node} />
        </>
      )}
    >
      {talk.error instanceof Unreachable ? <NotHere name={node.name} />
        : talk.loading ? <Loading />
        : lines.length === 0 && typing.length === 0 ? <Nothing title="No messages yet">{direct ? 'Only the people in it can read this.' : 'Whoever has access to this channel is in it.'}</Nothing>
        : (
          <Thread
            ref={handle} label={`Messages in ${node.name}`} messages={lines} acts={lineDoes} {...(reply && reply !== '-' && { quick: [reply] })}
            newFrom={newFrom} at={wanted?.id} typing={typing} below={unread}
            onOlder={talk.older} onNewer={talk.newer} onEnd={talk.toEnd}
            onReplies={(line) => openThread(line.id)}
            onRead={(id) => { const n = numberAt(lines, id, (one) => one.line); if (n) seen(n); }}
            onReact={(line: Line, sign) => { if (line.said && !line.said.gone) doing.react(client, ref, line.said, sign, !line.reactions?.some((one) => one.sign === sign && one.who.includes(me))); }}
          />
        )}
    </NodeScreen>
    </DropArea>
  );
}
