# Do

## Declaring actions

Everything that can be done to one kind of thing, once. Put it in its own file beside the screen. IDs come from the prefix and the name, such as `file.trash`, and never change.

- `label` is one or two words. It may depend on the thing.
- `not` returns why it cannot be done now, such as `Needs Write`. It stays in sight, dimmed.
- `fits` returns false where it makes no sense at all. It is left out.
- `on` makes it a switch. With `alone` it is one of a few, and has a check mark.
- `command` is the same thing for the command line.

A menu is a list of them in order, with `'-'` for a gap. What people use most comes first, and what removes something last.

```tsx
const event = acts<{ name: string; mine: boolean }>()('event', {
  move: { label: 'Move', icon: CalendarDays, not: (on) => (on.mine ? undefined : 'Needs Write'), does: () => {} },
  trash: { label: 'Move to trash', icon: Trash2, keys: 'Backspace', command: (on) => `nbk delete ${quoted(on.name)}`, does: (on) => { say(`${on.name} is in the trash`, () => {}); } },
});
const eventActs: Acts<{ name: string; mine: boolean }> = [event.move, '-', event.trash];
return <ActMenu acts={eventActs} on={{ name: 'Launch call', mine: true }} about="Launch call" />;
```

## Act

Does something. It finds its words, icon and keys in the action. `main` for the one thing a page is for, `quiet` for an icon in a bar, `plain` for words inside a line. For something only this screen does, write the action on the spot. To go to another page use `Go`.

```tsx
<ActRow>
  <Act main do={file_.open} on={file} />
  <Act do={{ label: 'Ask for access', icon: KeyRound, does: () => { say('Asked. Dana gets one notice.'); } }} />
</ActRow>
```

## ActRow

Actions beside each other. They share the width on a phone.

```tsx
<ActRow><Act do={file_.open} on={file} /><Act do={file_.trash} on={file} /></ActRow>
```

## ActMenu

A button that opens a list of actions. Without a `label` it is the three dots. `Browse`, `List`, `Board`, `Thread` and `Screen` bring their own.

```tsx
<ActMenu main label="Add" icon={Plus} about="Add" acts={fileActs} on={file} />
```

## Toolbar

Icons in a line that belong together, such as the marks in an editor.

```tsx
<Toolbar label="Marks" acts={[{ id: 'mark.bold', label: 'Bold', icon: Bold, keys: 'Mod+B', on: () => true, does: () => {} }]} on={undefined} />
```

## Dialog

Something short that belongs to the page behind it. A flyout on a phone. Open it with `show`, from an action. It closes by itself when somebody is signed out. A click outside closes it, except with `stays`, which is for a form with several fields. Not for asking "are you sure", and not for something people come for, which is a `Screen`.

```tsx
const open = () => show((close) => (
  <Dialog title="A key for a script" onClose={close}>
    <Form fields={[{ id: 'name', name: 'Name', holds: 'text', required: true }]} does="Make the key" onCancel={close} onSave={() => close()} />
  </Dialog>
));
return <Act do={{ label: 'Make a key', icon: KeyRound, does: open }} />;
```

## rename

Lets someone type a new name right where the old one is, in its row or in the title. Call it from an action.

```tsx
const does = () => rename(file.id, (name) => { say(`Renamed to ${name}`, () => {}); }, { why: (name) => (name === 'taken.md' ? 'That name is taken here' : undefined) });
return <Act do={{ label: 'Rename', keys: 'F2', does }} />;
```
