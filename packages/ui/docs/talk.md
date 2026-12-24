# Talk

## Comments

Remarks about a thing, with the bar to add one. Goes in the `panel` of a `Screen`. The core keeps comments on every node, so every kind has them. For a conversation of its own use `Thread`.

```tsx
<Comments
  talks={[{ id: 't1', quote: 'about 140 of them', remarks: [{ id: 'r1', who: 'sam', at: 0, text: 'People or boats?' }] }]}
  onWrite={() => {}} onReply={() => {}} onDone={() => {}}
/>
```

## Thread

Messages in the order they were written. `talk` for chat: close together, by day, starting at the newest. `letters` for mail: one block each, with the old ones closed. Put it straight into a `Screen` or a `Split`, because it follows the end of whatever scrolls around it.

- `body` is text, or what the editor draws, or a `Canvas` for HTML mail.
- `onOlder` is called near the top. Add what came before to the front of `messages`, and the page stays put.
- `newFrom` is the first message this person has not read.

```tsx
<Thread
  label="Messages in #harbor"
  messages={[{ id: 'm1', who: 'dana', at: 0, body: 'Two heavy ones first.', reactions: [{ sign: '👍', who: ['sam'] }] }]}
  onReact={() => {}} typing={['lee']}
/>
```

## Compose

A bar for writing. In the `foot` of a `Screen`, or under a letter. `suggest` offers people after `@` and commands after `/`. `enter="breaks"` for longer texts. For a whole document use the editor.

```tsx
<Compose
  label="Message #harbor" files
  onSend={(text) => { say(text); }}
  suggest={{ '@': (typed) => [{ id: 'dana', name: 'Dana', face: 'dana' }].filter((one) => one.name.toLowerCase().startsWith(typed)) }}
/>
```
