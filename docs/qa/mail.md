# Mail

Start with `nbk demo --reset`. The letters arrive in the first minute. Nothing you send can leave this computer: the demo has a mail server of its own, and it refuses every address it does not know.

There are four inboxes. `support` is for everybody at Tidewater. Dana, Sam and Lee each have one of their own, called `mail`. To be two people at once, use a second browser or a private window.

## Reading and sorting

As **Dana**, in the Mail app.

| | Do this | Then |
| --- | --- | --- |
| MAIL-1 | Open Mail. | Both of Dana's inboxes in one list, the newest first. What nobody has read is bold. Letters to `support` say so. |
| MAIL-2 | Click "Policy 77-20418, test rows". | The whole conversation. A moment later it is not bold any more. |
| MAIL-3 | Click its first letter, from 9 working days ago. | An invitation, "A look at the jetty", with Accept, Maybe and Decline. |
| MAIL-4 | Press the button beside the search, choose Inbox, then `mail`. | Only Dana's own letters. "Mud" is gone. |
| MAIL-5 | Open "A page about the Plover?" and press Archive at the top, or `E`. | It leaves the list. Undo brings it back. |
| MAIL-6 | Right-click it, choose Snooze, then "Next week". | It is under Later, beside "Your appointment", which was put off before. |
| MAIL-7 | Right-click it there and choose "Bring back now". | It is in the inbox again. |
| MAIL-8 | Right-click "Policy 77-20418, test rows", choose Move, then Bank. Open Bank under More. | It is there. `Ctrl+Z` or `Cmd+Z` puts it back. |
| MAIL-9 | Search for "sawdust". | "A page about the Plover?" |

## Writing

As **Sam**, with **Lee** in the other window.

| | Do this | Then |
| --- | --- | --- |
| MAIL-10 | Press Write. | It is from `sam@tidewater.example`. "From" also offers `support`. |
| MAIL-11 | Write to `lee@tidewater.example` and send it. | It says "Sending". Under More, "On its way out", it waits for ten seconds. |
| MAIL-12 | Watch Lee's Mail app. | The letter shows up by itself. |
| MAIL-13 | Send another one and press Undo at once. | Nothing is sent. It is under "On its way out" as a draft. |
| MAIL-14 | Click that draft. | It goes on where you stopped. |
| MAIL-15 | Choose "Send later" in the menu of the letter, and a time. | It says when it goes out. |
| MAIL-16 | Send Lee a letter with a file. | Lee sees the file below the letter and can open it. |
| MAIL-17 | As Lee, answer the first letter. | It arrives at Sam, in the same conversation. |
| MAIL-18 | As Sam, write to `somebody@example.org`. | After ten seconds: it did not go out, and why. |

## One inbox for several people

As **Jo**, with **Dana** in the other window.

| | Do this | Then |
| --- | --- | --- |
| MAIL-19 | Open "A class of 24 and one boat". | "Lee answers this", the label Kit, and a comment by Jo below the letter. |
| MAIL-20 | Write a comment there. | Dana sees it in the same conversation, the one marked `support`. It is never sent. |
| MAIL-21 | Right-click "Building the kit in a living room", choose Assign, then Dana. | The list only lets you pick who can open this inbox. Dana gets a notice, and everybody sees "for Dana". |
| MAIL-22 | As Dana, press the button beside the search, choose "Handled by", then Me. | Only what is Dana's to answer. |
| MAIL-23 | Open the same conversation as both. As Jo, press Reply. | Dana sees "Jo is writing an answer." |
| MAIL-24 | As Jo, look at the top of the list. | Claude wants to send an answer to "Mud". "Do not send" stops it. Under More, "On its way out", it is still there as stopped. |

## Letters from strangers

| | Do this | Then |
| --- | --- | --- |
| MAIL-25 | As Jo, open Spam under More, then "Your account is limited". | Two warnings: the name is not where it comes from, and the mail server found that it is not from there either. |
| MAIL-26 | As Sam, open "Backups you have never restored are wishes". | A newsletter with its own looks. Its pictures stay out until you ask for them. |

## With the other apps, and by itself

| | Do this | Then |
| --- | --- | --- |
| MAIL-27 | As Jo, right-click "Two letters for the same boat?" and choose "Make a task". | It asks for a list. The new task has a comment that leads back to the letter. |
| MAIL-28 | As Dana, right-click a conversation and choose "Make an event". | It is in the calendar you chose. |
| MAIL-29 | As Dana, open "Mail settings" under More. | A rule, "The bank". A click on it opens it. |
| MAIL-30 | As Jo, add a rule there: Subject has `order`, Star. Then write to `support@tidewater.example` as Sam, with "My order" as the subject. | It arrives with a star, and is under Starred. |

## Without a connection, on a phone, and a new inbox

| | Do this | Then |
| --- | --- | --- |
| MAIL-31 | As Lee, take the browser offline in its developer tools and archive "Spruce". Go online again. | It leaves the list at once, and stays away after loading the page again. |
| MAIL-32 | Make the window as narrow as a phone, or use one. Tap a letter, then go back. | The letter has the whole screen, and Back leads to the list. |
| MAIL-33 | As Noor, who can open no inbox, open Mail. | One button, "Connect an inbox". |
| MAIL-34 | Press it. Type `lee@tidewater.example` and a wrong password. Switch on "Type in the servers": both are `127.0.0.1`, with the ports 4749 and 4750, and protection None. | "The password was not accepted." Cancel leaves nothing behind. |

## What does not work yet

- A Microsoft account cannot be connected, because it needs more than a password.
- Allowing a mail server in your own network has no button. An Admin of everything needs `allow_servers` for it.
- An answer to an invitation is sent, and forgotten by the screen when the page is loaded again.
- The rest is in [KNOWN.md](../KNOWN.md#mail).

## What was never tested

- A real provider, such as Gmail or Fastmail.
- An encrypted connection to a mail server. The demo's has none.
- Any browser but Chromium, and a real phone. MAIL-32 was done in a window as small as one.
