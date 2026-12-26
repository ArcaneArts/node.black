import { FolderInput } from 'lucide-react';
import { useState } from 'react';
import { Act, type Address, Addresses, Appearance, type Field, Find, Form, Found, type Lead, Month, OneOf, PickColor, PickOne, PickPerson, PickTime, type Setting, Settings, type Shade, show, SomeOf, Switch, type Tint } from '../../src/index.ts';
import type { Specimen } from '../bench.ts';
import { DAY, EVERYONE, MovePlace, NOW } from '../sample.tsx';

const PUTS = [{ text: '{start.subject}', name: 'Subject of the mail', group: 'mail' }, { text: '{start.from}', name: 'Who sent it', group: 'mail' }, { text: '{row|link}', name: 'A link to the new row', group: 'row' }];
const EVENT: Field[] = [
  { id: 'title', name: 'Title', holds: 'text', required: true, example: 'Lunch with Dana' },
  { id: 'start', name: 'Starts', holds: 'time', required: true },
  { id: 'who', name: 'With', holds: { many: 'user' }, people: EVERYONE },
  { id: 'repeats', name: 'Repeats', holds: { one_of: ['never', 'day', 'week', 'month'] }, options: { never: { name: 'Never' }, day: { name: 'Daily' }, week: { name: 'Weekly' }, month: { name: 'Monthly' } } },
  { id: 'days', name: 'On these days', holds: { many: { one_of: ['Mon', 'Tue', 'Wed', 'Thu', 'Fri'] } }, when: (now) => now.repeats === 'week' },
  { id: 'calendar', name: 'Calendar', holds: { one_of: ['launch', 'boats', 'mine'] }, required: true, options: { launch: { tint: 'blue' }, boats: { tint: 'teal' }, mine: { tint: 'orange' } } },
  { id: 'length', name: 'Length', holds: 'number', unit: 'minutes' },
  { id: 'until', name: 'Until', holds: 'date' },
  { id: 'code', name: 'Password', holds: 'secret' },
  { id: 'notes', name: 'Notes', holds: 'text', long: true },
  { id: 'papers', name: 'Files', holds: { many: 'blob' } },
  { id: 'remind', name: 'Remind me', holds: 'bool', help: '10 minutes before' },
];

function Held<T>({ start, children }: { start: T; children: (now: T, set: (to: T) => void) => React.ReactNode }) {
  const [now, set] = useState(start);
  return children(now, set);
}
const STATUS = (['To do', 'Doing', 'Waiting for the harbor', 'In review', 'Done', 'Dropped', 'Later', 'Never'] as const).map((name, i) => ({ id: name, name, tint: (['pink', 'blue', 'yellow', 'purple', 'green', 'red', 'teal', 'orange'] as const satisfies readonly Tint[])[i], not: name === 'Never' ? 'Needs Admin' : undefined }));

const OTHERS = [
  { id: 'noor', name: 'Noor Aziz', face: 'noor', address: 'noor@example.org' },
  { id: 'mika', name: 'Mika Holm', face: 'mika', address: 'mika@holm.example' },
  { id: 'milo', name: 'Milo Brandt', face: 'milo', address: 'milo@example.org' },
  { id: 'office', name: 'Harbor office', face: 'office', address: 'office@harbor.example' },
];
export const reach = (typed: string) => OTHERS.filter((one) => `${one.name} ${one.address}`.toLowerCase().includes(typed.toLowerCase()));

const HARBOR: Setting[] = [
  { id: 'title', name: 'title', above: -1, level: 0, holds: 'text', value: 'Harbor lights' },
  { id: 'since', name: 'since', above: -1, level: 0, holds: 'date', value: '1987-06-05' },
  { id: 'lights', name: 'lights', aside: 'used in other places too', above: -1, level: 0, holds: 'section', value: '', on: true },
  { id: 'on', name: 'enabled', above: 2, level: 1, holds: 'bool', value: 'yes', on: true },
  { id: 'color', name: 'color', above: 2, level: 1, holds: 'color', value: '#FFAA00' },
  { id: 'hours', name: 'hours', aside: '2', above: 2, level: 1, holds: 'section', value: '', on: true },
  { id: 'h1', name: 1, above: 5, level: 2, holds: 'number', value: '6', takes: true },
  { id: 'h2', name: 2, above: 5, level: 2, holds: 'number', value: '18', takes: true },
  { id: 'h+', name: 3, above: 5, level: 2, holds: 'add', value: 'number' },
  { id: 'note', name: 'a note with a name that is far too long for the room there is', above: 2, level: 1, holds: 'long', value: 'Switch them on by hand\nwhen it is foggy.' },
  { id: 'none', name: 'nothing', above: 2, level: 1, holds: 'nothing', value: '' },
  { id: 'code', name: 'inherits', above: 2, level: 1, holds: 'code', value: '*defaults', not: 'It repeats another place in this file.' },
  { id: 'boats', name: 'boats', aside: '12', above: -1, level: 0, holds: 'section', value: '', on: false },
];
const setting = (rows: readonly Setting[], id: string, to: string | boolean) => rows.map((one) => (one.id !== id ? one : typeof to === 'boolean' ? { ...one, on: to, value: to ? 'yes' : 'no' } : { ...one, value: to }));

export const ASK: Specimen[] = [
  {
    of: 'Settings', state: 'every kind of value', wide: true, draw: () => (
      <Held start={HARBOR as readonly Setting[]}>
        {(now, set) => <div style={{ height: 620 }}><Settings label="Harbor" rows={now} onFold={() => {}} onCode={() => {}} onTake={(row) => { set(now.filter((one) => one.id !== row.id)); return undefined; }} onAdd={() => 'Nothing more fits'} onSet={(row, to) => { if (row.holds === 'number' && !/^\d+$/.test(String(to))) return 'This has to be a number.'; set(setting(now, row.id, to)); return undefined; }} /></div>}
      </Held>
    ),
  },
  { of: 'Settings', state: 'only to read', wide: true, draw: () => <div style={{ height: 420 }}><Settings label="Harbor" locked rows={HARBOR.filter((one) => one.holds !== 'add')} onFold={() => {}} onSet={() => undefined} /></div> },
  { of: 'Form', state: 'every kind of field', draw: () => <Form fields={EVENT} start={{ title: 'Launch call', start: NOW + 5 * 3_600_000 - 40 * 60_000, who: ['dana', 'claude'], repeats: 'week', days: ['Thu'], calendar: 'launch', length: 30, until: '2027-01-14', code: 'abcdefgh', remind: true }} does="Save" onCancel={() => {}} onSave={() => {}} /> },
  { of: 'Form', state: 'empty, press the button to see what is missing', draw: () => <Form fields={EVENT.slice(0, 3)} does="Make the event" onCancel={() => {}} onSave={() => {}} /> },
  { of: 'Form', state: 'in steps', draw: () => <Form fields={EVENT} steps={[{ name: 'What', fields: ['title', 'calendar'] }, { name: 'When', fields: ['start', 'repeats', 'days'] }]} does="Make the event" onCancel={() => {}} onSave={() => {}} /> },
  { of: 'Form', state: 'with values to put in', draw: () => <Form fields={[{ id: 'title', name: 'Title', holds: 'text', required: true, puts: PUTS }, { id: 'text', name: 'Text', holds: 'text', long: true, puts: PUTS }]} start={{ title: 'New: ' }} does="Add the step" onCancel={() => {}} onSave={() => {}} /> },
  { of: 'OneOf', state: 'with notes', draw: () => <Held start={'write' as 'read' | 'write' | 'admin'}>{(now, set) => <OneOf label="What they can do" value={now} onPick={set} careful options={[{ id: 'read', name: 'Read', note: 'Open and download everything inside' }, { id: 'write', name: 'Write', note: 'Also add, change, comment, and move to the trash' }, { id: 'admin', name: 'Admin', not: 'Only an Admin can give this' }]} />}</Held> },
  { of: 'OneOf', state: 'on one line', draw: () => <Held start={'week' as 'day' | 'week' | 'month'}>{(now, set) => <OneOf label="View" value={now} onPick={set} options={[{ id: 'day', name: 'Day' }, { id: 'week', name: 'Week' }, { id: 'month', name: 'Month' }]} />}</Held> },
  { of: 'SomeOf', state: 'with colors', draw: () => <Held start={['launch', 'boats']}>{(now, set) => <SomeOf label="Calendars" value={now} onPick={set} options={[{ id: 'launch', name: 'launch', tint: 'blue' }, { id: 'boats', name: 'boats', tint: 'teal' }, { id: 'mine', name: 'mine', tint: 'orange' }]} />}</Held> },
  { of: 'Switch', state: 'on, and not allowed', draw: () => <Held start={true}>{(now, set) => <div className="nb-panel-in"><Switch name="Always sync" note="Kept on this Mac, and works without a connection." on={now} onSwitch={set} /><Switch name="People from above" on={false} onSwitch={set} not="Needs a connection" /></div>}</Held> },
  { of: 'Appearance', state: 'a folder', draw: () => <Held start={{ folder: 'filled', shade: { hue: 180, saturation: 100 }, sign: { emoji: '⛵' } } as Lead}>{(now, set) => <div className="nb-panel-in"><Appearance name="Boats" lead={now} onShade={(shade) => set({ ...now, shade: shade ?? undefined })} onEmoji={(emoji) => set({ ...now, sign: emoji ? { emoji } : undefined })} onPicture={(file) => set({ ...now, sign: { picture: URL.createObjectURL(file) } })} /></div>}</Held> },
  { of: 'PickColor', state: 'chosen, none, not allowed', draw: () => <Held start={{ hue: 250, saturation: 60 } as Shade | null}>{(now, set) => <div className="nb-panel-in"><PickColor name="Accent" note="Buttons, and what is chosen" value={now} clears="Back to the default" onPick={set} /><PickColor name="Background" value={null} clears="Back to the default" onPick={() => {}} /><PickColor name="Background" value={{ hue: 30, saturation: 80 }} clears="Back to the default" onPick={() => {}} not="Needs a connection" /></div>}</Held> },
  { of: 'PickOne', state: 'picked, empty, not allowed', draw: () => <Held start={'Doing' as string | null}>{(now, set) => <div className="nb-panel-in"><PickOne label="Status" options={STATUS} value={now} onPick={set} clears /><PickOne label="Status" options={STATUS} value={null} onPick={set} /><PickOne label="Status" options={STATUS} value="Done" onPick={set} not="Needs Write" /></div>}</Held> },
  { of: 'PickPerson', state: 'one, several', draw: () => <Held start={['dana', 'claude', 'lee']}>{(now, set) => <div className="nb-panel-in"><PickPerson label="Owner" people={EVERYONE} value={now.slice(0, 1)} onPick={set} /><PickPerson label="With" people={EVERYONE} value={now} onPick={set} several /></div>}</Held> },
  {
    of: 'Addresses', state: 'some, one wrong, type "mi"', draw: () => (
      <Held start={[{ name: 'Noor Aziz', address: 'noor@example.org' }, { address: 'office@harbor' }] as readonly Address[]}>
        {(now, set) => <Addresses label="Guests" value={now} onChange={set} suggest={reach} />}
      </Held>
    ),
  },
  { of: 'PickPlace', state: 'press to open', draw: () => <Act do={{ label: 'Move README.md', icon: FolderInput, does: () => { show((close) => <MovePlace onClose={close} />); } }} /> },
  { of: 'PickTime', state: 'a day, and a moment', draw: () => <Held start={(NOW + 4 * DAY) as number | null}>{(now, set) => <div className="nb-panel-in"><PickTime label="Due" value={now} onPick={set} clears quick={[{ name: 'Tomorrow', at: NOW + DAY }, { name: 'In a week', at: NOW + 7 * DAY }]} /><PickTime label="Starts" clock value={now} onPick={set} /></div>}</Held> },
  { of: 'Month', state: 'beside a week that is on show', draw: () => <Month value={null} onPick={() => {}} at={NOW} band={[NOW - 3 * DAY, NOW + 3 * DAY]} marks={(day) => (Math.floor(day / DAY) % 5 === 0 ? ['blue', 'teal'] : [])} /> },
  { of: 'Month', state: 'with marks on some days', draw: () => <Held start={NOW as number | null}>{(now, set) => <Month value={now} onPick={set} marks={(day) => (Math.floor(day / DAY) % 5 === 0 ? ['blue', 'teal'] : Math.floor(day / DAY) % 7 === 0 ? ['none'] : [])} />}</Held> },
  { of: 'Found', state: 'a file, a message, a comment and a long name', wide: true, draw: () => (
    <Found
      label="Results" acts={[{ id: 'found.open', label: 'Open', does: () => {} }]}
      lines={[
        { id: 'f1', name: 'harbor plan.pdf', marks: [[0, 6]], icon: FolderInput, text: '…the office agreed to open the harbor on the 14th. The crane stays where it is until spring, and whoever needs it before then asks the harbor master.', textMarks: [[31, 37], [135, 141]], where: 'Dana · projects / api · Page 4', at: NOW - 3 * DAY, to: '/screen/tree' },
        { id: 'f2', name: 'Mika Holm', face: { name: 'Mika Holm', address: 'mika@holm.example' }, text: 'Is the harbor closed on Friday?', textMarks: [[7, 13]], where: 'support', at: NOW - DAY, to: '/screen/mail' },
        { id: 'f3', name: 'Minutes of the spring meeting about moving the winter storage from the old harbor to the new one, including the part where everybody agreed', marks: [[75, 81]], icon: FolderInput, where: 'Lee · projects / boathouse', to: '/screen/tree' },
      ]}
    />
  ) },
  { of: 'Find', state: 'narrowed', wide: true, draw: () => <Held start={{ text: 'harbor', on: { from: 'dana' } as Record<string, string> }}>{(now, set) => <Find label="Search mail" value={now.text} onFind={(text) => set({ ...now, text })} filters={[{ id: 'from', name: 'From', options: [{ id: 'dana', name: 'Dana' }, { id: 'lee', name: 'Lee' }] }, { id: 'has', name: 'Has', options: [{ id: 'files', name: 'Files' }] }]} on={now.on} onFilter={(on) => set({ ...now, on })}>12 found</Find>}</Held> },
];
