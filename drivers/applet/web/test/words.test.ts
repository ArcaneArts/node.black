// The server's way of trying an app, run here in a bare engine as well: a context
// with the language and nothing else.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import vm from 'node:vm';
import type { Output, Step } from '../src/kit/words.ts';
import { LEND, WEEK } from '../src/kit/guide.ts';
import { kitForServer } from '../tools/build.ts';

const kit = await kitForServer();
const NOW = Date.UTC(2026, 11, 25, 9);
const field = (id: string, holds: unknown) => ({ id, name: id, holds });
const WORLD: Record<string, unknown> = {
  me: { user: { id: 'sam' }, top: { ref: 'node:top' }, users: 'node:users' },
  avatars: { items: [{ id: 'sam', name: 'Sam' }, { id: 'dana', name: 'Dana' }] },
  'describe /boats': { entry: { ref: 'node:b1', name: 'Boats', kind: 'table', level: 'write', above: [] }, kind: { id: 'table', records: [], actions: [{ id: 'add', needs: 'write', undo: 'automatic', input: [field('title', 'text'), field('status', 'text'), field('photo', 'blob')] }, { id: 'set', on: 'row', needs: 'write', undo: 'automatic', input: [field('status', 'text')] }] } },
  'call node:b1': { reply: { rows: [{ id: 'r1', values: { title: 'Plover', status: 'out', due: '2026-12-26' } }, { id: 'r2', values: { title: 'Heron', status: 'in' } }], fields: [{ id: 'title', name: 'Title', type: 'text' }, { id: 'status', name: 'Status', type: 'status', options: [{ id: 'out', name: 'On the water' }, { id: 'in', name: 'Here' }] }], count: 2 } },
};

Object.assign(WORLD, {
  'describe /avatars/sam/mail': { entry: { ref: 'node:m1', name: 'mail', kind: 'inbox', level: 'write', above: [] }, kind: { id: 'inbox', records: [], actions: [] } },
  'describe /avatars': { entry: { ref: 'node:users', name: 'avatars', kind: 'folder', level: 'read', above: [{ ref: 'node:top', name: 'Tidewater' }] }, kind: { id: 'folder', records: [], actions: [] } },
  'describe /avatars/dana/Boats': { entry: { ref: 'node:d1', name: 'Boats', kind: 'table', level: 'write', above: [{ ref: 'node:top', name: 'Tidewater' }, { ref: 'node:users', name: 'avatars' }, { ref: 'node:dana', name: 'dana' }] }, kind: { id: 'table', records: [], actions: [] } },
  'describe /keys': { entry: { ref: 'node:v1', name: 'keys', kind: 'vault', level: 'write', above: [] }, kind: { id: 'vault', records: [], actions: [] } },
});

const DONE = { id: 'done', on: 'row', needs: 'write', undo: 'automatic', input: [field('done', 'bool')] };
Object.assign(WORLD, {
  'describe /workshop/Tools': { entry: { ref: 'node:t1', name: 'Tools', kind: 'table', level: 'write', above: [] }, kind: { id: 'table', records: [], actions: [{ id: 'set', on: 'row', needs: 'write', undo: 'automatic', input: [field('status', 'text'), field('back', 'date'), field('who', 'user')] }] } },
  'call node:t1': { reply: { rows: [{ id: 'r1', values: { title: 'Drill', status: 'lent', back: '2026-12-26' } }, { id: 'r2', values: { title: 'Saw', status: 'here' } }], fields: [{ id: 'status', name: 'Status', type: 'status', options: [{ id: 'lent', name: 'Lent' }, { id: 'here', name: 'Here' }] }], count: 2 } },
  'describe /shop/Shifts': { entry: { ref: 'node:s1', name: 'Shifts', kind: 'calendar', level: 'write', above: [] }, kind: { id: 'calendar', records: [], actions: [] } },
  'call node:s1': { reply: { events: [{ id: 'e1', key: 'k', title: 'Lee', start: NOW, end: NOW + 3_600_000 }] } },
  'describe /shop/Jobs': { entry: { ref: 'node:j1', name: 'Jobs', kind: 'table', level: 'write', above: [] }, kind: { id: 'table', records: [], actions: [DONE] } },
  'call node:j1': { reply: { rows: [{ id: 'r1', values: { title: 'Sweep', done: false } }], fields: [], count: 1 } },
});

function tryIt(text: string, steps: Step[] = []): Output {
  const answers: Record<string, unknown> = {};
  for (let round = 0; round < 9; round += 1) {
    const context = vm.createContext({}, { microtaskMode: 'afterEvaluate' });
    const run = (code: string): unknown => vm.runInContext(code, context, { timeout: 5000 });
    run(`${kit}; globalThis.kit = kit;`);
    run(`kit.begin(${JSON.stringify(JSON.stringify({ text, now: NOW, ahead: 60, zone: 'Europe/Oslo', answers, steps }))})`);
    for (let i = 0; i < 1000 && run('kit.turn()'); i += 1);
    const out = JSON.parse(run('kit.end()') as string) as Output;
    if (out.wants.length === 0) return out;
    for (const { key, op, input } of out.wants) {
      const { ref } = input as { ref?: string };
      const found = WORLD[ref ? `${op} ${ref}` : op];
      answers[key] = found ? { ok: found } : { error: 'There is nothing here.' };
    }
  }
  throw new Error('it never stops asking');
}

const BOATS = `export const uses = { boats: { at: '/boats', may: 'write' } };
export default function App() {
  const { rows, loading } = useRows('boats');
  const [open, setOpen] = useState(false);
  if (loading) return <Loading />;
  const out = rows.filter((row) => row.status === 'On the water');
  return <>
    <Headline><Strong>{out.length}</Strong> of {rows.length} boats are out.</Headline>
    <List label="Boats" rows={rows.map((row) => ({ id: row.id, name: row.title, note: row.status, end: day(row.due) }))}
      acts={[{ label: 'Bring back', does: (id) => act('boats', 'set', { status: 'Here' }, id) }]} />
    <Act main label="Add a boat" icon="plus" does={() => setOpen(true)} />
    {open && <Dialog title="A new boat" onClose={() => setOpen(false)}>
      <Form fields={[{ id: 'title', name: 'Name', holds: 'text', required: true }]} does="Add it" onSave={async (values) => {
        if (values.title === 'Plover') return { title: 'There is one already' };
        await act('boats', 'add', values); setOpen(false); say('Added ' + values.title);
      }} />
    </Dialog>}
  </>;
}`;

test('an app is said in words', () => {
  const it = tryIt(BOATS);
  assert.deepEqual([it.wrong, it.uses, it.not], [undefined, ['boats: Boats, write'], []]);
  assert.deepEqual(it.screen, ['# 1 of 2 boats are out.', 'List "Boats", 2 rows, each has [Bring back]', '  - Plover · On the water · Tomorrow', '  - Heron · Here', '[Add a boat]']);
});

test('and used, without changing anything', () => {
  const it = tryIt(BOATS, [{ press: 'bring back', on: 'Plover' }, { press: 'Add a boat' }, { fill: { Name: 'Plover' } }, { fill: {} }, { fill: { Name: 'Tern' } }, { press: 'Fly' }]);
  assert.deepEqual(it.would, ['set in boats, on r1: {"status":"Here"}', 'add in boats: {"title":"Tern"}']);
  assert.deepEqual(it.said, ['Added Tern']);
  assert.deepEqual(it.not, ['The form stays open: Name: There is one already.', 'The form stays open: Name is needed.', 'There is no Fly here. There is "Add a boat".']);
  assert.equal(it.clock, 'Today 10:00, Europe/Oslo');
});

test('a mistake is told in words that help', () => {
  const app = (inside: string, before = '') => `export const uses = { boats: { at: '/boats' } };\nexport default function App() { ${before} return ${inside}; }`;
  for (const [text, says] of [
    [app('<List label="x" rows={[{ id: 1, title: "a" }]} />'), /<List>: rows\[0\]\.title means nothing here\. There are id, name/],
    [app('<Act label="x" onClick={() => {}} />'), /<Act>: onClick means nothing here/],
    [app('<Text style="a">x</Text>'), /style means nothing here\. There are quiet, small/],
    [app('<Text>{nope}</Text>'), /nope/],
    [app('<Text>{n}</Text>', 'const [n, set] = useState(0); set(n + 1);'), /Too many re-renders|#301/],
    [app('<Text>{{ a: 1 }}</Text>'), /Objects are not valid|#31/],
  ] as const) assert.match(tryIt(text).wrong ?? 'nothing', says, text);
  assert.match(tryIt(app('<Text>{useRows("ships").error ?? ""}</Text>')).screen.join(), /There is no ships in `uses`/);
  const refused = tryIt(`${app('<Act label="Go" does={() => act("boats", "add", { title: "x" }).catch((e) => say(e.message))} />')}`, [{ press: 'Go' }]);
  assert.deepEqual([refused.would, refused.said], [[], ['The app was only given Read here.']]);
  // Nobody caught this one. It is no mistake of the app, so the app goes on.
  const told = tryIt(app('<Act label="Go" does={() => act("boats", "add", { title: "x" })} />'), [{ press: 'Go' }]);
  assert.deepEqual([told.wrong, told.said, told.not], [undefined, ['The app was only given Read here.'], ['add in boats was refused: The app was only given Read here.']]);
  const late = tryIt("export default function App() {\n  const gone = undefined;\n  return (\n    <Text>\n      {gone.name}\n    </Text>\n  );\n}");
  assert.match(late.wrong ?? '', /^Line 5: TypeError: /);
});

test('what an app can never use is said while it is made', () => {
  const app = (at: string) => `export const uses = { it: { at: '${at}' } };\nexport default () => <Text>{useRecords('it', 'message').error ?? 'open'}</Text>;`;
  const mail = tryIt(app('/avatars/sam/mail'));
  assert.deepEqual([mail.uses, mail.screen], [['it: mail. An app cannot use mail'], ['An app cannot use it.']]);
  const vault = tryIt(app('/keys'));
  assert.deepEqual(vault.uses, ['it: keys. An app cannot use this']);
});

test('values are held against the fields, as the table would', () => {
  const app = (input: string) => `export const uses = { jobs: { at: '/shop/Jobs', may: 'write' } };\nexport default () => <Act label="Go" does={() => act('jobs', 'done', ${input}, 'r1')} />;`;
  const wrong = (input: string) => tryIt(app(input), [{ press: 'Go' }]).not.join();
  assert.equal(wrong('{ done: true }'), '');
  assert.match(wrong("{ done: 'yes' }"), /done takes true or false/);
  assert.match(wrong('{ done: undefined }'), /done is undefined, so it is left out/);
  assert.match(wrong('{ dun: true }'), /takes no dun/);
});

test('every kind of step does something', () => {
  const app = `export default function App() {
    const [at, setAt] = useState(today()); const [open, setOpen] = useState(true); const [got, setGot] = useState('');
    return <><PickDay label="Day" value={at} onPick={setAt} /><Text>{got}</Text>
      {open && <Form does="Save" onCancel={() => setOpen(false)} onSave={(v) => setGot(JSON.stringify(v))} fields={[{ id: 'b', name: 'Boat', holds: 'choice', options: [{ id: 'h6', name: 'Hull 6' }] }, { id: 't', name: 'At', holds: 'time' }, { id: 'n', name: 'Weight', holds: 'number', unit: 'kg', help: 'Dry' }]} />}
      <Board label="Stages" lanes={[]} acts={[{ label: 'Weigh', does: () => {} }]} /></>; }`;
  const it = tryIt(app, [{ pick: '2027-01-07' }, { fill: { Boat: 'hull 6', At: '2026-12-25T12:00:00Z', Weight: 39.4 } }, { fill: { Boat: 'Hull 7' } }, { fill: { Weight: '39,4' } }]);
  assert.equal(it.wrong, undefined);
  assert.deepEqual(it.screen, ['Day: 2027-01-07', `{"b":"h6","t":${Date.UTC(2026, 11, 25, 12)},"n":39.4}`, 'Form', '  Boat: one of Hull 6', '  At: time', '  Weight: number, in kg (Dry)', '  [Save] [Cancel]', 'Board "Stages", each has [Weigh]']);
  assert.deepEqual(it.not, ['There is no Hull 7 here. There is "Hull 6".', 'There is no number 39,4 here. There is "12.5".']);
  assert.ok(!tryIt(app, [{ press: 'Cancel' }]).screen.includes('Form'));
});

test('time is the time where the person is', () => {
  const it = tryIt("export default () => <Text>{today()} {clock(Date.now())} {new Date().getHours()} {new Date(2026, 11, 25, 8, 5).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })} {day('2026-12-24')} {day('2027-01-02')}</Text>");
  assert.deepEqual([it.wrong, it.screen], [undefined, ['2026-12-25 10:00 10 08:05 Yesterday Sat 2 Jan 2027']]);
});

test('an app that never ends is stopped', () => {
  const it = tryIt("export default function App() { const [n, set] = useState(0); useEffect(() => { const t = setInterval(() => set((n) => n + 1), 10); return () => clearInterval(t); }, []); return <Text>{n}</Text>; }");
  assert.equal(it.wrong, undefined);
});

test('both examples in the guide work, with every button', () => {
  const lend = tryIt(LEND, [{ press: 'Lend', on: 'Saw' }, { fill: { 'Back on': '2026-12-01' } }, { fill: {} }, { press: 'It is back', on: 'Drill' }, { press: 'Lend', on: 'Drill' }]);
  assert.deepEqual([lend.wrong, lend.not], [undefined, ['The form stays open: Back on: This day is over.', 'There is no Lend for Drill here. There is "It is back".']]);
  assert.deepEqual(lend.screen.slice(0, 3), ['# 1 of 2 tools are lent.', 'List "Tools", 2 rows, each has [Lend] [It is back]', '  - Drill · Back Tomorrow']);
  assert.deepEqual(lend.would, ['set in tools, on r2: {"status":"Lent","who":"sam","back":"2027-01-01"}', 'set in tools, on r1: {"status":"Here","back":null}']);
  const week = tryIt(WEEK, [{ tick: 'Sweep' }]);
  assert.deepEqual([week.wrong, week.not, week.would], [undefined, [], ['done in jobs, on r1: {"done":true}']]);
  assert.ok(week.screen.includes('  - Lee · 10:00') && week.screen.includes('Jobs left: 1'), week.screen.join('\n'));
});
