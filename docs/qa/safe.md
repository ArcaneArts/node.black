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

## Something is missing

| Step | Do | Then |
| --- | --- | --- |
| SAFE-13 | End `nbk demo`. Remove the largest file below `DEMO/blobs`, start `nbk demo` again, then `nbk backup now --folder DEMO` | "Something is wrong here: 1 file is missing here, and is safe in the backup" |
| SAFE-14 | The same, and then `nbk backup add /tmp/other --folder DEMO` with a new folder | "1 file is missing here, and no backup has it". Everybody who runs the organization gets a notice |
| SAFE-15 | `nbk restore /tmp/other --folder /tmp/less --key-file /tmp/key.txt` | "Not everything is as it was at …", what was wrong when the state was made, and "Lost:" with the way to the file by name |

## The disk goes away

On a Mac. This only touches a disk that it makes itself.

| Step | Do | Then |
| --- | --- | --- |
| SAFE-16 | `hdiutil create -size 1g -fs APFS -volname gone /tmp/gone.dmg`, `mkdir /tmp/gone`, `hdiutil attach -nobrowse -mountpoint /tmp/gone /tmp/gone.dmg`, then `nbk serve --folder /tmp/gone/org --listen 127.0.0.1:4796`. Sign in with the link and write a note | It works as always |
| SAFE-17 | `hdiutil detach -force /tmp/gone` while the page is open, then write another note, and open another folder | "The disk of this server is not answering". The folder "cannot be shown right now", and nothing says that it was removed. In the terminal one line says that the disk is gone and where it was, and no other follows. The server takes next to no processor time |
| SAFE-18 | `hdiutil attach -nobrowse -mountpoint /tmp/gone /tmp/gone.dmg` | Within seconds the server says that the disk is back and starts itself again. You are still signed in, the first note is there, and the second one can be saved now |

## Taking everything out

| Step | Do | Then |
| --- | --- | --- |
| SAFE-11 | `nbk login http://localhost:4748` as Sam, then `nbk export / /tmp/plain` | Plain files in folders like in the tree, and `export.json` that says what each is. `legal` and `money` are not there, because Sam cannot open them |
| SAFE-12 | `NBK_SERVER=http://localhost:4748 NBK_KEY=KEY nbk export / /tmp/claude` | Only what Claude was given |

## Encrypted files and the key

| Step | Do | Then |
| --- | --- | --- |
| SAFE-19 | `find DEMO/blobs -type f \| head -3`, and `head -c 8` of one of them | Names of 80 letters and digits that say nothing, and `nbkblob1` |
| SAFE-20 | Upload a photo in the browser, then `grep -rl JFIF DEMO/blobs DEMO/uploads` | Nothing is found |
| SAFE-21 | As Sam, press "More" for Tidewater, "Settings", and scroll to the end | "Backups" with every place and how old it is, "Make one now", and "The key": that it is only on the server, where it is, and what is not encrypted |
| SAFE-22 | Press "Make one now" | "A backup is being made". The time beside the place is new a moment later |
| SAFE-23 | `nbk key --saved --folder DEMO`, and open Settings again | It no longer says that the key is only on the server |
| SAFE-24 | End `nbk demo`. `mkdir /tmp/stick`, `nbk key --folder DEMO --move-to /tmp/stick/key`, start `nbk demo` again | Everything is there. `DEMO/key` is gone |
| SAFE-25 | End it, `mv /tmp/stick /tmp/pulled`, start it again | "the key of this organization is not at /tmp/stick/key". Nothing is made new. After `mv /tmp/pulled /tmp/stick` it starts |
| SAFE-28 | End it, `rm /tmp/stick/key`, then `nbk key --put-back --folder DEMO` and type what SAFE-3 showed. Before that, try it with another key | Another one is refused. With the right one "The key is back, in DEMO/key", and everything opens |

An organization from before files were encrypted, such as the demo of 25 December:

| Step | Do | Then |
| --- | --- | --- |
| SAFE-26 | Start it with this version, and use it | It works at once. In the terminal "… files were encrypted", and Admins get a notice that says to keep a copy of the key |
| SAFE-27 | The same with a copy of it, and end the server with `kill -9` within the first second, a few times | It starts each time, everything can be opened, and at the end every name in `blobs` has 80 letters |

## Not there yet

- Databases, search and repositories are not encrypted on the server. [What that means](../DESIGN.md#encryption).
- Backups are added and removed in a terminal, not in the app.

## Never tested

- A real disk that is pulled out by hand, a mounted share, and a backup larger than a demo.
- Restoring on another computer.
