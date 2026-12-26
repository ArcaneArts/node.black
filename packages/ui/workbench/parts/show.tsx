import { ChevronRight, FileText, GitBranch, Laptop, MessageCircle, NotebookText, Smartphone } from 'lucide-react';
import { useState } from 'react';
import { Act, ActRow, Ago, Beside, Board, Browse, Canvas, Checklist, Code, Copy, Count, Covered, Embed, EmbedEmpty, EmbedPicture, Face, Faces, Facts, Feed, Figure, Go, Heading, Headline, History, Keep, Largest, List, Look, Mark, People, Picture, Printed, Prose, QuickLook, QuickPage, Section, type Sort, Status, Steady, Steps, Strong, Summary, SyncMark, TINTS, Tabs, Tag, Text, Trend, Used, size, useWords } from '../../src/index.ts';
import { Art } from '../art.tsx';
import type { Specimen } from '../bench.ts';
import { ago, DAY, drawNode, HOURS, host, node, nodeActs, type Node, NOW, PICTURES, TREE } from '../sample.tsx';

function Tree({ as = 'rows', lines = 1 }: { as?: 'rows' | 'pictures'; lines?: 1 | 2 }) {
  const { ago: said } = useWords();
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set(['code']));
  const [chosen, setChosen] = useState('hero');
  const [sort, setSort] = useState<Sort>({ by: 'name', down: false });
  return (
    <Browse
      label="Contents" things={as === 'pictures' ? PICTURES.slice(0, 8) : TREE} draw={drawNode} as={as} lines={lines} looks
      columns={[
        { id: 'now', name: 'Right now', size: 'long', matters: 9, of: (one: Node) => { const { live } = drawNode(one); return live && <Status live={live} />; } },
        { id: 'at', name: 'Changed', sorts: true, of: (one) => (one.closed ? '' : `${host.person(one.by).name}, ${said(one.at)}`) },
        { id: 'bytes', name: 'Size', size: 'number', sorts: true, of: (one) => (one.closed ? '' : size(one.bytes)) },
      ]}
      acts={nodeActs} many={[]} onOpen={(one) => node.open.does(one)} chosen={chosen} onChoose={(one) => setChosen(one.id)}
      inside={(one) => one.inside} open={open} onOpenInside={(one, to) => setOpen((was) => { const next = new Set(was); if (to) next.add(one.id); else next.delete(one.id); return next; })}
      sort={sort} onSort={setSort}
    />
  );
}

/** Choose one and press Space. */
function Quickly() {
  const [chosen, setChosen] = useState('hero');
  return (
    <Browse
      label="With a quick look" things={PICTURES.slice(0, 4)} draw={drawNode} looks acts={nodeActs} onOpen={() => {}} chosen={chosen} onChoose={(one) => setChosen(one.id)}
      quick={(one) => (
        <QuickLook name={one.name} note={size(one.bytes)} lead={drawNode(one)} acts={nodeActs} on={one} does={<Act do={node.open} on={one} />}>
          <QuickPage key={one.id} room="reading"><Headline>{one.name}</Headline><Text quiet>The arrow keys go to the next one in the list behind it.</Text></QuickPage>
        </QuickLook>
      )}
    />
  );
}

const VERSIONS = [
  { id: 'v1', who: 'lee', at: ago(26, DAY), did: 'added it', much: 1 },
  { id: 'v2', who: 'claude', at: ago(21, DAY), did: 'took out the dust', much: 0.12 },
  { id: 'v3', who: 'dana', at: ago(12, DAY), did: 'made it warmer', much: 0.5 },
  { id: 'v4', who: 'dana', at: ago(5, HOURS), did: 'replaced the picture', much: 1 },
];
const MANY = Array.from({ length: 342 }, (_, i) => ({ id: `m${i}`, who: ['dana', 'sam', 'lee', 'claude'][i % 4] ?? 'sam', at: ago((342 - i) * 2.2, DAY), did: 'changed a few words', much: ((i * 37) % 100) / 100 }));
function Past({ start, many = false }: { start: number; many?: boolean }) {
  const [at, setAt] = useState(start);
  return <History versions={many ? MANY : VERSIONS} at={at} onAt={setAt} onBring={() => setAt(3)} />;
}

function Lanes() {
  type Task = { id: string; name: string; in: string };
  const [tasks, setTasks] = useState<Task[]>([
    { id: 't1', name: 'Book a slot from a phone', in: 'doing' }, { id: 't2', name: 'Message when the harbor closes', in: 'todo' }, { id: 't3', name: 'Show who has the boat right now', in: 'todo' }, { id: 't4', name: 'Retry failed uploads', in: 'doing' }, { id: 't5', name: 'New sign for the jetty', in: 'done' },
  ]);
  return (
    <Board
      label="Tasks by status"
      lanes={[{ id: 'todo', name: 'To do' }, { id: 'doing', name: 'Doing', tint: 'blue' as const }, { id: 'done', name: 'Done', tint: 'green' as const }].map((lane) => ({ ...lane, cards: tasks.filter((one) => one.in === lane.id) }))}
      draw={(one) => ({ id: one.id, name: one.name, who: one.id === 't4' ? ['claude', 'lee'] : ['sam'], tags: one.id === 't1' ? [{ name: 'phone', tint: 'orange' }] : undefined, live: one.id === 't4' ? { tone: 'trouble', text: 'Tests are failing' } : undefined, note: one.id === 't2' ? 'Due tomorrow' : undefined })}
      onOpen={() => {}} onAdd={() => {}}
      onMove={(one, to, before) => setTasks((all) => {
        const rest = all.filter((other) => other.id !== one.id);
        const at = before === null ? rest.length : rest.findIndex((other) => other.id === before);
        return rest.toSpliced(at, 0, { ...one, in: to });
      })}
    />
  );
}

export const LISTS: Specimen[] = [
  { of: 'Browse', state: 'a tree, with one chosen', wide: true, draw: () => <Tree /> },
  { of: 'Browse', state: 'two lines for each row', draw: () => <Tree lines={2} /> },
  { of: 'Browse', state: 'as pictures', wide: true, draw: () => <Tree as="pictures" /> },
  { of: 'Board', state: 'three lanes', wide: true, draw: () => <Lanes /> },
  { of: 'List', state: 'with a menu, a link and something gone', draw: () => <List label="Devices" acts={[{ id: 'device.out', label: 'Sign out', does: () => {} }]} rows={[{ id: 'mac', name: 'MacBook', aside: 'This one', note: 'Keeps 20 GB', icon: Laptop }, { id: 'phone', name: 'Phone', note: '35 min ago, keeps 1.1 GB', icon: Smartphone, to: '/' }, { id: 'old', name: 'Old laptop', note: 'Signed out', icon: Laptop, gone: true }]} /> },
  { of: 'List', state: 'in an order people choose', draw: () => <List label="Questions" onPlace={() => {}} acts={[{ id: 'one.remove', label: 'Remove', does: () => {} }]} rows={[{ id: 'a', name: 'Name', aside: 'Has to be answered', note: 'Text' }, { id: 'b', name: 'Do you come?', note: 'Yes or no' }, { id: 'c', name: 'What do you eat?', note: 'Fish, Soup' }]} /> },
  { of: 'List', state: 'rows that unfold', draw: () => <List label="People" rows={[{ id: 'dana', name: 'Dana', face: 'dana', end: 'Admin' }, { id: 'claude', name: 'Claude', face: 'claude', note: 'Ends in 7 days', end: 'Write' }]} unfold={(one) => <Text quiet>What {one.name} can do here.</Text>} /> },
  { of: 'QuickLook', state: 'from a list, with Space', draw: () => <Quickly /> },
  { of: 'QuickPage', state: 'in a quick look, with Space', draw: () => <Quickly /> },
  { of: 'Checklist', state: 'some done', draw: () => <Ticks /> },
  { of: 'Facts', state: 'names and values', draw: () => <Facts facts={[{ name: 'Status', value: <Tag tint="blue">Doing</Tag> }, { name: 'Owner', value: <People who={['dana']} /> }, { name: 'Due', value: 'Mon 28 Dec' }, { name: 'Commit', value: <Code>4cc534b</Code> }]} /> },
  { of: 'Covered', state: 'a sign-in', draw: () => <Covered label="Sign-in" acts={[{ id: 'cover.change', label: 'Change', does: () => {} }]} rows={[{ id: 'user', name: 'User name', value: 'sam@tidewater.example' }, { id: 'password', name: 'Password', get: () => 'correct horse battery staple' }, { id: 'code', name: 'Code', value: '492039', until: NOW + 17_000, every: 30_000 }, { id: 'none', name: 'Recovery key', value: '' }]} /> },
  { of: 'Covered', state: 'variables, with two picked', draw: () => <Covered label="Variables" names chosen={new Set(['b', 'c'])} onChoose={() => {}} rows={[{ id: 'a', name: 'DATABASE_URL', get: () => 'postgres://harbor:tide@db.example.org/boats' }, { id: 'b', name: 'PORT', get: () => '4747', note: 'Another one with this name follows, and that one counts' }, { id: 'c', name: 'A_NAME_THAT_IS_FAR_TOO_LONG_FOR_THE_ROOM_THAT_IS_THERE', get: async () => 'x' }]} /> },
  { of: 'Feed', state: 'of a folder, with what it was', draw: () => <Feed happened={[{ id: '1', who: 'lee', did: 'changed prices.csv', at: ago(4), to: '/at/prices' }, { id: '2', who: 'dana', did: 'commented', about: 'launch brief.md', at: ago(26), to: '/at/brief' }, { id: '3', who: 'claude', did: 'opened pull request 4, Say in the evening letter when the tide is low', about: 'a repository with a name that is far too long for the panel beside a list', at: ago(3, HOURS), to: '/at/code' }]} /> },
  { of: 'Feed', state: 'with someone here now', draw: () => <Feed happened={[{ id: '1', who: 'claude', did: 'is editing this', at: NOW, now: true }, { id: '2', who: 'dana', did: 'moved Launch call to 15:00', at: ago(26) }, { id: '3', who: 'lee', did: 'pushed 2 commits to code', at: ago(2, HOURS) }, { id: '4', who: 'sam', did: 'commented on "Who it is for"', at: ago(5, HOURS) }, { id: '5', who: 'dana', did: 'changed the title', at: ago(20, HOURS) }]} chosen="3" onPress={() => {}} /> },
];

export const LOOKS: Specimen[] = [
  { of: 'Summary', state: 'a picture', draw: () => <Panelled><Summary name="harbor at dusk.png" note="Picture, 8.4 MB" path="/projects/api/harbor at dusk.png" look={{ as: 'picture', picture: <Art seed={7} /> }} acts={<><Act main do={{ label: 'Open', does: () => {} }} /><Act do={{ label: 'Share', does: () => {} }} /></>}><Kept /><People who={['dana', 'sam', 'lee', 'claude']} here={['claude']} onPress={() => {}} /></Summary></Panelled> },
  { of: 'Summary', state: 'something in trouble', draw: () => <Panelled><Summary name="code" note="Repository, 184 MB" live={{ tone: 'trouble', text: '1 of 2 pull requests is failing' }} look={{ as: 'inside', inside: [{ name: 'Retry failed uploads', note: 'Claude, tests failing', tone: 'trouble' }, { name: 'Show who has the boat', note: 'Lee, ready to merge' }, { name: '3 changed files on the laptop', note: 'You, not pushed yet', tone: 'attention' }] }} /></Panelled> },
  { of: 'Steady', state: 'around what is chosen', draw: () => <Panelled><Steady id="dusk"><Summary name="harbor at dusk.png" note="Picture, 8.4 MB" look={{ as: 'picture', picture: <Art seed={7} /> }} /></Steady></Panelled> },
  { of: 'Look', state: 'a text', draw: () => <Look of={{ as: 'page', page: <><h1>Launch brief</h1><p>We open the boathouse booking service on 14 January. This page says what has to be true by then and who is looking after it.</p><h3>Who it is for</h3><p>People who already rent a boat from us, about 140 of them.</p></> }} /> },
  { of: 'Look', state: 'pictures inside', draw: () => <Look of={{ as: 'pictures', pictures: Array.from({ length: 12 }, (_, i) => <Art seed={i * 3} />) }} /> },
  { of: 'Look', state: 'nothing to show', draw: () => <Look of={{ as: 'nothing' }} lead={{ icon: NotebookText }} /> },
  { of: 'Heading', state: 'a person and a thing', draw: () => <Panelled><Heading lead={{ face: 'sam' }} name="Sam">Here since 3 Mar 2024</Heading><Heading lead={{ icon: GitBranch }} name="code">Repository, 184 MB</Heading></Panelled> },
  { of: 'Keep', state: 'on this device', draw: () => <Kept /> },
  { of: 'History', state: 'now', wide: true, draw: () => <Past start={3} /> },
  { of: 'History', state: 'an older version', wide: true, draw: () => <Past start={1} /> },
  { of: 'History', state: '342 versions', wide: true, draw: () => <Past start={210} many /> },
  { of: 'Picture', state: 'with comments on it', wide: true, draw: () => <Hung /> },
  { of: 'Picture', state: 'pointing at a spot', draw: () => <Framed><Picture src={HARBOR} name="harbor at dusk.png" placing onPlace={() => {}} /></Framed> },
  { of: 'Picture', state: 'that cannot be shown', draw: () => <Framed><Picture src="data:image/png;base64,AAAA" name="broken.png" /></Framed> },
  { of: 'Steps', state: 'in the middle, at the end, and unknown', draw: () => <ActRow><Steps at={416} of={50_000} what="picture" onStep={() => {}} /><Steps at={2} of={3} what="picture" onStep={() => {}} /><Steps at={4} of={undefined} what="picture" onStep={() => {}} /></ActRow> },
  { of: 'Largest', state: 'what uses the space', draw: () => <Look of={{ as: 'chart', chart: <Largest parts={[{ id: 'photos', name: 'photos', size: 214e9 }, { id: 'users', name: 'users', size: 70e9 }, { id: 'support', name: 'support', size: 3.8e9 }, { id: 'projects', name: 'projects', size: 256e6 }]} /> }} /> },
  { of: 'Used', state: 'with room', draw: () => <Used limit={50e9} parts={[{ id: 'scans', name: 'scans', size: 13.8e9, to: '/' }, { id: 'taxes', name: 'taxes', size: 312e6, to: '/' }, { id: 'journal', name: 'journal', size: 14e6, to: '/' }, { id: 'old', name: 'Old versions', size: 3.1e9, old: true }, { id: 'trash', name: 'Trash', size: 1.2e9, old: true }]}><Go quiet to="/">Open folder</Go></Used> },
  { of: 'Used', state: 'almost full', draw: () => <Used limit={20e9} parts={[{ id: 'files', name: 'Files', size: 14.2e9 }, { id: 'old', name: 'Old versions', size: 4.9e9, old: true }]} /> },
  { of: 'Trend', state: 'changes per day', wide: true, draw: () => <Trend name="Changes" points={Array.from({ length: 60 }, (_, i) => ({ at: ago(59 - i, DAY), value: Math.round(Math.abs(Math.sin(i / 4) * 40 + ((i * 17) % 23))) }))} /> },
  { of: 'Figure', state: 'numbers by themselves', draw: () => <Beside><Figure name="Open pull requests" value="12" note="3 wait for you" /><Figure name="Stored" value="288 GB" /></Beside> },
];

export const MARKS: Specimen[] = [
  { of: 'Tabs', state: 'the second one', draw: () => <Sides /> },
  { of: 'Section', state: 'with something at its end', draw: () => <Section title="Devices" act={<Go quiet to="/">See all</Go>}><Text>Three devices keep a copy.</Text></Section> },
  { of: 'Face', state: 'somebody, here now', draw: () => <ActRow><Face who="sam" /><Face who="claude" /><Face who="dana" here /><Face who="lee" size="large" /></ActRow> },
  { of: 'Face', state: 'somebody without an account', draw: () => <ActRow><Face who={{ name: 'Noor Aziz', address: 'noor@gullrock.example' }} /><Face who={{ name: 'sam', address: 'sam@elsewhere.example' }} size="large" /></ActRow> },
  { of: 'Faces', state: 'more than four', draw: () => <Faces who={['dana', 'sam', 'lee', 'claude', 'mika', 'noor']} here={['claude']} /> },
  { of: 'People', state: 'who has it', draw: () => <People who={['dana', 'sam', 'lee', 'claude']} onPress={() => {}} /> },
  { of: 'SyncMark', state: 'online, here, always, moving', draw: () => <ActRow><SyncMark sync="online" /><SyncMark sync="here" /><SyncMark sync="always" /><SyncMark sync="here" progress={0.64} /></ActRow> },
  { of: 'Status', state: 'every tone', draw: () => <Panelled><Status live={{ tone: 'quiet', text: 'Launch call today at 15:00' }} /><Status live={{ tone: 'moving', text: 'Sending, 31 of 48 MB' }} /><Status live={{ tone: 'attention', text: 'Two versions, pick one', from: 'budget.md' }} /><Status live={{ tone: 'trouble', text: '1 of 2 pull requests is failing' }} /><Status live={{ tone: 'someone', text: 'Claude is writing' }} /></Panelled> },
  { of: 'Tag', state: 'every tint', draw: () => <ActRow>{TINTS.map((one) => <Tag key={one} tint={one}>{one}</Tag>)}<Tag>plain</Tag><Tag onRemove={() => {}}>removable</Tag></ActRow> },
  { of: 'Count', state: 'some, many, and loud', draw: () => <ActRow><Count of={4} /><Count of={1200} /><Count of={2} loud /></ActRow> },
  { of: 'Ago', state: 'near and far', draw: () => <ActRow><Ago at={ago(3)} /><Ago at={ago(30, HOURS)} /><Ago at={ago(400, DAY)} /><Ago at={NOW + 2 * DAY} /></ActRow> },
  { of: 'Headline', state: 'with what matters marked', wide: true, draw: () => <Headline><b>Claude on my laptop</b> can open and change <Mark>everything you can</Mark>. In 30 days it <Mark full>opened things 259 times</Mark>, in 4 folders.</Headline> },
  { of: 'Text', state: 'plain, strong and quiet', draw: () => <><Text>Paste this address into <Strong>your AI app</Strong>. It brings you back here.</Text><Text quiet>For a script, <Go to="/">make a key</Go>.</Text></> },
  { of: 'Prose', state: 'a message', draw: () => <Prose text={'Bring the **long** ropes, @Sam. See [the list](/) or https://tidewater.example/crane.\n\n1. The two heavy ones\n2. `nbk open /projects`\n\n> Only until noon.\n\n<b>Not HTML</b> and [not this](javascript:alert(1))'} special={(word) => <Strong>{word}</Strong>} /> },
  { of: 'Strong', state: 'in a line', draw: () => <Text>Paste this into <Strong>your AI app</Strong>.</Text> },
  { of: 'Code', state: 'in a line', draw: () => <Text>Lee merged <Code>4cc534b</Code> into <Code>main</Code>.</Text> },
  { of: 'Go', state: 'in a line, and at the end of a section', draw: () => <ActRow><Go to="/">Dana</Go><Go quiet to="/">See all</Go></ActRow> },
  { of: 'Beside', state: 'two parts', wide: true, draw: () => <Beside><Section title="Devices"><Text quiet>Three keep a copy.</Text></Section><Section title="Signing in"><Text quiet>With a passkey.</Text></Section></Beside> },
  { of: 'Copy', state: 'an address', draw: () => <Copy text="https://tidewater.example/mcp" /> },
  { of: 'Embed', state: 'part of a file, with something to do', wide: true, draw: () => <Embed name="lease.pdf" note="page 3 of 12" to="/lease.pdf" lead={{ icon: FileText }} end={<Act quiet do={{ label: 'Next page', icon: ChevronRight, does: () => {} }} />}><Prose text={'The boathouse is let until the end of March.\n\n- Rent on the first\n- Heating is on us'} /></Embed> },
  { of: 'Embed', state: 'only a name, and what is going on', wide: true, draw: () => <Embed name="talk" to="/talk" lead={{ icon: MessageCircle }} live={{ tone: 'quiet', text: '4 new' }} /> },
  { of: 'EmbedPicture', state: 'nothing around it', wide: true, draw: () => <EmbedPicture src={HARBOR} name="harbor at dusk.png" to="/harbor" instead={<Text>harbor at dusk.png</Text>} /> },
  { of: 'Printed', state: 'while more comes', wide: true, draw: () => <Printed label="What the job printed" live text={`$ cargo test\n   Compiling harbor v0.4.0\n\u001b[32m    Finished\u001b[0m in 12.4 s\n\nrunning 3 tests\ntest tides::high ... \u001b[32mok\u001b[0m\ntest tides::low ... \u001b[1;31mFAILED\u001b[0m\n\u001b[33mwarning\u001b[0m: the jetty is \u001b[2m(probably)\u001b[0m wet\n\u001b[34mnote\u001b[0m: a line that is far too long for a phone and goes on for quite a while until it reaches the other side of the harbor\n`} /> },
  { of: 'Printed', state: 'long, without its beginning', wide: true, draw: () => <Printed label="A long one" before="Only the end is here." text={Array.from({ length: 400 }, (_, i) => `line ${i + 1} of what it said`).join('\n')} /> },
  { of: 'Printed', state: 'nothing', wide: true, draw: () => <Printed label="Nothing" text="" /> },
  { of: 'EmbedEmpty', state: 'waiting, closed, offline, broken', wide: true, draw: () => <>{(['waiting', 'closed', 'away', 'broken'] as const).map((why) => <EmbedEmpty key={why} why={why} />)}</> },
  { of: 'Canvas', state: 'an empty frame', draw: () => <Canvas reason="Shows the frame in the workbench" label="A drawing"><Art seed={3} /></Canvas> },
];

/** A picture with an address, which `Art` has not. */
const HARBOR = `data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="800"><defs><linearGradient id="a" x2="0" y2="1"><stop stop-color="#20344a"/><stop offset=".6" stop-color="#6f93a8"/><stop offset=".62" stop-color="#dfe3d3"/><stop offset="1" stop-color="#20344a"/></linearGradient></defs><rect width="1200" height="800" fill="url(#a)"/><circle cx="300" cy="280" r="60" fill="#fff4dc"/></svg>')}`;
function Framed({ children }: { children: React.ReactNode }) {
  return <div style={{ height: 260, display: 'flex', flexDirection: 'column' }}>{children}</div>;
}
function Hung() {
  const [chosen, setChosen] = useState<string | null>('boats');
  return <div style={{ height: 420, display: 'flex', flexDirection: 'column' }}><Picture src={HARBOR} name="harbor at dusk.png" pins={[{ id: 'boats', who: 'lee', text: 'Can we lose these two?', x: 0.63, y: 0.6 }, { id: 'sky', who: 'claude', text: 'Keep this corner empty', x: 0.82, y: 0.24 }]} chosen={chosen} onChoose={setChosen} /></div>;
}

function Panelled({ children }: { children: React.ReactNode }) {
  return <div className="nb-panel-in">{children}</div>;
}
function Kept() {
  const [always, setAlways] = useState(false);
  return <Keep sync={always ? 'always' : 'here'} onKeep={setAlways} />;
}
function Ticks() {
  const [items, setItems] = useState([{ id: 'a', name: 'Bring the ropes', done: true }, { id: 'b', name: 'Check the life jackets', done: false }, { id: 'c', name: 'Call the harbor about Friday', done: false }]);
  return <Checklist label="Before leaving" items={items} onTick={(item, done) => setItems((all) => all.map((one) => (one.id === item.id ? { ...one, done } : one)))} />;
}
function Sides() {
  const [at, setAt] = useState<'talk' | 'changes' | 'checks'>('changes');
  return <Tabs label="Pull request" at={at} onGo={setAt} tabs={[{ id: 'talk', name: 'Talk', count: 4 }, { id: 'changes', name: 'Changes', count: 12 }, { id: 'checks', name: 'Checks' }]} />;
}
