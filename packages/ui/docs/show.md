# Show

## Browse

Many things: a list, a tree or pictures. Only what is in view is drawn, so 50,000 cost the same as fifty. It brings the menu, keys, typing a name to find it, marking several, dragging and swiping.

- `draw` says how one thing looks. Keep it outside the component, or wrap it in `useCallback`, because it runs for every row.
- `looks` when a `panel` shows the chosen one. Then one press chooses and two open.
- `chosen` without `onChoose` marks the one that is open beside the list. A press or Enter opens another, and the arrows only go through the list. For chat, where opening something also reads it.
- `count` and `loud` on a thing are how many are waiting in it, and whether they mean this person.
- `who` on a thing is whoever is in it right now, such as in a call. Their faces stand in a row of one line. For two lines say it in `live`.
- `columns` go away from the lowest `matters` up when there is less room. On a phone there are none, and `note` is the second line.
- `lines={2}` for a list beside a page, and `lines={3}` where how something begins helps to decide. That goes in `start`.
- `inside`, `open` and `onOpenInside` make it a tree.
- `group` puts a heading above the first row of each group. Sort the things that way first.
- `swipe` takes the IDs of two actions, such as `mail.archive`.
- `quick` is what Space shows of the chosen one: a [`QuickLook`](#quicklook). It gets an entry in the menu by itself.

For a handful of things in a panel use `List`. For things in stages use `Board`.

```tsx
<Browse
  label="Contents"
  things={files} draw={drawFile} looks
  columns={[{ id: 'size', name: 'Size', size: 'number', of: (one) => size(one.bytes) }]}
  acts={fileActs} swipe={{ left: 'file.trash' }}
  chosen={file.id} onChoose={() => {}} onOpen={(one) => file_.open.does(one)}
/>
```

## Board

Things in lanes that are moved from one to the next, such as tasks by status. Dragged with a mouse, after a short hold with a finger, or with Space and the arrow keys. `not` on a lane says why nothing can go there. For more than a few hundred cards use `Browse` with `group`.

```tsx
<Board
  label="Tasks by status"
  lanes={[{ id: 'todo', name: 'To do', cards: files }, { id: 'done', name: 'Done', tint: 'green', cards: [] }]}
  draw={(one) => ({ id: one.id, name: one.name, who: ['sam'], tags: [{ name: 'phone', tint: 'orange' }] })}
  onOpen={() => {}}
  onMove={(one, lane) => { say(`${one.name} is in ${lane}`, () => {}); }}
/>
```

## List

A handful of rows, each with a name and at most one more line. In a panel, a page or a dialog. A row can go somewhere (`to`), do something (`onOpen`), show more (`unfold`), or have a menu (`acts`). What is unfolded can be a `List` again, however deep, and a row with nothing in it is a `leaf`. `opens` names the one that is unfolded until somebody presses another. For columns or thousands of rows use `Browse`.

With `onPlace` people put the rows in order, by a grip at the end of each: with a mouse, a finger or the arrow keys. It gets the row and the ID of the one it now stands in front of, or null for the end. Give back the promise of what saves it, and a no from the server puts the row back.

```tsx
<List
  label="Devices"
  rows={[{ id: 'mac', name: 'MacBook', aside: 'This one', note: 'Keeps 20 GB', icon: Laptop }]}
  acts={[{ id: 'device.out', label: 'Sign out', does: () => { say('Signed out'); } }]}
/>
```

## QuickLook

A look at one thing without going to its page, as Space does on a Mac. It lies over the page and grows out of the row. A list opens it: give `Browse`, `List`, `Found` or `Shots` a `quick` that draws one. Space, the entry in the menu, the arrow keys that go on in the list, the ways to close it and Back all come with that. There is only ever one, and nothing opens another on top of it.

`note` says what the thing is and how large. `does` is what people do most, and `acts` is everything, with its keys. What is in it stands in a `QuickPage`. Give that a `key`, so the next thing begins at its top. For a node, `quickNode` from `@node-black/app` draws all of it.

```tsx
<Browse
  label="Contents" things={files} draw={drawFile} acts={fileActs} onOpen={() => {}}
  quick={(one) => (
    <QuickLook name={one.name} note={`Document, ${size(one.bytes)}`} lead={{ icon: NotebookText }} acts={fileActs} on={one} does={<Act do={file_.open} on={one} />}>
      <QuickPage key={one.id} room="reading"><Text>What is in it</Text></QuickPage>
    </QuickLook>
  )}
/>
```

Where something in it has to go on in the list, such as typing another name, call `closeLook()` first.

## QuickPage

What is inside a `QuickLook`. It scrolls under the bar. `room` is as on a `Screen`: `reading` for text, `full` for something that fills it and scrolls by itself. `under` is `full` for something whose own scrolling goes on below the bar. It leaves room for that at its top, with `var(--under)`. `tools` puts one or two controls in the bar, such as those of a player, and `foot` stays in sight at the bottom.

```tsx
<QuickPage room="full" tools={<Act quiet do={{ label: 'Play', icon: Mic, does: () => {} }} />}>
  <Picture src="/harbor.png" name="harbor.png" />
</QuickPage>
```

## Embed

Something that lives elsewhere, in the middle of a text and alive. Its name leads to the thing itself, `note` says which part of it this is, and something long scrolls in its own frame. A driver says how its kinds look there with `embed` in its `web/index.ts`. Keep it to what somebody reading the text wants to see, and to one or two small things to do.

```tsx
<Embed name="holds.rs" note="lines 10 to 24" to="/at/code/holds.rs" lead={{ icon: NotebookText }}>
  <Text>What is in it</Text>
</Embed>
```

## EmbedPicture

A picture in a text, with nothing around it. `instead` is for one that the browser cannot draw.

```tsx
<EmbedPicture src="/harbor.png" name="Harbor at dusk" to="/at/harbor.png" instead={<Text>harbor.png</Text>} />
```

## EmbedEmpty

What stands in the text when the thing itself does not. `closed` is the same for something without access and something that is gone, and never says what it was. `waiting` calls `onNear` when it comes near the screen, so a page with fifty of them asks for the ones in sight.

```tsx
<EmbedEmpty why="closed" />
```

## Printed

What a program printed, with its colors. It has a window of its own, stays at the end while more comes, and offers the way back there once somebody scrolled up. `before` is for saying that the beginning is missing. For a file with code use the editor.

```tsx
<Printed label="What the job printed" live text={'Compiling harbor v0.4.0\n\u001b[32m    Finished\u001b[0m in 12 s\n'} />
```

## Checklist

Things to tick off. For settings use `Switch`.

```tsx
<Checklist label="Before leaving" items={[{ id: 'a', name: 'Bring the ropes', done: true }]} onTick={() => {}} />
```

## Facts

What is known about a thing, as names and values. For reading. To change them use `Form`.

```tsx
<Facts facts={[{ name: 'Status', value: <Tag tint="blue">Doing</Tag> }, { name: 'Due', value: 'Mon 28 Dec' }]} />
```

## Covered

Names with values that nobody should read over a shoulder: a password, a key, the variables of a program. A press on a row copies its value, and the eye shows it for half a minute. It covers itself when the page goes out of sight, and what was copied leaves the clipboard after a minute.

- `value` is shown as it is, such as the name somebody signs in with. `get` is for what is hidden. It is asked each time, so it can ask first who somebody is, and gives null if they changed their mind.
- `until` and `every` are for a code that changes by itself, and draw how long it still works.
- `names` where people look for the name, as with variables.
- `chosen` and `onChoose` put a box in front of each row.

```tsx
<Covered
  label="Sign-in"
  rows={[
    { id: 'user', name: 'User name', value: 'sam@example.org' },
    { id: 'password', name: 'Password', get: async (why) => (why === 'copied' ? 'copied' : 'shown') },
    { id: 'code', name: 'Code', value: '123456', until: Date.now() + 12_000, every: 30_000 },
  ]}
/>
```

## Summary

One thing, for the `panel` beside a list. Every kind has the same parts in the same order. Give `look` whatever shows it best.

```tsx
<Summary
  name="harbor.png" note="Picture, 8.4 MB" path="/projects/api/harbor.png"
  look={{ as: 'picture', picture: '/harbor.png' }}
  acts={<><Act main do={file_.open} on={file} /><Act do={file_.trash} on={file} /></>}
>
  <Keep sync="here" onKeep={() => {}} />
  <People who={['dana', 'sam']} onPress={() => {}} />
</Summary>
```

## Steady

Around what stands in a `panel` about one of many things. The one before stays until the next has its words and pictures, at most for a moment. After a click it then comes in one part after the other. For whoever goes through the list with the arrow keys it just changes.

```tsx
<Steady id={file.id}>
  <Summary name={file.name} note="Picture, 8.4 MB" look={{ as: 'picture', picture: '/harbor.png' }} />
</Steady>
```

## Look

What a thing looks like, in a frame. `Summary` draws it, so use it alone only where there is no name beside it.

```tsx
<Look of={{ as: 'inside', inside: [{ name: 'Launch call', note: 'Today, 15:00' }] }} />
```

## Keep

Where a thing is, and the "Always sync" switch. In every `Summary` of something in the tree.

```tsx
<Keep sync="always" onKeep={(always) => { say(always ? 'Kept on this Mac' : 'May be cleared', () => {}); }} />
```

## Feed

What happened lately, newest first. For messages use `Thread`. In a folder, say which thing it was: put its name in `did`, or in `about` where the words have no place for it, and lead there with `to`.

```tsx
<Feed happened={[{ id: '1', who: 'dana', did: 'changed the title', at: 0 }, { id: '2', who: 'lee', did: 'commented', about: 'launch brief.md', to: '/at/launch/launch%20brief.md', at: 0 }]} />
```

## History

Every version of a thing on one line, oldest first. Goes in the `foot` of a `Screen`. What is above has to become what it was.

```tsx
<History versions={[{ id: '1', who: 'dana', at: 0, did: 'added it', much: 1 }]} at={0} onAt={() => {}} onBring={() => {}} />
```

## Picture

One picture, as large as there is room, in a `Screen` with `room="full"`. It zooms with the wheel, two fingers, two taps, and the keys + - 0. Comments on a spot are `pins`, whose `x` and `y` go from 0 to 1, so they fit every size.

- `placing` waits for a press on a spot, or for the arrow keys and Enter. `onPlace` gets the spot, or null if they changed their mind. Show the spot with `draft` until the comment is written.
- `before`, `after` and `onStep` are the pictures beside it. A finger or the arrow keys go there.
- Another `src` for an older version keeps the same part in sight. Give another picture another `key`.

```tsx
<Picture
  src="/v1/read?ref=node:k29x" name="harbor at dusk.png"
  pins={[{ id: 'boats', who: 'lee', text: 'Can we lose these two?', x: 0.63, y: 0.6 }]}
  chosen={null} onChoose={() => {}}
/>
```

## Steps

Which one of several this is, with the way to the next. In the `tools` of a `Screen`. It is not there on a phone, where a finger does it. Leave `of` undefined while it is not known.

```tsx
<Steps at={3} of={12} what="picture" onStep={() => {}} />
```

## Largest

What uses the space in something, each with a bar. Inside `look={{ as: 'chart', … }}`.

```tsx
<Look of={{ as: 'chart', chart: <Largest parts={[{ id: 'photos', name: 'photos', size: 214e9 }]} /> }} />
```

## Used

How full something is, and with what. `limit={null}` for no limit.

```tsx
<Used limit={50e9} parts={[{ id: 'scans', name: 'scans', size: 13e9 }, { id: 'trash', name: 'Trash', size: 1e9, old: true }]} />
```

## Trend

How one number went over time. Two numbers are two of these.

```tsx
<Trend name="Changes" points={[{ at: 0, value: 4 }, { at: 86_400_000, value: 9 }]} />
```

## Figure

A number that matters by itself. Up to four, in a `Beside`. Do not fill a page with them.

```tsx
<Figure name="Stored" value="288 GB" note="12 GB more than last month" />
```

## Face

One avatar, whether a person or an AI is behind it. `here` while they are looking at the same thing.

Whoever has no avatar here, such as the sender of a mail, is `{ name, address }` and is drawn as an empty ring. **Never pass a name where an ID goes.** A stranger who calls themselves `sam` would get Sam's face.

```tsx
<Face who="dana" here />
```

## Faces

Several people in little room.

```tsx
<Faces who={['dana', 'sam', 'lee']} here={['lee']} />
```

## People

Several people, by face and name. Pressing it opens sharing.

```tsx
<People who={['dana', 'sam']} onPress={() => {}} />
```

## Status

What is happening right now, in a few words. The only place for color in the frame of the app. `quiet` has none. For what sorts a thing use `Tag`.

```tsx
<Status live={{ tone: 'trouble', text: 'Tests are failing' }} />
```

## SyncMark

Where a thing is: online, on this device, or always synced. With `progress` it is moving. `Browse` and `Keep` draw it by themselves.

```tsx
<SyncMark sync="here" progress={0.4} />
```

## Tag

A word that sorts a thing. The tint belongs to the content, such as the label's own color.

```tsx
<Tag tint="orange">phone</Tag>
```

## Count

How many are waiting. Nothing at all for zero. `loud` when someone means this person.

```tsx
<Count of={2} loud />
```

## Ago

A moment, said the short way. For other times take `useWords`.

```tsx
<Ago at={0} />
```
