# Backup and restore

Done step by step on the demo of a fresh copy, on 25 December. The steps are for a terminal, while `nbk demo` runs in another one. `DEMO` is the folder that `nbk demo` prints ("Everything is kept in …"), and `KEY` is the key it prints for Claude.

## Copies

| Step | Do | Then |
| --- | --- | --- |
| SAFE-1 | `mkdir /tmp/copies`, `nbk backup add /tmp/copies --folder DEMO` | "done, 3.0 MB written". It warns that this is on the same disk, and that the key is only on this computer |
| SAFE-2 | `nbk backup list --folder DEMO` | Every 60 minutes, how old the last good one is, and each state |
| SAFE-3 | `nbk key --folder DEMO` | `NBK-` and 14 groups of four. Keep it in a file, `/tmp/key.txt` |
| SAFE-4 | `nbk backup check --all --folder DEMO` | "1 of 1 states are whole" |

## Restoring

| Step | Do | Then |
| --- | --- | --- |
| SAFE-5 | In the browser as Sam, move `/booking/002 no accounts.md` to the trash. Then `nbk restore /tmp/copies --folder /tmp/again --key-file /tmp/key.txt` | "Everything is as it was at …". It says that what happened since is not in it, and that access taken away since is there again |
| SAFE-6 | `nbk serve --folder /tmp/again --listen 127.0.0.1:4795`, and sign in there as Sam | The same organization, and the note is in `booking`. In the demo it is still in the trash |
| SAFE-7 | `git clone http://claude:KEY@localhost:4795/git/booking/boathouse` | The code with its history. The key of the demo works there as well, because it is the same organization |
| SAFE-8 | Change one letter of the key in `/tmp/key.txt`, and restore into another folder | "something was typed wrong, the end does not fit the rest". Nothing is made |
| SAFE-9 | Change a byte in the largest file below `/tmp/copies/packs`, then SAFE-4 again | It names the damaged file and what is missing |
| SAFE-10 | `nbk backup now --folder DEMO`, then SAFE-4 again | What was damaged was copied again. All states are whole |

## Taking everything out

| Step | Do | Then |
| --- | --- | --- |
| SAFE-11 | `nbk login http://localhost:4748` as Sam, then `nbk export / /tmp/plain` | Plain files in folders like in the tree, and `export.json` that says what each is. `legal` and `money` are not there, because Sam cannot open them |
| SAFE-12 | `NBK_SERVER=http://localhost:4748 NBK_KEY=KEY nbk export / /tmp/claude` | Only what Claude was given |

## Not there yet

- What is stored on the server is not encrypted there. Backups are.
- There is no page for backups in the app. Everybody who runs the organization gets a notice when one fails.

## Never tested

- A disk that is pulled out by hand, a mounted share, and a backup larger than a demo.
- Restoring on another computer.
