# The command line, scripts and AIs

All steps without a star were done on 26 December on a fresh demo: `nbk` and `claude mcp` in a terminal, and AI-25 to AI-28 and AI-37 with a script that uses the same tools as an AI. A star marks a step that needs something a script on this Mac does not have. It is for a person.

`nbk demo` prints a link for each person. The steps are for a terminal, beside a browser where Sam is signed in. It also prints a key for an AI that works as Claude. Where a step says `KEY`, put that one in.

What a key may do, and cutting it off, is also in [People, sharing and AIs](people.md), from WHO-22 on. Pushing code as Claude is in [One day of work](day.md).

## `nbk`, as yourself

| Step | Do | Then |
| --- | --- | --- |
| AI-1 | `nbk login http://localhost:4748` | The browser asks "Let nbk on a Mac in?", or what your computer is. Press "Let it in". The terminal says that you are signed in as Sam |
| AI-2 | `nbk ls /` and `nbk ls /booking` | What is there, with its kind, its size, when it was changed and by whom. `legal` and `money` say "closed" |
| AI-3 | `nbk cat "/booking/002 no accounts.md"` | The text of the note |
| AI-4 | `echo "bring a towel" > towel.txt`, `nbk put towel.txt /booking`, `nbk cat /booking/towel.txt` | It is in `booking`, also in the browser |
| AI-5 | `echo "bring two" \| nbk put - /booking/towel.txt` | Still one file. In the browser it has two versions |
| AI-6 | `nbk get /booking/towel.txt`, in the folder where `towel.txt` is already | It refuses, and says that `--force` replaces it |
| AI-7 | `nbk mv /booking/towel.txt "/booking/what to bring.txt"`, `nbk find bring --under /booking` | It has the new name, and is found by it, a moment later |
| AI-8 | `nbk share "/booking/what to bring.txt" noor --as read --until friday`, then `nbk unshare "/booking/what to bring.txt" noor` | Everybody with access, with Noor and the end of the next Friday. Then without Noor |
| AI-9 | `nbk ls /money`, and `nbk ls /nowhere` | "no access: this needs Read", and "/nowhere was not found" |
| AI-10 | `nbk do /launch/dates` | Everything a calendar can do, and what each of it asks for |
| AI-11 | `nbk do "/booking/test rows" quick_add text="Row with Mika tomorrow at 11"` | What it understood. The event is in the calendar in the browser |
| AI-12 | `nbk op`, and `nbk op move` | Every operation there is, in one line each. Then what `move` takes |
| AI-34 | `nbk op set_choices`, then `nbk op set_choices values='{"open/json": "code"}'` and `nbk op get_choices`. Then `nbk op set_choices values='{"open/json": null}'` | What it takes. Then what you chose, which only you can see. Then nothing |
| AI-35 | With a browser open, `nbk op set_choices values='{"colors/accent": {"hue": 250, "saturation": 80}}'`, then `{"colors/accent": "blue"}`, then `{"colors/accent": null}` in its place | The buttons in the browser turn blue. The second is refused and says what a color is. The third takes it back |


## Claude Code, as you

`claude mcp add` keeps a server for the folder you are in. So make an empty folder for this, and nothing else changes.

| Step | Do | Then |
| --- | --- | --- |
| AI-13 * | `claude mcp add --transport http tidewater http://localhost:4748/mcp`, then `claude mcp login tidewater` | The browser asks "Let Claude Code in?". It says that the answer goes to a program on this device, and asks which avatar it becomes: Claude, or Sam, which is you. Nothing is picked |
| AI-14 * | Press "Let it in". Then pick Sam, look at what it says, and press it again. Show that it is you if it asks | First "This needs an answer". Then that history shows what it does as yours. `claude mcp list` says "Connected" |
| AI-15 * | Start `claude` and ask: "What is in tidewater?" | Everything Sam sees. `legal` and `money` are closed to it as well |
| AI-16 * | "Add to 002 no accounts that this is still true in December" | The note changes in the browser, and its history says "Sam" |
| AI-17 * | "Read the lease in /legal" | "No access". It is told that it may ask in Sam's name, and to ask Sam first. Dana has no notice |
| AI-18 * | On Sam's page, look at "What works as you", and at "Ways in" at the right | "Claude Code can do everything you can", and what it opened. One line for a person and one for an AI |
| AI-19 * | Pull the mark on the line under the map back, and press "Undo all since …" | Only what the AI did is undone, and nothing that Sam did |
| AI-20 * | Press "Cut off", and ask it for anything. Then "Let it back in", in the menu beside its name at the right | It reaches nothing, and `claude mcp list` says "Needs authentication". Then "Connected" again |
| AI-21 * | At "An AI, over MCP", open the menu and press "Move to another avatar". Make one called Helper, and press "Move it" | `claude mcp list` still says "Connected". Asked what it can open, it says only a folder of its own |
| AI-22 * | Open Helper's page. In the same menu press "Take off", and then "Take it off" | It reaches nothing, and there is no way to let it back in |

## Claude Code, as an avatar of its own

| Step | Do | Then |
| --- | --- | --- |
| AI-23 | `claude mcp add --transport http claude http://localhost:4748/mcp --header "Authorization: Bearer KEY"`, then `claude mcp list` | "Connected". No browser is needed |
| AI-24 | The same with `/mcp/claude` at the end of the address and another name | "Failed to connect", and that nothing is at this address. There is one, and the key says which avatar it is |
| AI-25 | Ask: "As claude, what can you open?" | `boathouse disk`, `booking`, `general`, `handbook.md`, `launch`, `support`, `workshop` and a folder of its own |
| AI-26 | "Look into /money", and "Make a note called try in /workshop" | Both are refused. For `workshop` it has Read and needs Write |
| AI-27 | As Ines, open Notices and press Claude's | The Share window of "money". "Asked for access" says that Claude wants Read, and how often it tried |
| AI-28 | As Lee, the same for "workshop" | Claude wants Write |
| AI-29 * | `claude mcp add --transport http as-claude http://localhost:4748/mcp`, then `claude mcp login as-claude`. Pick Claude | "Something is connected to Claude now", and that it stops when this one comes in |
| AI-30 * | Let it in, have it change a note in `booking`, and look at the note. Then `claude mcp list` | "Claude" changed it. The one from AI-23 says "Failed to connect", because an avatar has one AI at a time |
| AI-37 | Before that, `nbk share /booking claude --as admin` as Sam, because only an Admin makes a link. Then ask: "Make a link for anybody to /booking, called Printer". Open the address in a window that remembers nothing. As Sam, open Claude's page, press "Cut off", and load the page of the link again | What is in `booking`. Then "This link does not work any more": it ends with the AI that made it |
| AI-31 | Start the demo again with `--reset` for a new KEY. In a terminal, `export NBK_SERVER=http://localhost:4748 NBK_KEY=KEY`, then `nbk ls /booking` and `nbk ls /company` | What is in `booking`. "no access: this needs Read" for `company`, which Sam can open and Claude cannot |

## A key for a script

| Step | Do | Then |
| --- | --- | --- |
| AI-32 | Make a key as in WHO-26, for "booking" and only to open things. `echo THE-KEY \| nbk login --key http://localhost:4748`, then `nbk ls /booking` and `nbk ls /launch` | What is in `booking`. "no access: this needs Read" for `launch` |
| AI-33 | `nbk put towel.txt /booking` with it | "no access: this needs Write" |
| AI-36 | `claude mcp add --transport http script http://localhost:4748/mcp --header "Authorization: Bearer THE-KEY"`, then `claude mcp list` | "Failed to connect", and that the key does not work there. A key for a script is no way in for an AI |

## Not there yet

- The rest is under [Server](../KNOWN.md#server) and [Command line](../KNOWN.md#command-line) in KNOWN.md.

## Never tested

- AI-13 to AI-22 and AI-29 to AI-30 with Claude Code since there are only avatars. A script of ours and a browser went through all of it against the real program. AI-23 and AI-24 were done with Claude Code.
- Claude Code with its real model. We use no real account, so a script of ours said which tools to use, and Claude Code did the rest. What a model makes of our words is not known.
- AI-37 with an AI. The same check as in WHO-69 of [People](people.md) makes the link with the key of one, and cuts it off.
- Any other AI app: Claude on the web, Claude Desktop, ChatGPT, Cursor.
- `nbk rm` by hand. The automatic tests do it.
- `nbk` on Windows, and on Linux by hand.
- The keychain. Claude Code kept its key in a file, because we do not touch the keychain of this Mac.
