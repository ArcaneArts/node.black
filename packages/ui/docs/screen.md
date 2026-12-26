# A screen

## Screen

One page. The bar at the top says where you are, and everything scrolls under it.

- `path` for something in the tree, `title` for everything else.
- `acts` and `on` are everything that can be done here. They become the three dots, the right-click menu of the page, keys, and lines in the command bar.
- `main` is the one thing the page is for. On a phone it becomes a round button with only its icon, so give it one.
- `tools` are up to three icons used all the time.
- `panel` stands beside the page. Where there is no room it opens as a flyout. Use `narrow: 'gone'` for a look at something that opens anyway, and `narrow: 'menu'` where a line in the menu opens it, and `narrow: 'foot'` for comments on a page with `History` at the bottom: on a phone their button stands next to it, which leaves more room for the name.
- `pull` and `aside` are for a finger on the first page of an app for one job: what pulling it down does, if that is more than looking again, and where going sideways leads, such as to the next day. Rows with a `swipe` keep theirs.
- `foot` stays at the bottom: `Compose` or `History`. For the same inside a panel there is `WithFoot`.
- `room="reading"` for text and forms, `room="full"` for `Split` and `Canvas`.

```tsx
<Screen
  path={path}
  back={{ to: '/projects', name: 'projects' }}
  who={{ ids: ['dana', 'sam'], onPress: () => {} }}
  acts={fileActs} on={file}
  main={<ActMenu main label="Add" icon={Plus} about="Add" acts={[file_.open]} on={file} />}
  panel={{ name: 'Comments', icon: MessageSquare, count: 2, children: <Text>Comments</Text> }}
>
  <Text>Contents</Text>
</Screen>
```

## Split

A list with what is chosen from it beside it: mail, notes, chat. On a phone it is one or the other. Give the `Screen` around it `room="full"`, and set `back` while something is open, so a phone can return. When the chosen thing deserves a whole page, use a `panel` instead.

With a `title` it is the other way round: it stands around the `Screen`. The list gets a bar of its own, with one or two `tools`, and what is chosen brings its own bar, `panel` and `foot`, such as a channel with a writing bar. Give that `Screen` a `title` and a `back` to the list. The arrow only shows where the list does not. A panel opens beside it only when there is room for all of it.

Somebody can pull the edge of a `panel`, and of the list of a `Split` with a `title`, or use the arrow keys on it. The page beside it always keeps the room it needs, and the width is the same on every page, for this device. Nothing has to be done for that.

`main` is what people come to the list to do, such as write a note. It stands after the `tools`, and floats at the bottom in an app for one job on a phone.

`none` is what stands there while nothing is chosen: a `Nothing` with the first thing to do. An empty half of a window looks broken. If the app remembers what was open last, open that instead.

```tsx
<Split label="Messages" list={<Text>The list</Text>}>
  {file.open ? <Text>The message</Text> : null}
</Split>
```

```tsx
<Split label="Channels" title="Chat" none={<Nothing title="Pick a channel" act={{ label: 'New message', does: () => {} }}>Or write to somebody.</Nothing>} tools={<Act quiet do={{ label: 'New message', icon: Pencil, does: () => {} }} />} list={<Text>The channels</Text>}>
  <Screen title="harbor" back={{ to: '/apps/chat', name: 'Chat' }} foot={<Compose label="Message #harbor" onSend={() => {}} />}>
    <Text>The messages</Text>
  </Screen>
</Split>
```

## WithFoot

For the contents of a panel, when something in it has to stay in sight: `foot` keeps its place at the bottom while the rest scrolls. It does the same where the panel opens as a flyout.

```tsx
<WithFoot foot={<Compose label="Reply" onSend={() => {}} />}>
  <Text>A long thread</Text>
</WithFoot>
```

## Section

A part of a page with a short name. `quiet` for parts that are looked at and seldom changed. Do not wrap a whole page in one.

```tsx
<Section title="Devices" act={<Go quiet to="/avatars/sam">See all</Go>}>
  <Text>Three devices keep a copy.</Text>
</Section>
```

## Beside

Two or three parts next to each other, and under each other where it is narrow. Never for the fields of a form.

```tsx
<Beside>
  <Figure name="Open" value="12" />
  <Figure name="Merged this week" value="4" />
</Beside>
```

## Tabs

Different sides of one thing. Not for going somewhere else, and not for choosing a value, which is `OneOf`.

```tsx
const [at, setAt] = useState<'talk' | 'changes'>('talk');
return <Tabs label="Pull request" at={at} onGo={setAt} tabs={[{ id: 'talk', name: 'Talk', count: 4 }, { id: 'changes', name: 'Changes' }]} />;
```

## Heading

The top of a page or panel about one thing or person. `Screen` already shows the name in its bar, so add this only where the thing deserves a large one.

```tsx
<Heading lead={{ face: 'sam' }} name="Sam">Here since 3 Mar 2024</Heading>
```

## Headline

The sentence a page is about, large. One per page at most. Mark what matters with `Mark`.

```tsx
<Headline><Strong>Claude</Strong> can open <Mark>everything you can</Mark>, and <Mark full>opened 259 things</Mark>.</Headline>
```

## Mark

A few words with a fill behind them, inside a `Headline`. `full` is stronger. Not for labels, which are `Tag`.

```tsx
<Headline>It can use <Mark>two folders</Mark>.</Headline>
```

## Text

A paragraph. `quiet` for what explains and is not the point. `small` in tight places.

```tsx
<Text quiet>You can see that this is here, and nothing else.</Text>
```

## Prose

Text with Markdown in it, for reading: a message, a comment, the beginning of a file. HTML in it is shown as text and never runs. `special` draws `@sam` and `node:k29x`. For a page people edit use the editor.

```tsx
<Prose text="Bring the **long** ropes, @sam" special={(word) => <Strong>{word}</Strong>} />
```

## Strong

A name or a word that matters inside a `Text`.

```tsx
<Text>Paste this into <Strong>your AI app</Strong>.</Text>
```

## Code

Something a machine reads, inside a line: a path, a hash, a command. For whole files use the editor.

```tsx
<Text>Merged as <Code>4cc534b</Code>.</Text>
```

## Go

A link to another page. `quiet` at the end of a section, with an arrow. For doing something use `Act`.

```tsx
<Text>Ask <Go to="/avatars/dana">Dana</Go>.</Text>
```

## Copy

An address or a key, ready to be taken somewhere else.

```tsx
<Copy text="https://tidewater.example/mcp" />
```

## Canvas

Room for what cannot be made from parts: an editor, a calendar grid, a table grid, a code view, a map. Inside, any markup is allowed. Use the theme's variables, such as `var(--text)`, `var(--fill-1)`, `var(--tint-blue)` and `var(--round)`, and no values of your own. Every use is listed with its reason.

```tsx
<Canvas reason="A grid of hours where events are drawn, moved and stretched" label="Week of 21 December" tall>
  <div />
</Canvas>
```
