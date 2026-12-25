// The guide an AI reads before it writes an app. The list of components is made
// from the table that checks them, and a test runs both examples.

import { ICONS, PARTS, type Prop, type Props, type Shape, TINTS } from './parts.ts';

const shape = (is: Shape): string => {
  if (typeof is === 'string') return { text: 'text', number: 'number', bool: 'bool', moment: 'milliseconds', icon: 'icon', tint: 'tint', user: 'user ID', values: '{}', does: 'function' }[is];
  if ('one' in is) return is.one.map((one) => `'${one}'`).join(' | ');
  if ('list' in is) return `[${shape(is.list)}]`;
  return `{ ${props(is.of)} }`;
};
const one = (name: string, prop: Prop): string => {
  const may = prop.must ? name : `${name}?`;
  if (prop.is === 'does') return `${may}(${prop.about?.includes(' ') && !prop.about.includes(',') ? '' : (prop.about ?? '')})`;
  // Text needs no word of its own. Most of it is.
  const about = [prop.is === 'text' ? '' : shape(prop.is), prop.about ?? ''].filter(Boolean).join(', ');
  return about ? `${may}: ${about}` : may;
};
const props = (all: Props): string => Object.entries(all).map(([name, prop]) => one(name, prop)).join('; ');

const parts = Object.entries(PARTS).map(([name, part]) => `- \`${name}\`${part.holds || part.words ? ' (has children)' : ''}: ${part.about}${Object.keys(part.props).length > 0 ? ` Props: ${props(part.props)}.` : ''}`).join('\n');

export const LEND = `export const uses = { tools: { at: '/workshop/Tools', may: 'write' } };

export default function App() {
  const { rows, loading, error } = useRows('tools', { sort: ['title'] });
  const [lending, setLending] = useState(null);
  const me = useMe();
  if (loading) return <Loading />;
  if (error) return <Strip tone="trouble">{error}</Strip>;
  const out = rows.filter((row) => row.status === 'Lent');
  return (
    <>
      <Headline><Strong>{out.length}</Strong> of {rows.length} tools are lent.</Headline>
      {rows.length === 0 ? <Nothing title="No tools yet" /> : (
        <List
          label="Tools"
          rows={rows.map((row) => ({ id: row.id, name: row.title, icon: 'tool', note: row.status === 'Lent' ? 'Back ' + day(row.back) : 'Here' }))}
          acts={[
            { label: 'Lend', main: true, only: rows.filter((row) => row.status !== 'Lent').map((row) => row.id), does: (id) => setLending(id) },
            { label: 'It is back', main: true, only: out.map((row) => row.id), does: async (id) => { await act('tools', 'set', { status: 'Here', back: null }, id); say('Thank you'); } },
          ]}
        />
      )}
      {lending && (
        <Dialog title="Lend it" onClose={() => setLending(null)}>
          <Form
            fields={[{ id: 'who', name: 'To', holds: 'user', required: true }, { id: 'back', name: 'Back on', holds: 'date', required: true }]}
            start={{ who: me.id, back: today(7) }}
            does="Lend"
            onSave={async (values) => {
              if (values.back < today()) return { back: 'This day is over' };
              await act('tools', 'set', { status: 'Lent', who: values.who, back: values.back }, lending);
              setLending(null);
            }}
          />
        </Dialog>
      )}
    </>
  );
}`;

export const WEEK = `export const uses = {
  shifts: { at: '/shop/Shifts' },
  jobs: { at: '/shop/Jobs', may: 'write' },
};

export default function App() {
  const [at, setAt] = useState(today());
  const { events, loading } = useEvents('shifts', { from: at, to: at });
  const { rows, error } = useRows('jobs', { filter: { field: 'day', is: 'on', value: at } });
  return (
    <>
      <PickDay label="Day" value={at} onPick={setAt} />
      <Beside>
        <Figure name="Shifts" value={events.length} />
        <Figure name="Jobs left" value={rows.filter((row) => !row.done).length} />
      </Beside>
      <Section title="Who works">
        {loading ? <Loading /> : events.length === 0 ? <Nothing title="Nobody works that day" /> : (
          <List label="Shifts" rows={events.map((one) => ({ id: one.id + one.key, name: one.title, end: clock(one.start) || 'All day' }))} />
        )}
      </Section>
      <Section title="To do">
        {error ? <Strip tone="trouble">{error}</Strip> : (
          <Checklist label="Jobs" items={rows.map((row) => ({ id: row.id, name: row.title, done: !!row.done }))} onTick={(id, done) => act('jobs', 'done', { done }, id)} />
        )}
      </Section>
    </>
  );
}`;

export const GUIDE = `# How to write an app

An app is one file that ends in \`.applet\`: a React component in JSX. Everything it can use has a name already, so there are no imports, no HTML tags, no styles and no links. It works for everybody who can open the file, with what they can open themselves.

1. \`node_describe\` every table and calendar it uses. That gives the IDs of the fields and what the actions take. \`node_query\` one or two records to see real values.
2. \`node_create\` the file with \`text\`, next to what it uses: \`{"in": "/workshop", "name": "lend a tool.applet", "text": "…"}\`. If you made an empty one to read this, \`node_write\` it.
3. \`node_call\` its action \`try\`. The answer is the page in words, or what is wrong and on which line. With \`steps\` it is used first, and \`would\` says what it would change. Nothing is really changed, so the page still shows what is there now, and rules of a table do not run. \`clock\` is the time in there, in your zone.
4. Correct it with \`node_edit\`, and try again. Try every button once.

Steps: \`{"press": "Lend", "on": "Drill"}\` (\`on\` is a row), \`{"press": "Add"}\`, \`{"fill": {"Back on": "2026-12-31"}}\` (also saves the form), \`{"open": "Drill"}\`, \`{"pick": "Week"}\` or a day, \`{"tick": "Oil the saw"}\`, \`{"move": "Drill", "to": "Lent"}\`, \`{"switch": "Only mine"}\`, \`{"find": "saw"}\`.

## Places

\`uses\` lists every place, by a name for the code. \`at\` is a path or a ref, and a ref goes on working when something is renamed. \`may\` is \`'read'\` or \`'write'\`. Write it out in full: it is read without running the app. Whoever opens the app is asked to agree to this list, so ask for as little as it needs. Mail, private messages, other apps and other people's own folders cannot be used.

## Looking

Each gives \`loading\` and \`error\` too, and stays up to date by itself. At most 1,000 things come at once, which is also what you get without a \`limit\`. Values can differ from those of \`node_query\`, so show them once with \`try\`.

- \`useRows(place, { filter, sort, search, view, limit, archived })\` for a table: \`rows\`, each \`{ id, done, …values by field ID }\`, and \`fields\`, each \`{ id, name, type, options }\`. Choices are their names, and \`options\` has those in their order. People are user IDs, days are \`'2026-12-24'\`. A filter is \`{ field, is, value }\` or \`{ all: [...] }\` or \`{ any: [...] }\`. \`is\` can be \`is\`, \`is_not\`, \`has\`, \`empty\`, \`filled\`, \`above\`, \`below\`, \`on\`, \`before\`, \`after\`, \`any_of\`. A value can be \`'today'\` or \`'me'\`. \`sort\` is \`['due']\` or \`[{ field: 'due', down: true }]\`.
- \`useEvents(place, { from, to, text })\` for a calendar: \`events\`, each \`{ id, key, title, start, end, place, tags, status, repeats, by }\`, by when they start. \`from\` and \`to\` are days, both included, or times. \`start\` and \`end\` are milliseconds, or days if it takes whole days. A repeating event is there once for each time, with the same \`id\` and another \`key\`. So give rows the id \`one.id + one.key\`, and send \`key\` in the input to change only that one. Its notes are in \`useRecords(place, 'event')\`.
- \`useRecords(place, type, { only, sort, limit })\` for any other kind: \`records\`, each \`{ id, …fields }\`. For example \`useRecords('rows', 'event', { only: [{ field: 'first', is: 'at_least', value: Date.now() }], sort: [{ field: 'first' }] })\`. \`is\` can be \`equal\`, \`not\`, \`one_of\`, \`below\`, \`at_least\`, \`has\`, \`missing\`, \`there\`.
- \`useText(place)\` for a file: \`text\`. \`useInside(place)\` for a folder: \`files\`.
- \`usePeople()\` gives \`[{ id, name }]\`, \`useMe()\` one of them.

## Changing

\`await act(place, action, input, on)\` uses an action from \`node_describe\`. \`on\` is the ID of the record, for an action that has one. It needs \`may: 'write'\`, and works only after somebody pressed something. If it is refused, the person is told why, and what comes after it is not done. The page shows by itself that it can be taken back.

- Tables: \`add\`, \`add_many\`, \`set\` (on a row), \`change\`, \`move\`, \`done\` (on a row), \`copy\`, \`archive\`, \`remove\` (\`{ rows: [id] }\`).
- Calendars: \`add\`, \`change\`, \`move\`, \`remove\` (on an event). Without guests. Send a time as \`new Date(at).toISOString()\`, with the \`zone\` of the place, such as \`'Europe/Oslo'\`.
- Notes: \`add\`, \`tick\`, \`replace\`. Channels: \`send\`.
- Web and mail addresses and files are refused, wherever they are.

## Also

- \`say('Saved')\` tells the person something for a moment.
- \`today()\` is \`'2026-12-24'\`, \`today(1)\` the day after. \`day(x)\` writes a day or time as \`Tomorrow\` or \`Thu 24 Dec\`, \`clock(x)\` as \`09:30\`.
- From React: \`useState\`, \`useEffect\`, \`useMemo\`, \`useCallback\`, \`useRef\`, \`useReducer\`.

## Components

The page brings its own title. Begin with what matters most. Show \`Loading\`, \`Nothing\` and errors. Never ask "are you sure": every change can be taken back. A \`?\` means that it can be left out, and a prop without a type is text. \`label\` says what something is to somebody who cannot see it.

${parts}

Icons: ${ICONS.join(', ')}. Tints: ${TINTS.join(', ')}.

## An app for one table

\`\`\`jsx
${LEND}
\`\`\`

## An app for a calendar and a table

\`\`\`jsx
${WEEK}
\`\`\`
`;
