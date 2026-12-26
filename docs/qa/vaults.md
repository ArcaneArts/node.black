# Vaults

Start with `nbk demo --reset`. It has two: `Team` in `launch`, with sign-ins and a note, and `Booking service` in `booking`, with variables only. The demo never asks twice who somebody is (A162), so where it says "show who you are", press "It is me". To see the real question, use a server of your own at `http://localhost:4747`: passkeys belong to a name, and `127.0.0.1` is none.

VAULT-1 to VAULT-17 were done on 25 December by [a script that moves a browser](../../apps/web/tools/check-vault.ts), in the engines of Chrome and Safari, on made-up data. On 26 December they were done by hand on the demo as well, with VAULT-35. VAULT-20 to VAULT-29 and VAULT-32 to VAULT-34 are what [another one](../../apps/web/tools/check-server-vault.ts) does on a real server with five people. VAULT-30 and VAULT-31 were tried in a simulator of an iPhone with iOS 27, and not on Android. [VAULT.md](../VAULT.md) says how it works.

## Every day

As **Mika**.

| | Do this | Then |
| --- | --- | --- |
| VAULT-1 | Open `launch`, then `Team` | "Team is locked", and nothing of what is in it. Within five minutes after you opened Mika's link it is open, because signing in shows who you are as well: press the lock at the top. Neither the list before it nor its menu says more. |
| VAULT-2 | Open it, and close the question without answering | It stays locked |
| VAULT-3 | Open it and show who you are. Look for `fair` | One sign-in, found by its name. `boat` finds everything in the section `Boathouse` as well, and a word from a password finds nothing. |
| VAULT-4 | Open `Names and Sons`. Press the eye at the code | Six digits, and a ring that counts down. A new code comes by itself. |
| VAULT-5 | Press the password and paste somewhere. Paste again after a minute | The password, and then nothing. In Safari the clipboard is emptied with the first press in the page after that minute. |
| VAULT-6 | Show the password and go to another tab, and back | It is covered again |
| VAULT-7 | Leave it open for five minutes, which is what this one allows | It locks by itself. A form that you had open is covered too, and what you typed is still there after you showed who you are. |
| VAULT-8 | Add a sign-in. Press "Make one" beside the password | Twenty letters, digits and signs, and you see them |
| VAULT-9 | Change its password, then press "1 earlier version" and show the old one. Press "Bring back" | It is what it was, and there is one more earlier version |
| VAULT-10 | Remove it, and press Undo | It is back |
| VAULT-35 | Press the lock at the top, and "Open it" right after that | It asks who you are, however short it was. Only then does it open. |
| VAULT-11 | Press "Who looked" in the menu | Every time something was shown or copied, by whom, and which entry |

## All vaults together

As **Mika**, more than a few minutes after you last showed who you are.

| | Do this | Then |
| --- | --- | --- |
| VAULT-35 | Press Vaults at the left | Every vault. `Team` says "Locked", and nothing of it is on the page. What is in one with only variables is there |
| VAULT-36 | Type `boat` in the field | Nothing of `Team`, and a line that says it is locked and was not looked in |
| VAULT-37 | Press "Open", and close the question. Press it again and show who you are | Still locked. Then what is in it is there, and with several, all of them after one question |
| VAULT-38 | Type `boat`, and press what is found | The vault opens at that entry, in the app |
| VAULT-39 | Go back to all of them, type something and wait until the time is over | It is locked again, and the field is empty |
| VAULT-40 | Look at the sidebar and at the address during all of this | The names of vaults, and IDs. Never what is in one |
| VAULT-41 | Press "Add", then "Sign-in" | It asks which vault, and that one asks who you are |

## Variables

As **Sam**.

| | Do this | Then |
| --- | --- | --- |
| VAULT-12 | Open `booking`, then `Booking service` | It opens without asking. Four names, and dots for the values |
| VAULT-13 | Pick two and press "Copy 2", then "Export 2", `.env` and "Save the file" | Two lines of a `.env` in the clipboard, and a file with the same |
| VAULT-14 | In a terminal, signed in with `nbk login`: `nbk do "/booking/Booking service" export --as env > .env` | A `.env` with all of them |
| VAULT-15 | Add a sign-in to it | It wants to know who you are before it saves. From then on the vault asks each time, also after you removed the sign-in or took it back. |

## From another password manager

| | Do this | Then |
| --- | --- | --- |
| VAULT-16 | Export a CSV from Chrome, 1Password, Bitwarden, Firefox or Apple Passwords, best of a test account. In a vault: Add, "From another program" | It says whose file it is, how many of what are in it, and what it leaves out, before anything is added |
| VAULT-17 | Export everything as JSON of Bitwarden, and bring that into an empty vault | The same entries, with passkeys and hidden fields |

## Encrypted end to end

On a server of your own, at `localhost` or over HTTPS, with three people.

| | Do this | Then |
| --- | --- | --- |
| VAULT-20 | Add, Vault, "Encrypted end to end". Use your passkey if it asks | A dialog offers a file that opens the vault. Saving it is up to you. |
| VAULT-21 | Put a password with an odd word in it. Stop the server and look for that word in its folder: `grep -r oddword ~/your-folder` | Nothing |
| VAULT-22 | Share the vault with somebody. They open it | "Somebody has to let you in", with a code |
| VAULT-23 | Open it yourself. Press "Let in" at the top | The same code. After you pressed "Let them in", it opens for them. |
| VAULT-24 | Take their access away, and change a password | Its history says that you changed its key. They get nothing any more. |
| VAULT-25 | Clear the data of this site in your browser, but stay signed in. Open the vault with your passkey | It opens. The passkey brought the key along. |
| VAULT-26 | Sign in with another browser, with a code that you kept. Open the vault, and press "Get it from another device" | Both browsers show the same code. Once you say so in the first, the second one opens it. |
| VAULT-27 | As somebody with Read who was not let in: "Open it with its file" | It opens |
| VAULT-28 | Connect an AI to your avatar and let it open any vault that asks | It hears that a person has to show who they are |
| VAULT-29 | Let somebody in. As them, sign in with a second browser and choose "I lost all of them". Take their access away before anybody lets them in again, and change a password | "Lately" beside the vault says that you changed its key |
| VAULT-32 | Do VAULT-29 again, and this time let them in again. That alone changes the key, with nothing saved since. In a terminal where you are signed in, `nbk op history ref=/the-vault limit=1` shows the number of that change, and `nbk op undo changes=NUMBER` takes it back. No page has a button for it | The vault says that the server gives an older key, and when that is right. "That is right, open it" opens it as before. Once something was saved with the new key, `skipped` says `cannot_be_undone` and nothing changes. |
| VAULT-33 | Make a backup, take somebody's access away, change a password, and bring the backup back into a new folder. Open the vault in the same browser, at the same address | After you showed who you are, it says that the server gives an older key, and when that is right. "That is right, open it" opens it. |
| VAULT-34 | Put a variable with a section into it, open that section, and look at the address | An ID, and not the name of the section |

## On a phone

| | Do this | Then |
| --- | --- | --- |
| VAULT-30 | In the app, open a vault and go to the list of open apps | The app is blank there, with a lock. Coming back, it is as it was. |
| VAULT-31 | Copy a password in the app and wait a minute | It is gone from the clipboard, also if you closed the app, on an iPhone |

## What does not work yet

- No browser or phone signs in anywhere with a passkey from a vault, and none fills in a password from one. [NEEDS-YOU.md](../NEEDS-YOU.md#passkeys-from-a-vault) says what that takes.
- A vault needs a connection. Nothing of it is on the device.
- The `nbk` command cannot read a vault that is encrypted end to end.

More is in [KNOWN.md](../KNOWN.md#vaults).

## Never tested

- A real iPhone or Android phone, a real fingerprint, and a passkey on a security key. The browser played one.
- Files that a real 1Password, Bitwarden or Apple Passwords wrote. The ones in the tests are written after their formats.
