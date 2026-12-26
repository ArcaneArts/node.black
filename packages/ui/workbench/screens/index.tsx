// Whole windows made only from components, one for each app that is coming.
// They show how the parts go together. Copy from here.

import { Backups, Lending } from './briefs.tsx';
import { ArrowRight, Bell, CalendarDays, ChevronLeft, ChevronRight, Code as CodeIcon, FolderSearch, Hash, LayoutGrid, Mail, MessagesSquare, MessageSquare, NotebookText, Pencil, Plus, Reply, Search, Settings, Share2, Table2, Waves } from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { Act, ActMenu, Board, Browse, Canvas, Checklist, closeMenu, CommandBar, Comments, Compose, Dialog, DropArea, Facts, Feed, Find, Form, Heading, Headline, History, Keep, Largest, Loading, Mark, type Message, Month, NoAccess, Nothing, Offline, OneOf, openCommandBar, openMenu, People, pickSign, PickTime, type Place, say, Screen, Section, Shell, show, size, SomeOf, type Sort, Split, Status, Summary, Tabs, Tag, Text, Thread, type ThreadHandle, useWords, WithFoot } from '../../src/index.ts';
import { Art } from '../art.tsx';
import type { Example } from '../bench.ts';
import { adding, ago, DAY, drawNode, HOURS, host, mailActs, MovePlace, node, type Node, nodeActs, NOW, PICTURES, TREE } from '../sample.tsx';
import { Writing } from '../parts/talk.tsx';

const PLACES: Record<string, Place> = {
  tree: { id: 'tree', name: 'Tidewater', to: '/screen/tree', icon: Waves },
  shared: { id: 'shared', name: 'Shared with me', to: '/screen/empty', icon: Share2 },
  me: { id: 'me', name: 'Sam', to: '/screen/settings', face: 'sam' },
  bell: { id: 'notices', name: 'Notices', to: '/screen/notices', icon: Bell, count: 3, loud: true },
  calendar: { id: 'calendar', name: 'Calendar', to: '/screen/calendar', icon: CalendarDays },
  mail: { id: 'mail', name: 'Mail', to: '/screen/mail', icon: Mail, count: 4 },
  chat: { id: 'chat', name: 'Chat', to: '/screen/chat', icon: MessagesSquare, count: 2, loud: true },
  tables: { id: 'tables', name: 'Tables', to: '/screen/board', icon: Table2 },
  notes: { id: 'notes', name: 'Notes', to: '/screen/note', icon: NotebookText },
  code: { id: 'code', name: 'Code', to: '/screen/code', icon: CodeIcon },
};
const get = (...ids: string[]): Place[] => ids.flatMap((id) => PLACES[id] ?? []);

const INSIDE = [
  { id: 'm1', name: 'Who has the key?', face: 'lee', note: 'Lee · harbor', text: 'The harbor master has the key to the crane, and she is back on Monday.' },
  { id: 'm2', name: 'launch brief.md', icon: NotebookText, note: 'Page 2', text: '…we open on the 14th, in the old harbor office, with about 140 people.' },
];

function Window({ at, children }: { at: string; children: ReactNode }) {
  return (
    <Shell
      at={at} onFind={openCommandBar}
      top={get('tree')[0]} you={{ person: get('me')[0], bell: get('bell')[0] }}
      groups={[
        { places: get('shared') },
        { name: 'Apps', places: get('calendar', 'mail', 'chat', 'tables', 'notes', 'code') },
        { name: 'Always synced', places: [{ ...drawNode(TREE[1] as Node), id: 'kept', name: 'api', to: '/screen/tree', sync: 'always' }] },
      ]}
      tabs={[...get('tree', 'mail', 'chat'), { id: 'apps', name: 'Apps', to: '/screen/tree', icon: LayoutGrid }, ...get('me')]}
    >
      {children}
      <CommandBar
        names={(text) => TREE.flatMap((one) => { const from = one.name.toLowerCase().indexOf(text.toLowerCase()); return from < 0 ? [] : [{ ...drawNode(one), marks: [[from, from + text.length]] as const, note: 'projects / api', to: '/screen/tree' }]; }).slice(0, 6)}
        inside={async (text) => ({ hits: INSIDE.flatMap((one) => { const from = one.text.toLowerCase().indexOf(text.toLowerCase()); return from < 0 ? [] : [{ ...one, textMarks: [[from, from + text.length]] as const, to: '/screen/chat' }]; }), says: text === 'fog' ? 'Not everything has been read yet, so more may turn up.' : undefined })}
        all={(text) => [{ id: 'all', name: `All results for "${text}"`, icon: Search, to: '/screen/search' }, { id: 'all-here', name: 'Only in api', icon: FolderSearch, to: '/screen/search' }]}
      />
    </Shell>
  );
}

const PATH = [{ id: 'root', name: 'Tidewater', to: '/screen/tree' }, { id: 'projects', name: 'projects', to: '/screen/tree' }, { id: 'api', name: 'api', to: '/screen/tree' }];
const suggest = (typed: string) => TREE.filter((one) => one.name.startsWith(typed.slice(typed.lastIndexOf('/') + 1))).map((one) => ({ path: `/projects/api/${one.name}${one.inside ? '/' : ''}`, name: one.name, to: '/screen/tree' }));
const ALL = ['dana', 'sam', 'lee', 'claude'];

function Tree({ as = 'rows', case: state }: { as?: 'rows' | 'pictures'; case?: 'loading' | 'empty' | 'offline' | 'closed' }) {
  const { ago: said } = useWords();
  const [chosen, setChosen] = useState<Node | undefined>(as === 'rows' ? TREE[4] : undefined);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [sort, setSort] = useState<Sort>({ by: 'name', down: false });
  const [always, setAlways] = useState(true);
  const offline = state === 'offline';
  const draw = (one: Node) => ({ ...drawNode(one), dim: one.closed || (offline && one.sync === 'online') });
  return (
    <DropArea onFiles={() => {}} onMove={() => {}} says={(into, moving) => (moving ? `Move ${moving} here` : `Drop to add to /projects/api${into ? `/${into}` : ''}`)}>
      <Screen
        path={PATH} suggest={suggest} back={{ to: '/screen/tree', name: 'projects' }}
        who={state === 'closed' ? undefined : { ids: ALL, here: offline ? [] : ['claude'], onPress: () => {} }}
        acts={nodeActs} on={TREE[1] as Node}
        main={state !== 'closed' && <ActMenu main label="Add" icon={Plus} about="Add" acts={[adding.files, adding.folder, adding.document]} on={undefined} />}
        strip={offline && <Offline since={ago(26)}>One file goes out when you are back.</Offline>}
        panel={state && !offline ? undefined : {
          name: 'Preview', narrow: 'gone',
          children: chosen ? (
            <Summary
              name={chosen.name} note={`Picture, ${size(chosen.bytes)}`} path={`/projects/api/${chosen.name}`} live={chosen.live}
              look={chosen.seed === undefined ? { as: 'nothing' } : { as: 'picture', picture: <Art seed={chosen.seed} /> }} lead={drawNode(chosen)}
              acts={<><Act main do={{ label: 'Open', icon: ArrowRight, does: () => node.open.does(chosen) }} /><Act do={node.share} on={chosen} /></>}
            >
              <Keep sync={always ? 'always' : 'here'} onKeep={setAlways} />
              <People who={ALL} onPress={() => {}} />
              <Feed happened={[{ id: '1', who: 'dana', did: 'replaced the picture', at: ago(5, HOURS) }, { id: '2', who: 'lee', did: 'opened it', at: ago(6, HOURS) }]} />
            </Summary>
          ) : (
            <Summary name="archive" note="Folder, 50,000 things, 214 GB" look={{ as: 'chart', chart: <Largest parts={[{ id: 'a', name: '2024', size: 120e9 }, { id: 'b', name: '2025', size: 80e9 }]} /> }} />
          ),
        }}
      >
        {state === 'loading' ? <Loading /> : state === 'empty' ? <Nothing title="Nothing in interviews yet" act={{ label: 'Files from this Mac', icon: Plus, does: () => {} }}>Drop files anywhere in this window, or pick some.</Nothing> : state === 'closed' ? <NoAccess name="legal" admins={['dana']} onAsk={() => {}} /> : (
          <Browse
            label="Contents" looks as={as} things={as === 'pictures' ? PICTURES : TREE} draw={draw}
            columns={[
              { id: 'now', name: 'Right now', size: 'long', matters: 9, of: (one) => { const { live } = drawNode(one); return live && <Status live={live} />; } },
              { id: 'at', name: 'Changed', sorts: true, of: (one) => (one.closed ? '' : `${host.person(one.by).name}, ${said(one.at)}`) },
              { id: 'bytes', name: 'Size', size: 'number', sorts: true, of: (one) => (one.closed ? '' : one.bytes ? size(one.bytes) : 'Empty') },
            ]}
            acts={nodeActs} many={[{ id: 'nodes.trash', label: 'Move to trash', does: () => {} }]} onOpen={(one) => node.open.does(one)} chosen={chosen?.id ?? null} onChoose={setChosen}
            inside={(one) => one.inside} open={open} onOpenInside={(one, to) => setOpen((was) => { const next = new Set(was); if (to) next.add(one.id); else next.delete(one.id); return next; })}
            sort={sort} onSort={setSort} swipe={{ left: 'node.trash', right: 'node.share' }}
          />
        )}
      </Screen>
    </DropArea>
  );
}

const LETTERS = [
  { id: 'e1', name: 'Noor Aziz', about: 'Is the harbor closed on Friday?', start: 'Hello, we wanted to come by on Friday', at: ago(3, HOURS), fresh: true },
  { id: 'e2', name: 'Mika Holm', about: 'Two bookings, one boat', start: 'Something went wrong with the second one', at: ago(5, HOURS), fresh: true },
  { id: 'e3', name: 'Lee', about: 'Crane on Friday', start: 'Only until noon, after that it goes to', at: ago(27, HOURS), fresh: false },
  { id: 'e4', name: 'Milo Brandt', about: 'Cannot sign in', start: 'It says that my key is not known', at: ago(30, HOURS), fresh: false },
  { id: 'e5', name: 'Dana', about: 'Winter storage, the list', start: 'I went through it once more and moved', at: ago(4, DAY), fresh: false },
];

function MailApp({ chosen: start }: { chosen: string | null }) {
  const { heading, ago: said } = useWords();
  const [chosen, setChosen] = useState(start);
  const [text, setText] = useState('');
  const letter = LETTERS.find((one) => one.id === chosen);
  return (
    <Screen
      title={letter && innerWidth < 700 ? letter.about : 'Inbox'} room="full" back={letter && innerWidth < 700 ? { to: '/screen/mail', name: 'Inbox' } : undefined}
      acts={letter ? [mailActs.reply, mailActs.star, '-', mailActs.archive, mailActs.trash] : []} on={letter ?? { id: '', name: '' }}
      tools={letter && <Act quiet do={mailActs.archive} on={letter} />}
      main={<Act main do={{ label: 'Write', icon: Pencil, keys: 'C', does: () => {} }} />}
    >
      <Split
        label="Messages"
        list={(
          <>
            <Find label="Search mail" value={text} onFind={setText} filters={[{ id: 'has', name: 'Has', options: [{ id: 'files', name: 'Files' }] }]} />
            <Browse
              label="Messages" lines={2} things={LETTERS.filter((one) => one.about.toLowerCase().includes(text.toLowerCase()))} group={(one) => heading(one.at)}
              draw={(one) => ({ id: one.id, name: one.about, note: `${one.name}, ${said(one.at)}`, face: one.name === 'Noor Aziz' ? 'noor' : one.name === 'Mika Holm' ? 'mika' : one.name === 'Milo Brandt' ? 'milo' : one.name.toLowerCase(), fresh: one.fresh })}
              acts={[mailActs.reply, mailActs.star, '-', mailActs.archive, mailActs.trash]} swipe={{ left: 'mail.archive' }}
              chosen={chosen} onChoose={(one) => setChosen(one.id)} onOpen={(one) => setChosen(one.id)}
            />
          </>
        )}
      >
        {letter ? (
          <>
            <Heading name={letter.about}><Tag tint="blue">Bookings</Tag></Heading>
            <Thread
              label={letter.about} as="letters" quick={[{ id: 'letter.reply', label: 'Reply', icon: Reply, does: () => {} }]}
              messages={[
                { id: 'l1', who: 'noor', at: ago(5, HOURS), to: 'support', start: 'Hello, we wanted to come by on Friday, but somebody told us', body: 'Hello, we wanted to come by.' },
                { id: 'l2', who: 'lee', at: ago(3, HOURS), to: 'Noor Aziz', body: 'Only from noon. The crane is working then, and nobody should be on the jetty. Before that you are welcome, and there is coffee.' },
              ]}
            />
            <Compose label="Reply to Noor Aziz" enter="breaks" files onSend={() => {}} />
          </>
        ) : null}
      </Split>
    </Screen>
  );
}

const CHANNELS = [
  { id: 'harbor', name: 'harbor', in: 'crew', fresh: true, count: 1, note: 'Dana, 12 min ago' }, { id: 'general', name: 'general', in: 'crew', note: 'Dana, 26 min ago' }, { id: 'weather', name: 'weather', in: 'crew', note: 'Nothing yet' },
  { id: 'dana', name: 'Dana', in: 'People', face: 'dana', note: 'See you there' }, { id: 'lee', name: 'Lee', in: 'People', face: 'lee', fresh: true, count: 2, note: 'Hook 7' },
];

function Chat({ open = true }: { open?: boolean }) {
  return (
    <Split
      label="Channels" title="Chat" tools={<Act quiet do={{ label: 'New message', icon: Pencil, does: () => {} }} />}
      list={<Browse label="Channels" things={CHANNELS} draw={(one) => ({ id: one.id, name: one.name, note: one.note, fresh: one.fresh, count: one.count, loud: true, ...(one.face ? { face: one.face } : { icon: Hash }) })} group={(one) => one.in} chosen={open ? 'harbor' : null} onOpen={() => {}} />}
    >
      {open && <Channel />}
    </Split>
  );
}

function Channel() {
  return (
    <Screen
      title="harbor" back={{ to: '/screen/chats', name: 'Chat' }} lead={{ icon: Hash }} who={{ ids: ALL, here: ['dana', 'claude'], onPress: () => {} }}
      panel={{ name: 'About', closed: true, children: <WithFoot foot={<Compose label="Ask about harbor" onSend={() => {}} />}><Heading lead={{ icon: Hash }} name="harbor">For everything on the water</Heading><People who={ALL} onPress={() => {}} /><Feed most={30} happened={Array.from({ length: 30 }, (_, i) => ({ id: `d${i}`, who: 'sam', through: i === 2 ? 'Claude on my laptop' : undefined, did: `moved boat ${30 - i}`, at: ago(30 + i * 7) }))} /></WithFoot> }}
      foot={<Compose label="Message #harbor" files onSend={() => {}} suggest={{ '@': (typed) => ALL.map((id) => ({ id, name: host.person(id).name, face: id })).filter((one) => one.name.toLowerCase().startsWith(typed.toLowerCase())) }} />}
    >
      <Thread
        label="Messages in #harbor" newFrom="m5" typing={['dana']} onReact={() => {}} quick={[]} acts={[{ id: 'message.reply', label: 'Reply', does: () => {} }, { id: 'message.task', label: 'Make a task', does: () => {} }]}
        messages={[
          { id: 'm1', who: 'lee', at: ago(26, HOURS), body: 'The crane is booked for Friday, but only until noon.' },
          { id: 'm2', who: 'lee', at: ago(26 * 60 - 1), body: 'After that it goes to the fishing boats.' },
          { id: 'm3', who: 'dana', at: ago(80), body: 'Then we do the two heavy ones first.', reactions: [{ sign: '👍', who: ['sam', 'lee'] }], replies: { count: 3, who: ['sam', 'lee'], last: ago(40) } },
          { id: 'm4', who: 'claude', at: ago(62), body: 'I moved both to 8:00 in the launch calendar and told the harbor office.' },
          { id: 'm5', who: 'dana', at: ago(12), body: '@Sam can you bring the long ropes?', loud: true },
          { id: 'm6', who: 'sam', at: ago(1), body: 'Yes. They are still in the old boathouse.', state: 'sending' },
        ]}
      />
    </Screen>
  );
}

const MANY = 100_000;
const SAID = ['The crane is booked for Friday, but only until noon.', 'After that it goes to the fishing boats.', 'Yes.', 'Then we do the two heavy ones first, and the small one waits until somebody has time to look at the ropes. They are older than they look, and nobody wrote down when they were bought.', 'I moved both to 8:00.', 'Who has the key?', 'It hangs on hook 7.'];
/** One of 100,000 messages, always the same for the same number. */
const messageAt = (i: number): Message => ({
  id: `m${i}`, who: ALL[(i * 7) % 4] ?? 'sam', at: NOW - (MANY - i) * 6 * 60_000, body: i % 97 === 5 ? 'pushed 2 commits to code' : `${SAID[(i * 5) % SAID.length]} (${i})`, note: i % 97 === 5,
  reactions: i % 41 === 0 ? [{ sign: '👍', who: ['sam', 'lee'] }] : undefined,
});

/** A channel far too long to have all of it here. It keeps 200 messages around
 * whatever is being read. */
function LongChannel() {
  const [end, setEnd] = useState(MANY);
  const [from, setFrom] = useState(MANY - 240);
  const thread = useRef<ThreadHandle>(null);
  const [typed, setTyped] = useState(0);
  const size = 200;
  const messages = useMemo(() => Array.from({ length: Math.min(size, end - from) }, (_, i) => messageAt(from + i)), [from, end]);
  const atEnd = from + size >= end;
  const move = (to: number) => setFrom(Math.max(0, Math.min(end - size, to)));
  const goTo = (i: number) => {
    thread.current?.goTo(`m${i}`);
    if (i < from || i >= from + size) move(i - 100);
  };
  useEffect(() => {
    Object.assign(window, {
      channel: {
        older: () => move(from - 60), newer: () => move(from + 60), goTo,
        // Somebody writes something.
        add: () => { setEnd(end + 1); if (atEnd) setFrom(from + 1); },
        read: [] as string[], typed, ...((window as { channel?: { read: string[] } }).channel && { read: (window as unknown as { channel: { read: string[] } }).channel.read }),
      },
    });
  });
  return (
    <Screen
      title="harbor" lead={{ icon: Hash }}
      tools={<Act quiet do={{ label: 'Go to an old message', icon: Search, does: () => goTo(41_000) }} />}
      foot={<Compose label="Message #harbor" onSend={() => {}} onTyping={() => setTyped((now) => now + 1)} onUp={() => say('Up in an empty bar')} />}
    >
      <Thread
        ref={thread} label="Messages in #harbor" messages={messages} newFrom={`m${MANY - 60}`} below={atEnd ? 0 : end - from - size}
        onOlder={from > 0 ? () => setTimeout(() => move(from - 60), 30) : undefined} onNewer={atEnd ? undefined : () => setTimeout(() => move(from + 60), 30)} onEnd={() => move(end)}
        onRead={(id) => { (window as unknown as { channel: { read: string[] } }).channel.read.push(id); }}
        onReact={(message, sign) => { say(`${sign} on ${message.id}`); }} acts={[{ id: 'message.reply', label: 'Reply', does: () => {} }]}
      />
    </Screen>
  );
}

function Tasks() {
  type Task = { id: string; name: string; in: string; who: string[]; tag?: 'phone' | 'server' };
  const [tasks, setTasks] = useState<Task[]>([
    { id: 't2', name: 'Message when the harbor closes', in: 'todo', who: ['lee'], tag: 'server' }, { id: 't3', name: 'Show who has the boat right now', in: 'todo', who: ['sam'], tag: 'phone' }, { id: 't6', name: 'Decide about the phone line on Saturdays', in: 'todo', who: [] },
    { id: 't1', name: 'Book a slot from a phone', in: 'doing', who: ['sam', 'dana'], tag: 'phone' }, { id: 't4', name: 'Retry failed uploads', in: 'doing', who: ['claude'], tag: 'server' }, { id: 't5', name: 'New sign for the jetty', in: 'done', who: ['dana'] },
  ]);
  const [view, setView] = useState<'board' | 'list' | 'time'>('board');
  return (
    <Screen path={[...PATH, { id: 'tasks', name: 'launch tasks', to: '/screen/board' }]} back={{ to: '/screen/tree', name: 'api' }} who={{ ids: ALL, onPress: () => {} }} main={<Act main do={{ label: 'New task', icon: Plus, does: () => {} }} />}>
      <Tabs label="Views" at={view} onGo={setView} tabs={[{ id: 'board', name: 'Board' }, { id: 'list', name: 'Everything', count: tasks.length }, { id: 'time', name: 'Timeline' }]} />
      <Board
        label="Tasks by status"
        lanes={[{ id: 'todo', name: 'To do' }, { id: 'doing', name: 'Doing', tint: 'blue' as const }, { id: 'review', name: 'In review', tint: 'purple' as const }, { id: 'done', name: 'Done', tint: 'green' as const }].map((lane) => ({ ...lane, cards: tasks.filter((one) => one.in === lane.id) }))}
        draw={(one) => ({ id: one.id, name: one.name, who: one.who, tags: one.tag && [{ name: one.tag, tint: one.tag === 'phone' ? 'orange' : 'teal' }], live: one.id === 't4' ? { tone: 'trouble', text: 'Tests are failing' } : undefined, note: one.id === 't2' ? 'Due tomorrow' : undefined, cover: one.id === 't5' ? <Art seed={12} /> : undefined })}
        onOpen={() => {}} onAdd={() => {}}
        onMove={(one, to, before) => setTasks((all) => {
          const rest = all.filter((other) => other.id !== one.id);
          return rest.toSpliced(before === null ? rest.length : rest.findIndex((other) => other.id === before), 0, { ...one, in: to });
        })}
      />
    </Screen>
  );
}

function CalendarApp() {
  const [view, setView] = useState<'day' | 'week' | 'month'>('week');
  const [on, setOn] = useState(['launch', 'boats']);
  const [day, setDay] = useState<number>(NOW);
  return (
    <Screen
      title="December 2026" room="full"
      tools={<><Act quiet do={{ label: 'Week before', icon: ChevronLeft, does: () => {} }} /><Act quiet do={{ label: 'Week after', icon: ChevronRight, does: () => {} }} /></>}
      main={<Act main do={{ label: 'New event', icon: Plus, does: () => {} }} />}
      panel={{
        name: 'Calendars', icon: CalendarDays,
        children: (
          <>
            <OneOf label="View" value={view} onPick={setView} options={[{ id: 'day', name: 'Day' }, { id: 'week', name: 'Week' }, { id: 'month', name: 'Month' }]} />
            <Month value={day} onPick={setDay} marks={(one) => (Math.floor(one / DAY) % 5 === 0 ? ['blue'] : [])} />
            <Section title="Calendars" quiet><SomeOf label="Calendars" value={on} onPick={setOn} options={[{ id: 'launch', name: 'launch', tint: 'blue' }, { id: 'boats', name: 'boats', tint: 'teal' }, { id: 'mine', name: 'mine', tint: 'orange' }]} /></Section>
          </>
        ),
      }}
    >
      <Canvas tall label="Week of 21 December" reason="A grid of hours where events are drawn, moved and stretched"><Nothing title="The calendar grid goes here">Its agent draws it in a Canvas.</Nothing></Canvas>
    </Screen>
  );
}

function Note() {
  const [items, setItems] = useState([{ id: 'a', name: 'Open the booking service', done: true }, { id: 'b', name: 'Tell the 140 people who rent', done: false }]);
  return (
    <Screen
      path={[...PATH, { id: 'brief', name: 'launch brief.md', to: '/screen/note' }]} back={{ to: '/screen/tree', name: 'api' }} room="reading" who={{ ids: ALL, here: ['claude'], onPress: () => {} }} acts={nodeActs} on={TREE[5] as Node}
      panel={{ name: 'Comments', icon: MessageSquare, count: 1, children: <Comments talks={[{ id: 't', quote: 'about 140 of them', remarks: [{ id: 'r', who: 'sam', at: ago(48), text: 'Is that people or boats?' }] }]} onWrite={() => {}} onReply={() => {}} onDone={() => {}} /> }}
      foot={<History at={2} onAt={() => {}} onBring={() => {}} versions={[{ id: '1', who: 'dana', at: ago(22, DAY), did: 'wrote the first list', much: 0.5 }, { id: '2', who: 'sam', at: ago(9, DAY), did: 'added "Who it is for"', much: 0.6 }, { id: '3', who: 'claude', at: ago(3), did: 'added "Open questions"', much: 0.45 }]} />}
    >
      <Heading name="Launch brief" />
      <Text>We open the boathouse booking service on 14 January. This page says what has to be true by then and who is looking after it. The editor takes the place of these words.</Text>
      <Section title="What has to work"><Checklist label="What has to work" items={items} onTick={(item, done) => setItems((all) => all.map((one) => (one.id === item.id ? { ...one, done } : one)))} /></Section>
    </Screen>
  );
}

function PullRequest() {
  const [at, setAt] = useState<'talk' | 'changes' | 'checks'>('talk');
  return (
    <Screen title="Retry failed uploads" back={{ to: '/screen/tree', name: 'code' }} who={{ ids: ['claude', 'lee'], onPress: () => {} }} main={<Act main do={{ label: 'Merge', not: () => 'A check is failing', does: () => {} }} />}
      panel={{ name: 'Details', children: <Facts facts={[{ name: 'Status', value: <Status live={{ tone: 'trouble', text: '1 of 4 checks failed' }} /> }, { name: 'From', value: 'retry-uploads' }, { name: 'Into', value: 'main' }, { name: 'Review', value: <People who={['lee']} /> }]} /> }}
    >
      <Tabs label="Pull request" at={at} onGo={setAt} tabs={[{ id: 'talk', name: 'Talk', count: 2 }, { id: 'changes', name: 'Changes', count: 3 }, { id: 'checks', name: 'Checks', count: 4 }]} />
      <Headline><b>Claude</b> wants to merge <Mark>4 commits</Mark> into main. Lee has to look at it first.</Headline>
      <Section title="Talk"><Comments talks={[{ id: 't', quote: 'retry(3, || send(&file))', remarks: [{ id: 'r', who: 'lee', at: ago(2, HOURS), text: 'Three times is not enough when the harbor wifi is down.' }] }]} onWrite={() => {}} onReply={() => {}} onDone={() => {}} /></Section>
    </Screen>
  );
}

function SettingsPage() {
  return (
    <Screen title="Quiet hours" lead={{ icon: Settings }} back={{ to: '/screen/tree', name: 'Sam' }} room="reading">
      <Form does="Save" onSave={() => {}} start={{ from: NOW, days: ['Sat', 'Sun'], who: ['dana'] }} fields={[
        { id: 'from', name: 'Until', holds: 'time' },
        { id: 'days', name: 'Every week on', holds: { many: { one_of: ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'] } } },
        { id: 'who', name: 'Still let through', holds: { many: 'user' }, people: ALL },
        { id: 'loud', name: 'Mentions', holds: 'bool', help: 'A message that means you still makes a sound.' },
      ]} />
    </Screen>
  );
}

/** Something that is open on top of the folder. */
function Opened({ open }: { open: () => void | (() => void) }) {
  useEffect(open, []);
  return <Tree />;
}
const openRowMenu = () => {
  const box = document.querySelector('[data-id=contracts] .nb-browse-label')?.getBoundingClientRect();
  if (box) openMenu({ at: { x: box.left + 60, y: box.top + 20 }, about: 'contracts', acts: nodeActs, on: TREE[1] as Node });
  return closeMenu;
};
const openForm = () => show((close) => (
  <Dialog title="New event" onClose={close} stays>
    <Form does="Make the event" onCancel={close} onSave={() => close()} start={{ start: NOW + DAY, who: ['dana'] }} fields={[
      { id: 'title', name: 'Title', holds: 'text', required: true, example: 'Lunch with Dana' }, { id: 'start', name: 'Starts', holds: 'time', required: true }, { id: 'who', name: 'With', holds: { many: 'user' }, people: ALL }, { id: 'notes', name: 'Notes', holds: 'text', long: true },
    ]} />
  </Dialog>
));
const openDay = () => {
  const close = show((done) => <Dialog title="When is it due?" onClose={done}><PickTime label="Due" clock value={NOW + 4 * DAY} onPick={() => {}} quick={[{ name: 'Tomorrow', at: NOW + DAY }, { name: 'In a week', at: NOW + 7 * DAY }]} /></Dialog>);
  const timer = setTimeout(() => document.querySelector<HTMLElement>('.nb-dialog .nb-pick')?.click(), 60);
  return () => { clearTimeout(timer); close(); };
};
const notices = () => {
  const all = [say('survey.pdf is in the trash', () => {}), say('Link copied. It keeps working if this is moved or renamed.')];
  return () => { for (const close of all) close(); };
};

export const EXAMPLES: Example[] = [
  { id: 'tree', title: 'A folder', draw: () => <Window at="tree"><Tree /></Window> },
  { id: 'pictures', title: '50,000 pictures', draw: () => <Window at="tree"><Tree as="pictures" /></Window> },
  { id: 'offline', title: 'Offline', draw: () => <Window at="tree"><Tree case="offline" /></Window> },
  { id: 'loading', title: 'Loading', draw: () => <Window at="tree"><Tree case="loading" /></Window> },
  { id: 'empty', title: 'Empty', draw: () => <Window at="shared"><Tree case="empty" /></Window> },
  { id: 'closed', title: 'No access', draw: () => <Window at="tree"><Tree case="closed" /></Window> },
  { id: 'command', title: 'Command bar', draw: () => <Window at="tree"><Opened open={openCommandBar} /></Window> },
  { id: 'menu', title: 'The menu', draw: () => <Window at="tree"><Opened open={openRowMenu} /></Window> },
  { id: 'dialog', title: 'A form in a dialog', draw: () => <Window at="tree"><Opened open={openForm} /></Window> },
  { id: 'move', title: 'Picking a place', draw: () => <Window at="tree"><Opened open={() => show((close) => <MovePlace onClose={close} />)} /></Window> },
  { id: 'time', title: 'Picking a time', draw: () => <Window at="tree"><Opened open={openDay} /></Window> },
  { id: 'notices', title: 'Notices', draw: () => <Window at="tree"><Opened open={notices} /></Window> },
  { id: 'mail', title: 'Mail', draw: () => <Window at="mail"><MailApp chosen={null} /></Window> },
  { id: 'letter', title: 'A letter', draw: () => <Window at="mail"><MailApp chosen="e1" /></Window> },
  { id: 'writing', title: 'Writing a letter', draw: () => <Window at="mail"><MailApp chosen="e2" /><Writing as="corner" /></Window> },
  { id: 'chat', title: 'Chat', draw: () => <Window at="chat"><Chat /></Window> },
  { id: 'chats', title: 'Chat, the list', draw: () => <Window at="chat"><Chat open={false} /></Window> },
  { id: 'channel', title: '100,000 messages', draw: () => <Window at="chat"><LongChannel /></Window> },
  { id: 'signs', title: 'Picking an emoji', draw: () => <Window at="tree"><Opened open={() => { const timer = setTimeout(() => pickSign({ x: 420, y: 180 }, () => {}), 30); return () => clearTimeout(timer); }} /></Window> },
  { id: 'board', title: 'Tasks', draw: () => <Window at="tables"><Tasks /></Window> },
  { id: 'calendar', title: 'Calendar', draw: () => <Window at="calendar"><CalendarApp /></Window> },
  { id: 'note', title: 'A note', draw: () => <Window at="notes"><Note /></Window> },
  { id: 'code', title: 'A pull request', draw: () => <Window at="code"><PullRequest /></Window> },
  { id: 'backups', title: 'Backups', draw: () => <Window at="tables"><Backups /></Window> },
  { id: 'lending', title: 'Lending', draw: () => <Window at="tables"><Lending /></Window> },
  { id: 'settings', title: 'A form', draw: () => <Window at="me"><SettingsPage /></Window> },
];
