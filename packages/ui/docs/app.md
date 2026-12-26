# The app

Once per app. Screens never touch these.

## Ui

Goes around everything. It brings the colors and the places where menus, dialogs and notices appear. `host` connects the components to the app: its router, its people and its clock.

`colors` is what somebody chose: light or dark, high contrast, and a hue and a saturation for the accent and the surfaces. Every other color follows from those in [`colors.ts`](../src/colors.ts), and stays readable at every hue. Null leaves the page as it is, while that is not known yet. `tryColors` shows some for as long as somebody drags them.

A page that is opened puts them on before it draws: add `early()` from `@node-black/ui/vite` to its Vite settings, and `keepColors` for the next start.

```tsx
<Ui host={host} colors={{ brightness: 'dark', contrast: true, accent: { hue: 250, saturation: 60 }, surface: null }}>
  <Text>The app</Text>
</Ui>
```

## Shell

The window: places on the left, and tabs at the bottom where it is narrow. Not for tabs inside a page, which are `Tabs`.

The places scroll, and go under what stands at both ends: Search and `top`, and `you`.

- `top` is where everything begins, such as the organization. Not for a place with others `inside`, because it does not scroll. An app about one thing leaves it out.
- `you` is about whoever is signed in, and not about a place: the `person`, their `bell`, and a `note` of one or two words for what they should know wherever they are, such as "Offline". A phone has them in `tabs`.
- `tabs` are the three to five that matter most.
- `loud` on a place means someone means this person. `count` alone is quieter.
- A group can have `acts` for each of its places. With `onMove` people put them in order themselves, by dragging one or with Alt and an arrow. Put "Move up" and "Move down" in `acts` too, for a finger. `more` ends the group with "Show more".
- A place can open up below itself with `inside`: `places`, whether it is `open`, the ID of the one somebody is `at`, and `acts` for each. It grows and closes by itself, shows five and then "Show more", and can be used with the arrows. Give it `{ open: false, places: [] }` while it is closed, so it is known that it opens. A group with `few` shows its places the same way, always open, for an app for one job. The IDs of all of these are those of nodes, because one can get another name right there.
- `titlebar="mac"` leaves room for the three buttons of a Mac window.
- `one` is for an app about one thing. On a phone it then has no tabs. The first page, which is any `Screen` or `Split` without a way back, has the `places` and the `person` at the top right, and its `main` floats at the bottom. A page that is not its `own`, such as the trash, gets an arrow.
- `onFind` puts "Search" with its key above the places. For a phone, put a place for it in `tabs`.
- `during` is for something that goes on while somebody looks around, such as a `CallBar`. It stands above `you`, or above the tabs, and stays the same one on every page.

```tsx
<Shell
  at="mail"
  top={home}
  groups={[{ name: 'Apps', places: [mail] }]}
  you={{ person: { id: 'me', name: 'Sam', face: 'sam', to: '/me' }, bell: { id: 'bell', name: 'Notices', icon: Pencil, to: '/notices', count: 3, loud: true } }}
  tabs={[home, mail]}
>
  <Screen title="Inbox"><Text>Messages</Text></Screen>
</Shell>
```

```tsx
<Shell
  at="mail"
  groups={[{ places: [mail] }]}
  one={{ home: { to: '/apps/mail', name: 'Mail' }, own: true, places: [mail], again: () => {} }}
>
  <Screen title="Inbox"><Text>Messages</Text></Screen>
</Shell>
```

## CommandBar

Command+K, or `openCommandBar()`. It lists the actions of the screen in front by itself, because `Screen` offers them.

- `names` is asked with every letter, so it has to be quick. With nothing typed it gives what this person used last.
- `inside` is what is found inside of things. It is asked once somebody rests, and comes below. `says` is for something they should know, such as that not everything was read yet.
- `all` are the pages with every result. The first one also opens with Command+Enter.
- `always` holds what can be done anywhere.

```tsx
<CommandBar
  names={async (text) => [{ id: 'k29x', name: `plan ${text}`, note: 'projects / api', to: '/projects/api/plan.md', icon: NotebookText }]}
  inside={async (text) => ({ hits: [{ id: 'm1', name: 'Dana', face: 'dana', text: `The ${text} is ready`, textMarks: [[4, 4 + text.length]], to: '/apps/chat' }] })}
  all={(text) => [{ id: 'all', name: `All results for "${text}"`, to: `/search?q=${text}` }]}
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
