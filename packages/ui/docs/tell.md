# Tell

## say

Says what just happened, with a way back. This is what we do instead of asking "are you sure". Pass the undo whenever there is one. Command+Z does the same as pressing it.

```tsx
const trash = () => { say('survey.pdf is in the trash', () => {}); };
return <Act do={{ label: 'Move to trash', icon: Trash2, does: trash }} />;
```

## Strip

One line at the top of a page: something it needs (`attention`), something that went wrong (`trouble`), or why the page is the way it is (`quiet`). Goes in the `strip` of a `Screen`. For what just happened use `say`.

```tsx
<Strip tone="trouble" title="Mail is not coming in." act={{ label: 'Sign in again', does: () => {} }}>The mail server refused the password.</Strip>
```

## Offline

Says how old the page is while there is no connection, and what happens to changes made now. In the `strip` of a `Screen`.

```tsx
<Offline since={0}>One file goes out when you are back.</Offline>
```

## Nothing

Takes the place of the contents when there are none. A short sentence and the one thing to do about it. No pictures, no jokes. `others` is for whoever cannot do that one thing, such as opening something in another way.

```tsx
<Nothing title="No messages yet" act={{ label: 'Write', icon: Pencil, does: () => {} }}>Whoever has access to this channel is in it.</Nothing>
```

## NoAccess

For something this person may not open. Names who decides, and asks them.

```tsx
<NoAccess name="legal" admins={['dana']} onAsk={() => {}} />
```

## NotHere

Offline, for something that was never brought to this device.

```tsx
<NotHere name="roof plan.png" />
```

## Broken

What stands in the place of a page or a dialog that could not be drawn. If a part of the app is gone because the server was updated, it loads the new version by itself, once, and never during a call. Otherwise it says what is wrong and offers to try again. The app has it around every page already.

```tsx
<Broken wrong={new Error('Something in it is broken')} again={() => {}} />
```

## Caught

Keeps a mistake inside from taking the whole window away. Give `on` whatever makes it worth trying again, such as the address. Pages and dialogs have one, so you only need it around something that may fail while the rest of its page is still of use.

```tsx
<Caught on={file.id} broken={(wrong, again) => <Broken wrong={wrong} again={again} />}>
  <Text>A preview that somebody else wrote.</Text>
</Caught>
```

## Loading

Something is on its way. For the first half second it draws nothing, because it is nearly always there by then. Then three small dots fade in. A screen reader hears it from the start. What takes its place comes in one part after the other, without anything to do for it. Only when there is nothing older to show.

```tsx
<Loading as="page" />
```

## Front

A page with nothing around it: signing in, an invitation, or a program that wants to be let in. It stands outside of `Shell`. Never for a page inside the app, which is a `Screen`.

`wide` is for more than a few fields. The answers of its `Form` then stay in sight. If the way out is an answer as well, give the form its word: `no="No"`.

```tsx
<Front title="Sign in" note="Welcome back.">
  <Form fields={[{ id: 'user', name: 'Name', holds: 'text', fills: 'username' }, { id: 'digits', name: 'Code', holds: 'text', fills: 'one-time-code' }]} does="Sign in" onSave={() => {}} />
</Front>
```

## Scan

A picture that a phone reads with its camera. The server makes the rows. With `code`, the same thing to type is under it, for a device that has no camera.

```tsx
<Scan rows={['101', '010', '101']} label="Signs this browser in" code="K7QF-93MD" />
```

## Codes

Codes that somebody keeps on paper or in a file, shown once.

```tsx
<Codes codes={['K7QF-93MD-XWPT-2HVA', '8RTC-0N5E-JQ4B-YS6G']} file="codes.txt" about="Codes for files.example.org" />
```
