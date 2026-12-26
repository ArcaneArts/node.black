# Vaults

Passwords, passkeys, authenticator codes and environment variables. Settled as S56 and S57 in [DECISIONS.md](DECISIONS.md). The driver is [`drivers/vault`](../drivers/vault/src/lib.rs).

Two questions are answered when somebody makes one, and they are separate:

| Question | Answers |
| --- | --- |
| Who can read it on the server? | **Ordinary**: whoever runs the server could, as with everything else here (A8). **Encrypted end to end**: nobody who does not hold a key. |
| Does it ask who somebody is? | Yes, and then not again for 60 seconds, or for up to an hour. Or no, which is only possible as long as there is nothing but variables in it. |

An encrypted one always asks. The server cannot see whether there are only variables in it, so it could not keep that promise otherwise.

## What it protects against

| Somebody who | Ordinary | Encrypted |
| --- | --- | --- |
| has no access to the vault | sees nothing, not even that it is there | the same |
| has access and an unlocked computer that is not theirs | sees the name, and is asked who they are | the same |
| is an AI, a script or an automation | sees the name. Reads and changes one that does not ask. | sees the name |
| finds a backup, the disk or the database, without the key file | reads nothing | reads nothing |
| finds the key file as well, or runs the server | can read it | sees how much there is, who changed it and when |
| lost access to it | gets nothing from the server | and could not read what was written since, even with a copy of the database, unless they have its file |
| runs the server **and changes the program** | can read it | can read it once somebody opens it in a browser, because the browser gets our program from that server. The apps bring their own. |

The last line is true for every web app that encrypts in the browser. What a lying server can do short of changing the program is [below](#what-a-server-that-lies-can-do).

## Nothing leaves by another door

Everything in a vault is kept in records that are marked `closed`. The core gives those to the driver and to nobody else: no query, no count, no history of a record, no search, no sync, no export, no comment on one, no automation that hears of them. Asking for a record that is there and for one that is not gives the same answer. So there is one way out, the actions of the driver, and each of them asks for proof.

On top of that, no field of a closed record says anything in the open. What somebody wrote is one text, sealed with the server's key (`cx.seal`), which only opens in the vault and the entry it belongs to. The key is the one that all secrets here are sealed with. It is not in a backup, and a backup does not open without it, so a vault comes back with everything else.

| Place | What is there |
| --- | --- |
| Lists, search, previews, the page before it is opened | Its name |
| The activity list and history, for everybody who can open it | "added something", "changed something", who and when |
| Who opened what, for Admins | Every time it was opened, and every time something in it was shown, copied or exported, with which entry by its ID. It is on disk before the value leaves the server. |
| Undo | Works, and shows nothing. An AI, a script and an automation cannot take anything back in a vault that asks. |
| The address of the page | Which entry is open, by its ID. Never what it or its section is called, because a browser keeps the address and sends it to the server. |
| Notices | "Lee waits to be let into" and the name of the vault |
| Errors and logs of the server | Never a value. What somebody typed is not repeated. |
| Devices, also with "Always sync" | Nothing. A vault needs a connection. |
| The memory of a request | An answer with a value in it is not kept, so sending the request again asks for proof again |
| The clipboard | Emptied after a minute |
| The screen | Covered when the time is over, when the page goes out of sight, and in the app switcher of a phone |
| The Vaults app | The names of all vaults, and what is in those that are open right now. A closed one says "Locked" and nothing else, no number either. The search looks only in the browser, and only in what is open. |
| The sidebar | The names of vaults, never of what is in one |

**Time.** It counts from the last proof and not from the last press. The server decides, and the screen covers itself at the same moment. A form that somebody is filling in is covered too, and is still there once they have shown who they are. "Lock it now" also makes the server forget the last proof, so opening it again asks, however little time went by. Signing in counts as a proof.

**All of them together.** The Vaults app has a session for each vault, as its own page has. When the app is opened, each one is asked for once without a question, and the server gives out those that do not ask, or that somebody showed who they are for a moment ago. The others stay closed until somebody presses "Open". One proof opens all of them, and each locks when its own time is over. The log has a line for each that was opened this way.

## What is in it

An entry has two parts. **What is seen** when the vault is open: its sort, title, section, user name, addresses, and which other things it has. **What is hidden** until somebody asks for it: password, the secret of the authenticator code, notes, hidden fields, the key of a passkey, the value of a variable. Showing or copying something hidden is a request of its own, and that is what the log says.

The code of an authenticator app is worked out by the server for an ordinary vault, so its secret stays where it is. In an encrypted one the browser does it.

Every change keeps the entry as it was, up to 50 times. That is its history, and an old password can be shown like the new one.

**It only ever starts to ask.** Adding the first entry that is not a variable needs proof before it is saved, and from then on the vault asks. Undoing that step takes the entry out and leaves the asking. There is no action that stops it.

## Encrypted end to end

Nothing here is cryptography of our own. Two known pieces do all of it:

- **[age](https://age-encryption.org/v1)**, with X25519, wherever a key is given to somebody. The library is [typage](https://github.com/FiloSottile/typage), by the author of age.
- **XChaCha20-Poly1305** for entries, with a new random nonce each time, from [noble](https://github.com/paulmillr/noble-ciphers), which was audited.

It needs a page over HTTPS, or on the same computer. Over plain HTTP anybody on the way could change our program, so the app says that and does not offer it.

### The keys

```
your key            one for each avatar. An age identity, made by the first
│                   browser that needs it. Never leaves your devices in the open.
│ opens
box                 one for each person and generation: the vault key, as an age
│                   file for that person's public key. On the server.
│ has
vault key           32 random bytes. A new one, the next generation, once
│                   somebody lost access.
│ opens
entries             each part by itself, bound to the vault, the entry, the part
                    and the generation. On the server.
```

**Where your key lives.**

| Place | How | For |
| --- | --- | --- |
| Every browser or app you used it in | Encrypted with a key that the browser keeps and does not give out, not even to our program | Every day |
| Your avatar, once for each passkey that can do it | Encrypted with a value that only the passkey can work out ([PRF](https://www.w3.org/TR/webauthn-3/#prf-extension)). The browser hands it to us together with the proof, and we take it out of what goes to the server. | A new device with the same passkey |
| On its way from one of your devices to another | An age file for a key that the new one made a moment ago. Both show the same code of twelve letters, and you compare them. | A new device without such a passkey |

Whoever signs in with codes from an app only has the first and the third. Whoever loses all of them gets a new key, and is let into each vault again by somebody who can open it, or opens it with its file. A browser keeps the keys it had. So whoever began again by mistake opens a vault there as before, and it goes over to the new key by itself.

**Getting in.** Sharing a vault gives access to it, as everywhere. For an encrypted one that is only half: somebody with Write who can open it presses "Let in" once, and their browser makes the box. The first time somebody opens it, their public key is left there, and whoever can let them in gets a notice. Nothing can do this by itself, because only somebody with the key can.

**Somebody lost access.** The next time anybody with Write is about to save something, their browser compares who was ever given the key there is now with who has access. That is written down twice: in the list inside the vault, and by the server, which goes on saying it after somebody left another key or being let in was taken back. If somebody is there too much, it makes a new vault key first, boxes for everybody who is left, and saves with that. The key before is kept inside, encrypted with the new one, so old entries stay readable for those who are left. What the person already saw, they saw. Change those passwords.

**Somebody else on the same avatar.** A key belongs to a person, and an avatar can get another one. So the server says since when it is the same person who signs in, and a key that was left before that does not count any more. Neither does one of an avatar that nobody signs in to by now. The next thing that is saved gets a new vault key, as if they had lost access, and whoever comes after them has to be let in like anybody else. Letting in another key than the one that was known before always makes a new vault key, because whoever had the old one may be somebody else.

**Signing in to another avatar** does not take the key along. What an encrypted vault has for you is on the avatar you leave. If nobody else can open it and you did not save its file, it stays closed for good, and the app says so before you go. If you come back to that avatar with the same passkey, your key is still there, unless somebody else signed in to it meanwhile.

**Two at once.** There is one list of who has a key, so whoever changes it says which one they saw. If somebody else was faster, their browser looks again and does it once more with the new list.

**A key that nobody has.** Whoever has Write can send a new key, also one that opens nothing, since the server cannot tell. So that step can be taken back with `undo`, as long as nothing was saved with the new key. No page has a button for that yet, so it takes `nbk op undo`. What one person can break that way, another one puts right. A list of people that does not open closes nothing either: the vault can be read, and everybody but whoever looks has to be let in again.

**After a backup.** A device remembers which key it saw last. If the server comes back from a backup from before that, the vault says so and stays locked, because a server that lies would look the same. It is the same after somebody took a new key back. Whoever knows about either presses "That is right, open it".

**The file.** When it is made, and later from its menu, a file can be saved that opens it. It is a small text with an age identity in it, and every new vault key gets a box for that as well. Nobody has to save one, and nobody is asked whether they did. A new file takes the place of an old one. The old one still has the key from before, so whoever found it can read a copy of the database until there is a new key. If the last key is lost and there is no file, the vault is lost. So is one whose only person is removed.

**`nbk` and MCP.** Everything goes through the same actions. For an encrypted vault they give out what the server has, which is encrypted. An AI gets nothing, since it cannot show who it is.

### What the server still sees

The name of the vault, how many entries there are and roughly how long each is (they are filled up to steps of 256 bytes), who can open it, everybody's public key, and who added, changed, showed, copied or exported which entry and when.

### What a server that lies can do

These are attacks by whoever controls the server, not by somebody who only reads it.

| It could | What happens |
| --- | --- |
| Put its own key in the place of a new person's | Whoever lets them in sees a code of that key, sixty bits long, and can compare it with what the person sees |
| Swap the key of somebody who is in already | Everybody's key is written down inside the vault, encrypted. A different one shows as a new key that has to be let in again. |
| Say that somebody was let in who was not. Whoever has Read can try that for themselves as well | They get no key. A new vault key goes to the people in that list and to nobody else. |
| Give out a vault key of its own | A new key has to prove that whoever made it had the one before. A browser that has seen the vault remembers which key that was. One that opens it for the first time does not know, and would write into a vault that the server can read. |
| The same, together with somebody who lost access | They had the key before, so they can prove it. Devices that have not seen the next key yet believe them. |
| Swap two entries, or put one into another vault | It does not open, because each is bound to its place |
| Say that somebody still has access | They are not shut out of what is written later. Nothing can notice that. |
| Bring back an older version of an entry, or an older list of who has a key | Nothing notices that either, as long as it is of the same key |
| Change our program | See the first table |

## Formats

An entry part is `v1.<generation>.<base64url of nonce and ciphertext>`. What is authenticated with it is the text `node.black vault 1`, the ID of the vault, the ID of the entry, `show` or `hide`, and the generation, each on a line. Inside is JSON, filled up with spaces.

A box is an age file, in Base64, with `{"vault", "for", "gen", "key"}` in it. Whoever opens it checks the first three.

The driver's actions and what they take are in `describe`, as for every kind. For an ordinary vault, `nbk do <vault> export --as env` gives a `.env` file, and with a list of entries only those.

## Coming from another password manager

The browser reads the file, so an encrypted vault can take one too, and nothing of it goes to the server in the open. CSV of 1Password, Bitwarden, Chrome, Edge, Firefox, Safari and Apple Passwords, JSON of Bitwarden with passkeys in it, and `.env`. What has no place of its own becomes a field of the entry, and so does what is too long for its place, so nothing is dropped without a word. If something goes wrong halfway, what is in the vault stays, and trying again adds only the rest. The file itself is not kept. It says so, because it still lies in the downloads.

Exports are Bitwarden's JSON, CSV in the columns that most programs read, and `.env`.

## Passkeys

They can be kept, brought in, looked at and taken out again. **They cannot be used to sign in anywhere from here.** For that, a browser or a phone has to ask us, and that takes an extension or an app with a permission. [NEEDS-YOU.md](NEEDS-YOU.md#passkeys-from-a-vault) says what is missing.
