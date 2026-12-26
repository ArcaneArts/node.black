# Talk

## Comments

Remarks about a thing, with the bar to add one. Goes in the `panel` of a `Screen`. The core keeps comments on every node, so every kind has them. For a conversation of its own use `Thread`.

`through` on a remark is the name of a script that wrote it as them. It stands beside the name. `Feed` has the same.

```tsx
<Comments
  talks={[{ id: 't1', quote: 'about 140 of them', remarks: [{ id: 'r1', who: 'sam', at: 0, text: 'People or boats?' }] }]}
  onWrite={() => {}} onReply={() => {}} onDone={() => {}}
/>
```

## Thread

Messages in the order they were written. `talk` for chat: close together, by day, starting at the newest. `letters` for mail: one block each, with the old ones closed. Put it straight into a `Screen` or a `Split`, because it follows the end of whatever scrolls around it.

- `body` is text, or what the editor draws, or a `Canvas` for HTML mail.
- `who` is the ID of an avatar. For somebody without one it is `{ name, address }`, and the address stands next to the name.
- **It opens** at `at` if you give one, such as a message from a search, which is marked for a moment. Otherwise at `newFrom`, the first one this person has not read, with a few read ones above it. Otherwise at the end.
- **Keep a few hundred in `messages`.** `onOlder` and `onNewer` ask for more near either side. Add to one side and drop from the other in one step if you like: what is in sight stays where it is, as long as it is still in `messages`.
- **Give `onNewer` only while there is more below.** Without it the last message is the newest, and the thread stays at the end when one arrives. With it, a button leads to the newest and calls `onEnd`. `below` is the number on that button.
- **`onRead`** gets the last message that was in sight while somebody was looking. Only ever later ones, and not more than twice a second.
- `ref` gives `goTo(id)` and `goToEnd()`. A message that is not there yet is shown as soon as it is.
- `through` on a message is the name of a script that wrote it as them. It stands beside the name, and never together with what they wrote themselves.
- `under` on a message is what hangs on it: `Shots` for pictures, or a `List` of files and of things it leads to.
- `pinned` is who pinned a message, and `aside` a few words after the name, such as where it was written.
- For files dropped anywhere on the page, put a `DropArea` around it and give them to `add` of the bar for writing.
- `note: true` on a message makes it a quiet line for something that happened: `{ who: 'lee', body: 'pushed 2 commits', note: true }`.
- `signs` are the marks that take one press. Any other emoji is behind the button next to them.

```tsx
<Thread
  label="Messages in #harbor"
  messages={[{ id: 'm1', who: 'dana', at: 0, body: 'Two heavy ones first.', reactions: [{ sign: '👍', who: ['sam'] }] }]}
  onReact={() => {}} typing={['lee']}
/>
```

## Shots

Pictures that came with a message, side by side. Their place is kept free while they load, so nothing moves. Give `width` and `height` if you know them, for the shape. A press opens a picture in a quick look, with a button to keep it if there is an `onSave`, or leads to `to`. Space always opens the quick look. `quick` says what that shows, and `largeShot` is the picture alone. For one picture as a page, with pins and versions, use `Picture`.

```tsx
<Shots label="Pictures" all={[{ id: 'boat', name: 'The boat in spring', source: 'data:image/gif;base64,R0lGODlhAQABAAAAACw=', width: 4, height: 3 }]} />
```

## Poll

A question to everybody, with what they said so far. A press picks an answer and one more takes it back. Leave `onPick` out when it is over: the first one stands out then.

```tsx
<Poll
  label="When do we lift the boats?" note="open until Friday" onPick={() => {}}
  options={[{ id: '0', name: 'Friday', who: ['sam', 'dana'] }, { id: '1', name: 'Saturday', who: [] }]}
/>
```

## Compose

A bar for writing. In the `foot` of a `Screen`, or under a letter. `suggest` offers people after `@` and commands after `/`. `enter="breaks"` for longer texts. For a whole document use the editor.

- `start` is a draft from before, read when the bar appears. Keep it with `onText`. Give the bar another `key` for another conversation, or it goes on with the old text.
- `onTyping` is called at most every three seconds, so it can be sent to others as it is.
- `ref` has `swap`, which puts something in the place of words that are there, such as a link in the place of a path. `pathLinks` in `packages/app` does that while somebody writes.
- `onLater` puts a clock beside Send. Ask when, and call `sent` once they said it.
- `onUp` is the arrow up in an empty bar. To edit a message: another `key`, its text as `start`, and `about="Editing"`.

```tsx
<Compose
  label="Message #harbor" files
  onSend={(text) => { say(text); }}
  suggest={{ '@': (typed) => [{ id: 'dana', name: 'Dana', face: 'dana' }].filter((one) => one.name.toLowerCase().startsWith(typed)) }}
/>
```

## Letter

Writing a mail. It holds nothing itself: keep what it gives in `onChange`, and closing it loses nothing. Put it at the end of the page, or under the letters it answers.

- `as` is `under` what it answers, in a `corner` while somebody reads on, or the whole `page`. The app keeps the size and changes it in `onSize`. On a phone it is always the page.
- Command+Enter sends and Escape puts it away. Send says why it cannot yet.
- `files` are shown with how far they are. Adding them is up to you: start the upload in `onFiles`.
- `more` stands beside Send: send later, throw away.
- `state` says `Saved`, or what went wrong.
- `answers` is for an answer. Its subject is known, so the field stays away until somebody wants to change it.

```tsx
const [letter, setLetter] = useState<LetterText>({ to: [], cc: [], bcc: [], subject: '', text: '' });
const [as, setAs] = useState<LetterSize>('corner');
return (
  <Letter
    value={letter} onChange={setLetter} as={as} onSize={setAs}
    onSend={() => { say('Goes out in 10 seconds', () => {}); }} onClose={() => {}}
    more={[{ id: 'letter.drop', label: 'Throw away', icon: Trash2, does: () => {} }]}
  />
);
```

## CallBar

The call somebody is in, while they look at other pages. Goes in the `during` of the `Shell`, once. The app draws it, so a screen never does.

- `acts` begin with the microphone. On a phone there is only room for that one and for leaving, and pressing the bar opens the rest.
- `speaking` on a caller draws the ring around their face. `live` says what is wrong with them.
- `live` on the bar takes the place of the time, for what matters more right now.

```tsx
<CallBar
  name="harbor" to="/call" started={0}
  callers={[{ id: 's1', who: 'sam', you: true }, { id: 's2', who: 'dana', speaking: true }]}
  acts={[{ id: 'call.sound', label: 'Turn off the microphone', icon: Mic, does: () => {} }]}
  leave={{ label: 'Leave the call', does: () => {} }}
/>
```

## CallStage

Everybody in a call, as tiles that fill the page and never scroll. `camera` and `screen` are streams from the browser. A shared screen is large by itself, and pressing any tile makes that one large. It plays no sound, so the call goes on when the page is closed.

```tsx
<Screen title="harbor" room="full"><CallStage callers={[{ id: 's2', who: 'dana', silent: true }]} /></Screen>
```

## CallControls

The buttons of a call, large, for the `foot` of the page with the `CallStage`.

```tsx
<CallControls acts={[{ id: 'call.sound', label: 'Turn off the microphone', icon: Mic, does: () => {} }]} leave={{ label: 'Leave the call', does: () => {} }} />
```

## Ringing

Somebody calls. It stands above every page until it is answered or declined. The app draws it, and only for conversations between a few people. While it is there, the title of the page says it too. `note` is what answering does besides.

```tsx
<Ringing who="dana" note="Answering leaves the call in harbor" onAnswer={() => {}} onDecline={() => {}} />
```

## pickSign

Opens the choice of emoji at a place on the screen, such as from an action of your own. `Thread` brings it already.

```tsx
const does = () => pickSign({ x: 200, y: 300 }, (sign) => { say(`You picked ${sign}`); });
return <Act do={{ label: 'Set a status', does }} />;
```
