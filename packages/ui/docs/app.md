# The app

Once per app. Screens never touch these.

## Ui

Goes around everything. It brings the theme and the places where menus, dialogs and notices appear. `host` connects the components to the app: its router, its people and its clock.

```tsx
<Ui host={host} theme="system">
  <Text>The app</Text>
</Ui>
```

## Shell

The window: places on the left, and tabs at the bottom where it is narrow. Not for tabs inside a page, which are `Tabs`.

- `tabs` are the three to five that matter most.
- `loud` on a place means someone means this person. `count` alone is quieter.
- `titlebar="mac"` leaves room for the three buttons of a Mac window.
- `during` is for something that goes on while somebody looks around, such as a `CallBar`. It stands under the places, or above the tabs, and stays the same one on every page.

```tsx
<Shell
  at="mail"
  groups={[{ places: [home] }, { name: 'Apps', places: [mail] }]}
  tabs={[home, mail]}
>
  <Screen title="Inbox"><Text>Messages</Text></Screen>
</Shell>
```

## CommandBar

Command+K. It finds things through `search`, and lists the actions of the screen in front by itself, because `Screen` offers them. `always` holds what can be done anywhere.

```tsx
<CommandBar
  search={async (text) => [{ id: 'k29x', name: `plan ${text}`, note: '/projects/api', to: '/projects/api/plan.md', icon: NotebookText }]}
  always={[{ label: 'New event', icon: CalendarDays, keys: 'C', does: () => {} }]}
/>
```

## DropArea

Takes files dropped anywhere on it, and rows dragged from a `Browse` inside it. Put it around a `Screen`. Rows with `holds` light up by themselves. For one file in a form, use a field that holds `blob`.

```tsx
<DropArea
  onFiles={(files, into) => { say(`${count(files.length, 'file')} added to ${into ?? 'this folder'}`, () => {}); }}
  onMove={(ids, into) => { say(`Moved ${ids.length} to ${into}`, () => {}); }}
  says={(into) => `Drop to add to ${into ?? '/projects'}`}
>
  <Screen title="projects"><Text>Contents</Text></Screen>
</DropArea>
```
