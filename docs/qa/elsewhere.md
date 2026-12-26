# A folder on another server

[How to start](../QA.md#start). Most of this was done in a browser by whoever built it, on the demo and with the servers below. AWAY-6, 8, 9, 10, 17, 21 and 29 were only tried in tests of the core. AWAY-28 was tried in a test that plays Windows. AWAY-22 to 26 were not tried at all, because nothing here has met a real provider.

The demo has one already: `boathouse disk`. It is on a small WebDAV server that the demo starts itself, and its files are in a real folder on this computer. `nbk demo` prints where. Whatever you do in there with Finder is somebody else working on that disk.

## The boathouse disk

| Step | Do | Then |
| --- | --- | --- |
| AWAY-1 | As Lee, open `boathouse disk` | It looks like every other folder, with drawings and photos in it. `photos` shows small pictures |
| AWAY-2 | Open `old price list.csv`, change a price, and look at the file in Finder | The new price is there within a few seconds |
| AWAY-3 | In Finder, put a picture into `photos`, with that folder open in the browser | It shows up by itself, in 20 seconds at most |
| AWAY-4 | In Finder, rename `photos` to `pictures`, and wait for it to change in the browser | The same folder with a new name. A comment in it from before is still there |
| AWAY-27 | Open `drawings / older hulls.zip`, and a file in it | It opens where it is. Nothing is unpacked on the disk |
| AWAY-5 | As Sam, open `boathouse disk` | `wages` is closed. Searching for `first months` finds nothing for Sam, and one file for Dana |
| AWAY-29 | In Finder, move `wages` into `drawings`. Open `drawings` as Sam while it moves, and after | `wages` is closed there too, at every moment |
| AWAY-6 | Move something out of it into `workshop`, and back | It is gone from the disk, and then it is there again, with its comments |
| AWAY-7 | Throw a file away, and press "Undo". Look in Finder both times | It goes, and it comes back |
| AWAY-8 | Drag a chat channel into it | It says that only files and folders go in there |
| AWAY-9 | As Lee, comment on a photo, name Sam in it, and look at who opened it | As with every other file |
| AWAY-10 | In the desktop app, choose "Always sync" on `drawings`. Change a file on this computer | It goes to our server, and from there to the disk |

## Connecting one

`cargo run -p nbk-mount --features stand-in --example servers` starts a server of each kind on this computer and prints how to connect to them. They forget everything when you stop them. Add `127.0.0.1` under Settings, "Servers in your own network" first.

| Step | Do | Then |
| --- | --- | --- |
| AWAY-11 | As Dana, in a folder of your own: Add, "Folder on another server", S3. Type what the program printed | It opens, with `plans` in it. Nobody asked for a region |
| AWAY-12 | The same with a wrong secret key | It says so at that field. Everything else you typed is still there |
| AWAY-13 | The same with SFTP, WebDAV and FTP | Each opens |
| AWAY-26 | Put what you typed in a file, `{ "in": "/", "name": "bucket", "kind": "mount", "input": { "way": "s3", "server": "…", "folder": "harbor", "user": "…", "password": "…" } }`, and run `nbk op create - < file.json` | The same from a terminal. The password was on no command line. `nbk ls /bucket` shows what is in it |
| AWAY-14 | Take `127.0.0.1` off the list, and connect again | It says that the server is in a private network, and who has to allow it |
| AWAY-15 | Open the menu of the connected folder, "Connection" | Everything but the passwords. An empty password keeps the one from before. Somebody without Admin cannot open it |
| AWAY-16 | Under "More", set "Copies to take things back" to 0. Open a file in the WebDAV folder | A line says that a change cannot be taken back. The menu has "Delete for good" where "Move to trash" was |
| AWAY-17 | The same in the S3 folder, which keeps every version by itself | No such line, and undo works |

## A server that is gone

| Step | Do | Then |
| --- | --- | --- |
| AWAY-18 | Stop the program with the servers. Open one of the folders, and a folder in it that you opened before | Both are there, and a line says that the server is not answering and how old this is |
| AWAY-19 | Write into a text in it, and add a file | It works. Both say that they are only here so far |
| AWAY-20 | Open other folders, chat and mail meanwhile | Nothing is slower |
| AWAY-28 | Put a folder `private` into one of them and limit it. As somebody without access to it, open `private.` and `PRIVATE` by typing the address | Neither is there, or it is closed. A server on Windows is the one to try this with |
| AWAY-21 | Connect one of your own servers, change the password on that server, and add a file here | An Admin reads why nobody gets in, with a button "Connection". With the new password everything goes on, and the file arrives |

## Your own

Only with files that you have somewhere else too.

| Step | Do | Then |
| --- | --- | --- |
| AWAY-22 | Connect a bucket at a real provider, with a key that is only for that bucket | It opens |
| AWAY-23 | Connect a box at home over SFTP, with a private key | It opens. "Connection", "More" shows the key of the server |
| AWAY-24 | Put a film of a few GB into it from the browser, and stop `nbk` in the middle of it. Start it again | It goes on where it was, and the film plays |
| AWAY-25 | Open the same folder in Cyberduck and work on both sides for a while | Nothing is lost. A file that both changed is there twice |

What does not work is in [KNOWN.md](../KNOWN.md#folders-on-another-server), and what each protocol cannot promise in [ELSEWHERE.md](../ELSEWHERE.md#the-protocols).
