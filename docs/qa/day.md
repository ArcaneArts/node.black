# One day of work

One story through all of it: something Jo hears on the jetty becomes a task, the task becomes code by an AI, that becomes a day in the calendar, and the decision becomes a note that somebody from outside may read.

All steps were done on 26 December on a fresh demo, with a browser that a script moved, and the pictures were looked at. Begin with `nbk demo --reset`. Open a private window for each person, so that you can go back and forth: Jo, Sam, Dana, Mika and Noor. The demo prints a link for each. Some steps were added later, so the numbers are not in order.

## Something somebody says becomes a task

| Step | Do | Then |
| --- | --- | --- |
| DAY-1 | As Jo, open Chat, then "booking / chat". Write `People ask which boat is theirs. Could each fly a pennant?` and press Enter | It is there at once |
| DAY-2 | As Sam, open the same chat | Jo's message is at the end |
| DAY-3 | As Noor, open Chat, and then Notices | "Nobody has said anything yet", and nothing new in the notices |
| DAY-4 | As Sam, open `/launch/tasks`. In "Add a row" under "To do", write `Say who flies which pennant @Claude`. "Claude" lights up at the right. Press Enter | The task is the last one under "To do", with Claude beside it |
| DAY-5 | Press the task | It opens at the right, with its status, who does it, and comments |
| DAY-30 | In the chat, right-click Jo's message and choose "Copy link". Go back to the task, write `It began here: ` as a comment, paste, and press Enter | The comment shows what Jo wrote as a link. Pressing it leads to the message |

## Claude does it

These steps are in a terminal. Put the key that the demo prints for Claude in place of `KEY`. On a Mac, Git may keep that key in your keychain, under `localhost`.

| Step | Do | Then |
| --- | --- | --- |
| DAY-6 | `git clone http://claude:KEY@localhost:4748/git/booking/boathouse.git` and `cd boathouse` | The code of the booking service |
| DAY-7 | `git switch -c pennants`, then `echo "pub const RED: u8 = 7;" > src/pennants.rs`, `git add .`, `git commit -m "Say who flies which pennant"` and `git push -u origin pennants` | A new branch is there |
| DAY-27 | As Sam, open Code, then boathouse. Press "Branch" and choose pennants | The files of that branch, and above them Claude's commit, "Say who flies which pennant" |
| DAY-8 | `git push origin pennants:main` | Refused: "main changes through a pull request" |
| DAY-9 | `export NBK_SERVER=http://localhost:4748 NBK_KEY=KEY`, then `nbk do /booking/boathouse open_pull --title "Say who flies which pennant" --from pennants --reviewers sam` | The number of the pull request, and its ID. The next steps need the ID in place of `ID` |
| DAY-10 | `nbk do /booking/boathouse merge_pull --on ID --how squash` | Refused: 0 of 1 approvals, and the tests are not reported |
| DAY-11 | `nbk do /booking/boathouse report_check --commit $(git rev-parse HEAD) --name tests --state passed` | "Done" |
| DAY-12 | As Sam, open Notices | "Claude asks you to review Say who flies which pennant" |
| DAY-13 | In a second terminal, `nbk login --no-browser http://localhost:4748`. Open the link it prints in Sam's window, and press "Let it in" | The window says that you are signed in, and so does the terminal, as Sam |
| DAY-14 | There, `nbk do /booking/boathouse review --on ID --says approved --text "Good."`, and then DAY-10 again | It is merged |
| DAY-15 | In Claude's terminal, `git switch main` and `git pull` | `src/pennants.rs` is there |
| DAY-28 | There, `echo "Red for hull 6, white for hull 7." > colors.md` and `nbk put colors.md /launch` | "Saved colors.md". As Sam, it is in `launch` |

## The day it happens

| Step | Do | Then |
| --- | --- | --- |
| DAY-16 | As Sam, open Calendar and press "New event". Call it `Pennants go up`, choose Jo and Noor under People, and press Add | It is in the week |
| DAY-17 | As Jo, open Notices, press "Sam invited you to Pennants go up", and then Yes | It is put in "A new calendar of yours", because Jo has none. That calendar opens at the event, and it says Yes |
| DAY-18 | As Sam, open Notices, and then the event | "Jo said yes to Pennants go up". At the event, Jo has said yes, and Noor has not answered |
| DAY-19 | As Noor, open Notices, press the invitation, and then Yes. Open Calendar | Noor has a calendar now, with this one event. Nothing else of Sam's calendar is there |

## What was decided

| Step | Do | Then |
| --- | --- | --- |
| DAY-20 | As Dana, open `launch`, press Add and then Note. Call it `Pennants` | Pennants is in the folder |
| DAY-21 | Open it. Write `Each boat flies one, and it is written down in [[tasks` and press Enter | The two brackets and the word become a link to the tasks |
| DAY-22 | As Mika, open the note, and press the faces at the top. Search for `Noor`, press the name, choose Read, and press Share | Noor is in the list, with Read |
| DAY-23 | As Noor, open "Shared with me" and press Pennants | The note, to read. There is nothing to write in |

## Looking back

| Step | Do | Then |
| --- | --- | --- |
| DAY-24 | Press ⌘K and search for `pennant`, as Jo | The note, the message, the task and the code |
| DAY-25 | The same as Noor | Only the note, and the event in Noor's own calendar |
| DAY-26 | In Sam's terminal, `nbk op undo_since preview=true since=0 user=claude under=/launch/tasks` | What would be taken back of what Claude ever did to the tasks. Nothing is changed yet |
| DAY-29 | As Sam, open "avatars" and then "claude". Under the list, press "Undo all since …". Look into `launch`, come back, and press "Put it all back" | `colors.md` is gone, and then it is there again |

## Not there yet

- A pull request has no screen. Opening, reviewing and merging is for a terminal, or for an AI.
- An address that is typed into a comment stays plain text. A pasted link of something in here gets its name.
- The button "Add" at the top of the tasks goes to the last group, which is "Done". What is written there counts as finished.
- The task does not become done by itself when its code is merged, and it does not show the pull request.

## Never tried

- Safari, Firefox and a phone. All of this was done in Chromium, without a visible window.
- `nbk login` with a browser that opens by itself.
- Several real people at once.
