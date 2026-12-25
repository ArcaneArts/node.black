# The command line, scripts and AIs

Done step by step on the demo by whoever built it. Everybody's password is `low tide at six`. The steps are for a terminal, beside a browser where Sam is signed in. `nbk demo` prints a key for the avatar Claude. Where a step says `KEY`, put that one in.

What a program may do, and cutting it off with a key, is also in [People, sharing and AIs](people.md), from WHO-22 on. Pushing code as Claude is in [One day of work](day.md).

## `nbk`, as yourself

| Step | Do | Then |
| --- | --- | --- |
| AI-1 | `nbk login http://localhost:4748` | The browser asks "Let nbk … in?", with the name of your computer. Press "Let it in". The terminal says that you are signed in as Sam |
| AI-2 | `nbk ls /` and `nbk ls /booking` | What is there, with its kind, its size, when it was changed and by whom. `legal` and `money` say "closed" |
| AI-3 | `nbk cat "/booking/002 no accounts.md"` | The text of the note |
| AI-4 | `echo "bring a towel" > towel.txt`, `nbk put towel.txt /booking`, `nbk cat /booking/towel.txt` | It is in `booking`, also in the browser |
| AI-5 | `echo "bring two" \| nbk put - /booking/towel.txt` | Still one file. In the browser it has two versions |
| AI-6 | `nbk get /booking/towel.txt`, in the folder where `towel.txt` is already | It refuses, and says that `--force` replaces it |
| AI-7 | `nbk mv /booking/towel.txt "/booking/what to bring.txt"`, `nbk find bring --under /booking` | It has the new name, and is found by it |
| AI-8 | `nbk share "/booking/what to bring.txt" noor --as read --until friday`, then `nbk unshare "/booking/what to bring.txt" noor` | Everybody with access, with Noor and when that ends. Then without Noor |
| AI-9 | `nbk ls /money`, and `nbk ls /nowhere` | "no access: this needs Read", and "/nowhere was not found" |
| AI-10 | `nbk do /launch/dates` | Everything a calendar can do, and what each of it asks for |
| AI-11 | `nbk do "/booking/test rows" quick_add text="Row with Mika tomorrow at 11"` | What it understood. The event is in the calendar in the browser |
| AI-12 | `nbk op`, and `nbk op move` | Every operation there is, in one line each. Then what `move` takes |
| AI-34 | `nbk op set_choices`, then `nbk op set_choices values='{"open/json": "code"}'` and `nbk op get_choices`. Then `nbk op set_choices values='{"open/json": null}'` | What it takes. Then what you chose, which only you can see. Then nothing |
| AI-35 | With a browser open, `nbk op set_choices values='{"colors/accent": {"hue": 250, "saturation": 80}}'`, then `{"colors/accent": "blue"}`, then `{"colors/accent": null}` in its place | The buttons in the browser turn blue. The second is refused and says what a color is. The third takes it back |


## Claude Code, on your account

`claude mcp add` keeps a server for the folder you are in. So make an empty folder for this, and nothing else changes.

| Step | Do | Then |
| --- | --- | --- |
| AI-13 | `claude mcp add --transport http tidewater http://localhost:4748/mcp`, then `claude mcp login tidewater` | The browser asks "Let Claude Code in?". It says that the answer goes to a program on this device. Nothing is chosen yet |
| AI-14 | Press "Also change them", press "booking" on the map, and then "Let it in". Show that it is you if it asks | "It can open and change booking" before you press. Then `claude mcp list` says "Connected" |
| AI-15 | Start `claude` and ask: "What is in tidewater?" | Only `booking`. It says that this is what it was given |
| AI-16 | "Add to 002 no accounts that this is still true in December" | The note changes in the browser. It says "Sam, through Claude Code" |
| AI-17 | "Read the launch brief in /launch" | "No access". It is told to go on without it, and to say so |
| AI-18 | Open Notices as Sam | "Claude Code would like to open this, on your account", with "launch". Pressing it opens your own page |
| AI-19 | As Mika, open the Share window of "launch" | Nothing about it. What a program of Sam's may do is for Sam |
| AI-20 | On Sam's page, choose Claude Code, press Change, "Only open things", press "launch" on the map, Save. Ask for the launch brief again, and for a change to it | It reads the brief at once. The change is refused |
| AI-21 | Press "Cut off", and ask it for anything | It reaches nothing. `claude mcp list` says "Needs authentication" |
| AI-22 | Press "Let it back in" | `claude mcp list` says "Connected" again |

## Claude Code, as the avatar

| Step | Do | Then |
| --- | --- | --- |
| AI-23 | `claude mcp add --transport http claude http://localhost:4748/mcp/claude --header "Authorization: Bearer KEY"`, then `claude mcp list` | "Connected". No browser is needed |
| AI-24 | The same with `/mcp` at the end of the address and another name | Refused, and it says at which address this key works |
| AI-25 | Ask: "As claude, what can you open?" | `booking`, `general`, `handbook.md`, `launch`, `workshop` and a folder of its own |
| AI-26 | "Look into /money", and "Make a note called try in /workshop" | Both are refused. For `workshop` it has Read and needs Write |
| AI-27 | As Ines, open Notices and press Claude's | The Share window of "money". "Asked for access" says that Claude wants Read, and how often it tried |
| AI-28 | As Lee, the same for "workshop" | Claude wants Write |
| AI-29 | `claude mcp add --transport http as-claude http://localhost:4748/mcp/claude`, then `claude mcp login as-claude` | "Let Claude Code in as Claude?" It can use everything shared with Claude, so there is nothing to choose |
| AI-30 | Let it in, have it change a note in `booking`, and look at the note | "Claude, through Claude Code" |
| AI-31 | In a terminal, `export NBK_SERVER=http://localhost:4748 NBK_KEY=KEY`, then `nbk ls /booking` and `nbk ls /company` | What is in `booking`. "no access: this needs Read" for `company`, which Sam can open and Claude cannot |

## A key for a script

| Step | Do | Then |
| --- | --- | --- |
| AI-32 | Make a key as in WHO-26, for "booking" and only to open things. `echo THE-KEY \| nbk login --key http://localhost:4748`, then `nbk ls /booking` and `nbk ls /launch` | What is in `booking`. "no access: this needs Read" for `launch` |
| AI-33 | `nbk put towel.txt /booking` with it | "no access: this needs Write" |

## Not there yet

- `nbk ls /` with a key that cannot open the top says "no access", and not what the key can open. An AI over MCP gets that list. The repair is in [#241](https://github.com/ArcaneArts/node.black/pull/241).
- The rest is under [Server](../KNOWN.md#server) and [Command line](../KNOWN.md#command-line) in KNOWN.md.

## Never tested

- Claude Code with its real model. We use no real account, so a script of ours said which tools to use, and Claude Code did the rest. What a model makes of our words is not known.
- Any other AI app: Claude on the web, Claude Desktop, ChatGPT, Cursor.
- `nbk rm` by hand. The automatic tests do it.
- `nbk` on Windows, and on Linux by hand.
- The keychain. Claude Code kept its key in a file, because we do not touch the keychain of this Mac.
