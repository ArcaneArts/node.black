# Backup and restore

Done step by step on the demo of a fresh copy, on 26 December. **With a star, you are the first to do it.** The steps are for a terminal, while `nbk demo` runs in another one. `DEMO` is the folder that `nbk demo` prints ("Everything is kept in …"), and `KEY` is the key it prints for Claude.

## Copies

| Step | Do | Then |
| --- | --- | --- |
| SAFE-1 | `mkdir /tmp/copies`, `nbk backup add /tmp/copies --folder DEMO` | "done", and a few MB written. It warns that this is on the same disk, and that the key is only on this computer |
| SAFE-2 | `nbk backup list --folder DEMO` | Every 60 minutes, how old the last good one is, and each state |
| SAFE-3 | `nbk key --folder DEMO` | `NBK-` and 14 groups of four. Keep it in a file, `/tmp/key.txt` |
| SAFE-4 | `nbk backup check --all --folder DEMO` | "1 of 1 states are whole" |

## Restoring

| Step | Do | Then |
| --- | --- | --- |
| SAFE-5 | In the browser as Sam, move `/booking/002 no accounts.md` to the trash. Then `nbk restore /tmp/copies --folder /tmp/again --key-file /tmp/key.txt` | "Everything is as it was at …". It says that what happened since is not in it, and that access taken away since is there again |
| SAFE-6 | `nbk serve --folder /tmp/again --listen 127.0.0.1:4795`, and sign in there with the link of Sam that `nbk demo` printed, with 4795 in it. It is no demo, so the link works once. Dana's is refused, because it is the last way in of the only Admin. `nbk serve --let-in dana` prints another one | The same organization, and the note is in `booking`. In the demo it is still in the trash |
| SAFE-7 | `git clone http://claude:KEY@localhost:4795/git/booking/boathouse` | The code with its history. The key of the demo works there as well, because it is the same organization |
| SAFE-35 | `ls -ld /tmp/again` after SAFE-5 | `drwx------`: nobody else on this computer can look into it |
| SAFE-8 | Change one letter of the key in `/tmp/key.txt`, and restore into another folder | "something was typed wrong, the end does not fit the rest". Nothing is made |
| SAFE-9 | Change a byte in the largest file below `/tmp/copies/packs`, then SAFE-4 again | It names the damaged file and what is missing, and that no state is whole |
| SAFE-10 | `nbk backup now --folder DEMO`, then SAFE-4 again | Everything that is still here was copied again, and there is one state more. If only small things changed since SAFE-1, "the newest state is whole. An older one lacks something": the database is not the one from then any more. If nothing changed, all are whole |

## In another house

A server for S3 and one for SFTP run on your computer. Start both in a terminal of their own: `cargo run -p nbk-mount --features stand-in --example servers 9400`. It prints the name, the password, the bucket `harbor` and the key of the SFTP server. Everything in them is gone when it ends.

| Step | Do | Then |
| --- | --- | --- |
| SAFE-36 | As Dana, open the three dots of Tidewater, "Settings", and scroll to "Backups". Press "Add a place". Choose "A bucket", address `http://127.0.0.1:9400`, bucket `harbor/backup`, access key `sam`, and a wrong secret key | "The secret does not belong to this key" stands below that field. Nothing was added |
| SAFE-37 | The right secret key, which is the password that the servers printed | "The first backup is being made". The place is in the list with "On 127.0.0.1:9400, every hour", and a moment later how old it is |
| SAFE-38 | `nbk backup add sftp://sam@127.0.0.1:9402/copies/backup --folder DEMO` | It asks for the password and does not show it. It says which key the server shows, the same as the servers printed. "done, … written" |
| SAFE-39 | `nbk backup list --folder DEMO`, and `grep -r "correct horse" DEMO/backup` | Both places, and the command that restores each from any computer. The password is nowhere |
| SAFE-40 | `nbk backup check --all s3+http://sam@127.0.0.1:9400/harbor/backup --folder /tmp/nothing --key-file /tmp/key.txt` | It asks for the secret key, and all states are whole. There is no organization in that folder |
| SAFE-41 | `nbk restore s3+http://127.0.0.1:9400/harbor/backup --user sam --folder /tmp/from-the-bucket --key-file /tmp/key.txt`, and start it as in SAFE-6 | "Everything is as it was at …", and it is |
| SAFE-45 | Type `busy` in the terminal of the servers, then "Make one now". The same with `slow` | The backup is made, only later |
| SAFE-46 | Type `full`, add a file of a few MB, "Make one now". Then `fine`, and "Make one now" | After some seconds Settings says since when it does not work, and that the server is full. Older moments are still there. After `fine` it works again |
| SAFE-42 | End the servers, wait until the next backup is due or press "Make one now" | Within a minute Settings says since when it does not work, and that the server does not answer. An hour later everybody who runs the organization gets one notice, and no second one |
| SAFE-43 | Start the servers again | The bucket is empty now, so it says that there is no backup there. It does not begin a new one by itself. "Change" and "Save" do, after you say that it is you. The SFTP server shows another key than before, because it is a new one, so nothing is sent there. "Change" has that key, and without it the new one counts |
| SAFE-44 | In the menu of a place, "Stop using it", then "Undo" | It is gone from the list, and back without asking for its password |

## Something is missing

| Step | Do | Then |
| --- | --- | --- |
| SAFE-13 | End `nbk demo`. Remove the largest file below `DEMO/blobs`, start `nbk demo` again, then `nbk backup now --folder DEMO` | "Something is wrong here: 1 file is missing here, and is safe in the backup" |
| SAFE-14 | The same, and then `nbk backup add /tmp/other --folder DEMO` with a new folder | "2 files are missing here, and this backup does not have them either". The first one has both, and says so. Everybody who runs the organization gets a notice, with the name of the backup that lacks them |
| SAFE-15 | `nbk restore /tmp/other --folder /tmp/less --key-file /tmp/key.txt` | "Not everything is as it was at …", what was wrong when the state was made, and "Lost:" with the way to the file by name |

## The disk goes away

On a Mac. This only touches a disk that it makes itself.

| Step | Do | Then |
| --- | --- | --- |
| SAFE-16 | `hdiutil create -size 1g -fs APFS -volname gone /tmp/gone.dmg`, `mkdir /tmp/gone`, `hdiutil attach -nobrowse -mountpoint /tmp/gone /tmp/gone.dmg`, then `nbk serve --folder /tmp/gone/org --listen 127.0.0.1:4796`. Sign in with the link and write a note | It works as always |
| SAFE-17 | `hdiutil detach -force /tmp/gone` while the page is open, then write another note, and open another folder | "The disk of this server is not answering". The folder "cannot be shown right now", and nothing says that it was removed. In the terminal a line says that the disk is gone and where it was, and not one more for each question. The server takes next to no processor time |
| SAFE-18 | `hdiutil attach -nobrowse -mountpoint /tmp/gone /tmp/gone.dmg` | Within seconds the server starts itself again, and the terminal says where it is, as at the start. You are still signed in, and the first note is there. So is what you typed into the second one meanwhile |

## Taking everything out

| Step | Do | Then |
| --- | --- | --- |
| SAFE-11 | `nbk login http://localhost:4748` as Sam, then `nbk export / /tmp/plain` | Plain files in folders like in the tree, and `export.json` that says what each is. `legal` and `money` are not there, because Sam cannot open them. It says that the two vaults are not in it |
| SAFE-12 | `NBK_SERVER=http://localhost:4748 NBK_KEY=KEY nbk export / /tmp/claude` | Only what Claude was given |

## Encrypted files and the key

| Step | Do | Then |
| --- | --- | --- |
| SAFE-19 | `find DEMO/blobs -type f \| head -3`, and `head -c 8` of one of them | Names of 80 letters and digits that say nothing, the first two of them as a folder, and `nbkblob1` |
| SAFE-20 | Upload a photo in the browser, then `grep -rl JFIF DEMO/blobs DEMO/uploads` | Nothing is found |
| SAFE-21 | As Dana, open the three dots of Tidewater, "Settings", and scroll to the end. Sam does not have that entry | "Backups" with every place and how old it is, "Make one now", and "The key": that it is only on the server, where it is, and what is not encrypted |
| SAFE-22 | Press "Make one now" | "A backup is being made". The time beside the place is new a few seconds later |
| SAFE-23 | `nbk key --saved --folder DEMO`, and open Settings again | It no longer says that the key is only on the server |
| SAFE-24 | End `nbk demo`. `mkdir /tmp/stick`, `nbk key --folder DEMO --move-to /tmp/stick/key`, start `nbk demo` again | Everything is there. `DEMO/key` is gone |
| SAFE-25 | End it, `mv /tmp/stick /tmp/pulled`, start it again | "the key of this organization is not at /tmp/stick/key". Nothing is made new. After `mv /tmp/pulled /tmp/stick` it starts |
| SAFE-28 | End it, `rm /tmp/stick/key`, then `nbk key --put-back --folder DEMO` and type what SAFE-3 showed. Before that, try it with another key | Another one is refused. With the right one "The key is back, in DEMO/key", and everything opens |

An organization from before files were encrypted, such as the demo of 25 December:

| Step | Do | Then |
| --- | --- | --- |
| SAFE-26 | Start it with this version, and use it | It works at once. In the terminal "… files were encrypted", and Admins get a notice that says to keep a copy of the key |
| SAFE-27 | The same with a copy of it, and end the server with `kill -9` within the first second, a few times | It starts each time, everything can be opened, and at the end every name in `blobs` has 80 letters |

## A restored server and computers that know more

Two folders stand for two computers. `A` is the address of the server, `http://localhost:4797`, and `KEY` a key for Sam, made on Sam's page: "Connect an AI", "A key for a script".

| Step | Do | Then |
| --- | --- | --- |
| SAFE-29 | `nbk serve --folder /tmp/org --listen 127.0.0.1:4797`. Sign in as Sam. Make `/tmp/one` and `/tmp/two`, put `plan.md` in the first, and run `nbk sync /tmp/one /Work --server A --state /tmp/s1` and the same with `two` and `s2`, both with `NBK_KEY=KEY` | Both folders and the server have the file |
| SAFE-30 | `nbk key --folder /tmp/org > /tmp/paper`, `nbk backup add /tmp/org-copies --folder /tmp/org`. Then change `plan.md` in one folder and add a file in the other | Both have both |
| SAFE-31 | End the server. `nbk restore /tmp/org-copies --folder /tmp/org2 --key-file /tmp/paper`, then `nbk serve --folder /tmp/org2 --listen 127.0.0.1:4797` | Within a minute the new file is in the app. `plan.md` is as it was in the backup, and `plan (before the restore).md` beside it has the change. The same in both folders, each once |
| SAFE-32 | Make an avatar Claude, give it Read in `/Work`, make a backup with `nbk backup now`. Then take Claude out, write a new file in a folder, and do SAFE-31 again into `/tmp/org3` | `nbk sync` says that somebody may have access again. The new file is in the folder and not on the server. Under Sharing, Claude is back |
| SAFE-33 | Take Claude out again. End `nbk sync`, and start it with `--give-back` | The file is on the server now |
| SAFE-34 * | The same with the desktop app in place of `nbk sync` | The tray says "The server was put back from a backup", what is only on this Mac, and has "Put it back" and "See who can open it" |

## Not there yet

- Databases, search and repositories are not encrypted on the server. [What that means](../DESIGN.md#encryption).
- Backups to WebDAV or FTP.

## How far this was tried

- SAFE-26 and SAFE-27 on a demo that the program of 25 December had made. Four copies of it, and the server was killed three times in each while it encrypted.
- SAFE-34 only with made-up data on the screen.

## Never tested

- A real bucket, and an SFTP server that is not ours. That needs an account of yours: SAFE-36 to SAFE-41 with it.
- A real disk that is pulled out by hand, and a mounted share.
- Restoring on another computer.
