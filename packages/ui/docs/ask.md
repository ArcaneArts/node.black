# Ask

## Form

Asks for several things. Made from field definitions, which use the same words as the driver contract (`holds`), so the input of a driver's action becomes a form with no code. One column, always. The button says what happens: `Make the key`, not `Submit`.

- `onSave` may return what is wrong, by field, to keep it open. A promise keeps the button waiting.
- `when` shows a field only if another was filled in a certain way.
- `usual` is shown as chosen until somebody chooses something else. It is not among the values, so whoever saves them has to know it too.
- `fills` lets a password manager put in a name, or the code of an authenticator app. `locked` shows something that is not to be changed.
- `puts` lists what can go into a text, such as a value that is only known later. It goes in where the cursor is.
- `peeks` lets somebody look at a `secret` while they type it, and `makes` fills it with a new one, such as a password.
- `steps` for a long one with several separate decisions.
- For one setting that takes effect at once use `Switch` or `OneOf`.

| `holds` | Becomes |
| --- | --- |
| `text`, with `long` | A line, or several |
| `secret` | A password for another service, not shown while it is typed |
| `number`, with `unit` | A number |
| `bool` | A switch |
| `time` | A day and a time, in milliseconds |
| `date` | A day with no time, as `2026-12-24` |
| `user`, `{ many: 'user' }` | People, from `people` |
| `node` | Whatever `pick` opens, usually `PickPlace` |
| `blob`, `{ many: 'blob' }` | Files |
| `{ many: 'address' }` | Mail addresses, with people to offer from `suggest` |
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

## Settings

Many named values in sections that fold, each changed right where it stands: what is in a file with settings. It fills the page and scrolls by itself, and only draws what is in sight, so 20,000 cost the same as twenty. For something to fill in, use `Form`.

- `rows` are the lines that are to be seen, one after the other. Whoever gives them decides what is folded or searched, and leaves the rest out. The `id` of a row has to stay the same while it is the same thing, also when others come before it, or somebody types into something else.
- `onSet`, `onAdd` and `onTake` return why something cannot be, and nothing if it is done. What was typed counts after a short rest, on Enter and when somebody leaves. What is wrong is only said once they are done.
- `code` is for what cannot be changed here. It says why in `not`, and leads to where it can with `onCode`.
- `locked` shows the same lines without anything to press.
- Command Z and Control Z call `onUndo`, unless somebody is in the middle of typing.

| `holds` | Becomes |
| --- | --- |
| `section` | A name that folds what is below it |
| `text`, `long`, `number`, `nothing` | A line, a box that grows, digits on a phone, an empty line |
| `bool` | A switch, with the word if it is not `true` or `false` |
| `date`, `color` | `PickTime`, and the color beside its number |
| `add` | The place for one more, at the end of a list |

```tsx
const [port, setPort] = useState('8080');
return (
  <Settings
    label="harbor.toml" onFold={() => {}} onCode={() => {}}
    rows={[
      { id: 's', name: 'server', above: -1, level: 0, holds: 'section', value: '', on: true },
      { id: 'p', name: 'port', above: 0, level: 1, holds: 'number', value: port },
    ]}
    onSet={(row, to) => (Number(to) > 0 ? void setPort(String(to)) : `${row.name} has to be a number`)}
  />
);
```

## Switch

Something that is on or off, and changes the moment it is pressed. `not` says why it cannot.

```tsx
<Switch name="Quiet at night" note="From 22:00 to 7:00" on onSwitch={() => {}} />
```

## PickColor

A hue and how much of it. How light it is, is not for anybody to choose: that is worked out, so that words stay readable. `onTry` hears it while somebody drags, and `onPick` when they stop. `without` is what holds while nothing is chosen, and `clears` names the way back to that.

```tsx
<PickColor name="Accent" note="Buttons, and what is chosen" value={{ hue: 250, saturation: 60 }} clears="Back to the default" onPick={() => {}} />
```

## Appearance

How one thing looks to everybody: a color, and an emoji or a picture in front of its name. It shows the thing in the light and in the dark while somebody tries, and says at once what they chose. Pictures can be dropped and pasted, and whoever draws this makes them small. Draw it in a `Dialog`. The colors in the menu are the same: give an action `more`, with `shades`.

```tsx
<Appearance name="Boats" lead={{ folder: 'filled', shade: { hue: 180, saturation: 100 }, sign: { emoji: '⛵' } }} onShade={() => {}} onEmoji={() => {}} onPicture={() => {}} />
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

One or several avatars. `why` keeps someone in the list with the reason they cannot be picked.

- In a dialog that asks for nothing else, give `onDone`. Then the list is there at once, without a button to open it, and Enter after the last one goes on.

```tsx
<PickPerson label="Owner" people={['dana', 'lee']} value={['dana']} onPick={() => {}} why={(id) => (id === 'lee' ? 'Cannot open this' : undefined)} />
```

## Addresses

Mail addresses, several in one field, for people who may have no account here: a letter, guests of an event. For people of the organization use `PickPerson`. Enter, Tab, a comma or a space makes a piece of what was typed, and pasting a list makes several. One that is not an address stays in sight, marked. `Form` draws it for `{ many: 'address' }`.

- `suggest` offers people for what was typed.
- `lead` puts the label inside the field, as in a letter.
- `readAddresses` takes apart `Dana <dana@x.org>, lee@x.org`, `writeAddress` puts one together, and `wrongAddress` says what is wrong with one.

```tsx
const [guests, setGuests] = useState<readonly Address[]>([{ name: 'Noor Aziz', address: 'noor@example.org' }]);
return (
  <Addresses
    label="Guests" value={guests} onChange={setGuests}
    suggest={(typed) => [{ id: 'mika', name: 'Mika Holm', address: 'mika@example.org' }].filter((one) => one.name.toLowerCase().startsWith(typed.toLowerCase()))}
  />
);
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

Beside a week or a list of days, `at` is a moment in the month to turn to, and `band` the first and the last day on show. Nothing is picked there, so only today is solid.

```tsx
<Month value={null} onPick={() => {}} at={0} band={[0, 6 * 86_400_000]} />
```

## Find

A search field over a list, with what narrows it. Keep the text and the filters with the list, so coming back finds it as it was. To find anything anywhere there is the command bar.

```tsx
const [text, setText] = useState('');
const [on, setOn] = useState<Record<string, string>>({});
return <Find label="Search mail" value={text} onFind={setText} filters={[{ id: 'from', name: 'From', options: [{ id: 'dana', name: 'Dana' }] }]} on={on} onFilter={setOn}>12 found</Find>;
```

- An option with `does` opens something to pick from, such as `Another folder`.
- `focus` where somebody comes to type.

## Found

What a search found, a few lines for each: the words marked, who it is from, where and when. For a search over text. A list that is only narrowed by name stays a `Browse`.

- The arrow down in a `Find` above goes into it, and so does Enter. The arrow up at the first one goes back.
- `marks` are pairs of places in the text: the first letter, and the one after the last.
- `chosen` is the one somebody comes back from. Keep it outside the page.

```tsx
<Found
  label="Results"
  lines={[{ id: 'k29x', name: 'harbor plan.pdf', marks: [[0, 6]], text: '…to open the harbor on the 14th.', textMarks: [[13, 19]], where: 'Dana · projects / api · Page 4', at: Date.now(), icon: NotebookText, to: '/projects/api/harbor plan.pdf' }]}
  onEnd={() => {}}
/>
```
