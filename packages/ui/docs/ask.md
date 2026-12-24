# Ask

## Form

Asks for several things. Made from field definitions, which use the same words as the driver contract (`holds`), so the input of a driver's action becomes a form with no code. One column, always. The button says what happens: `Make the key`, not `Submit`.

- `onSave` may return what is wrong, by field, to keep it open. A promise keeps the button waiting.
- `when` shows a field only if another was filled in a certain way.
- `steps` for a long one with several separate decisions.
- For one setting that takes effect at once use `Switch` or `OneOf`.

| `holds` | Becomes |
| --- | --- |
| `text`, with `long` | A line, or several |
| `secret` | A password, not shown while it is typed |
| `number`, with `unit` | A number |
| `bool` | A switch |
| `time` | A day and a time, in milliseconds |
| `date` | A day with no time, as `2026-12-24` |
| `user`, `{ many: 'user' }` | People, from `people` |
| `node` | Whatever `pick` opens, usually `PickPlace` |
| `blob`, `{ many: 'blob' }` | Files |
| `{ one_of: [...] }` | A choice in sight, or a list if there are many |
| `{ many: { one_of: [...] } }` | Several of a few |
| `any` | Nothing. Only the driver knows its shape. |

```tsx
<Form
  does="Save"
  start={{ title: 'Launch call' }}
  fields={[
    { id: 'title', name: 'Title', holds: 'text', required: true },
    { id: 'start', name: 'Starts', holds: 'time', required: true },
    { id: 'with', name: 'With', holds: { many: 'user' }, people: ['dana', 'lee'] },
  ]}
  onSave={async (values) => (values.title === 'x' ? { title: 'Give it a longer name' } : undefined)}
/>
```

## Switch

Something that is on or off, and changes the moment it is pressed. `not` says why it cannot.

```tsx
<Switch name="Quiet at night" note="From 22:00 to 7:00" on onSwitch={() => {}} />
```

## OneOf

One of up to five, all in sight. With a `note` on the options they stand under each other. Use `careful` when choosing changes something at once, such as access: the arrow keys then only move.

```tsx
<OneOf label="View" value="week" onPick={() => {}} options={[{ id: 'day', name: 'Day' }, { id: 'week', name: 'Week' }]} />
```

## SomeOf

Any number of a few, all in sight: weekdays, labels, calendars.

```tsx
<SomeOf label="Calendars" value={['launch']} onPick={() => {}} options={[{ id: 'launch', name: 'launch', tint: 'blue' }]} />
```

## PickOne

One of a list that is too long to show, with a field to find it.

```tsx
<PickOne label="Status" options={[{ id: 'doing', name: 'Doing', tint: 'blue' }]} value="doing" onPick={() => {}} clears />
```

## PickPerson

One or several people or avatars. `why` keeps someone in the list with the reason they cannot be picked.

```tsx
<PickPerson label="Owner" people={['dana', 'lee']} value={['dana']} onPick={() => {}} why={(id) => (id === 'lee' ? 'Cannot open this' : undefined)} />
```

## PickPlace

Walks through the tree to a place. Open it with `show`. Places that do not fit stay in sight, with `not` saying why.

```tsx
const open = () => show((close) => (
  <PickPlace
    title="Move plan.md" does="Move here" onClose={close}
    start={[{ id: 'root', name: 'Tidewater', holds: true }]}
    inside={async () => [{ id: 'legal', name: 'legal', holds: true, not: 'No access' }]}
    onPick={(place) => { say(`plan.md is now in ${place.name}`, () => {}); }}
  />
));
return <Act do={{ label: 'Move', does: open }} />;
```

## PickTime

A day, or with `clock` a day and a time. `quick` for answers that need no calendar.

```tsx
<PickTime label="Due" value={null} onPick={() => {}} clears quick={[{ name: 'Tomorrow', at: 86_400_000 }]} />
```

## Month

A month that stays in sight, to go to a day. `marks` shows which days have something. To ask for a day use `PickTime`.

```tsx
<Month value={0} onPick={() => {}} marks={() => ['blue']} />
```

## Find

A search field over a list, with what narrows it. Keep the text and the filters with the list, so coming back finds it as it was. To find anything anywhere there is the command bar.

```tsx
const [text, setText] = useState('');
const [on, setOn] = useState<Record<string, string>>({});
return <Find label="Search mail" value={text} onFind={setText} filters={[{ id: 'from', name: 'From', options: [{ id: 'dana', name: 'Dana' }] }]} on={on} onFilter={setOn}>12 found</Find>;
```
