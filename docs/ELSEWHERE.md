# Folders on another server

Settled as S69. A bucket, a disk at home or a web server is connected once, and is a folder in the tree from then on. The core's part is [`crates/nbk-tree/src/away`](../crates/nbk-tree/src/away/mod.rs). The protocols are a driver's.

## What is a node here

**Whatever somebody has seen in such a folder is an ordinary node.** A file is a file and a folder is a folder, with an ID, a place, access, comments, a history and everything else a node has. What nobody has come to yet is not in the tree and costs nothing.

The other way would have been to let the driver list what is over there, as a repository lists its files, and to make a node only for a path that somebody shared or commented on. That was looked at first and dropped:

| | Nodes for what was seen | Paths, and a node here and there |
| --- | --- | --- |
| A limited folder inside | Closed by the one gate that closes every folder | List, search, links, previews, comments, history and logs each have to remember to look |
| Syncing to a computer | The files a device knows already | A second engine |
| Tags, colors, whatever comes later | Work from the first day | Built twice |
| Costs | About 900 bytes for each thing seen | Nearly nothing |

Archives and repositories stay the way they are. What is in them has no access of its own, and nobody writes to it by hand.

## Keeping both sides in line

The tree says how things should be. For each node we remember how it was over there when somebody last looked. Everything follows from comparing the two, as it does for [mail](MAIL.md#keeping-both-sides-in-line):

| Compared with what we remember | Means | So |
| --- | --- | --- |
| Over there is something else | Somebody changed it there | The tree follows |
| The tree has something else | Somebody changed it here | It is carried over |
| Both | Both did | Theirs keeps the name, and ours stands beside it as `plan (from Sam).md` |

- **A change is confirmed when it is safe here,** like every other. Then it goes over, usually within a second. Until it is there, the file says that it is on its way, and it can be read all the time.
- **If the server is gone, changes wait.** The same if it does not let us in any more, such as after somebody changed the password there. Only Admins hear why, and once the settings are right it goes on.
- **If the server says no to a change,** whoever made it hears why after three tries.
- **Each step can be done twice.** The program may die in the middle, or an answer may get lost. Looking again finds out what is left to do.
- **Something is only removed over there because somebody removed it here.** Never because a node, or what we remember, is missing. Letting go of the connection leaves everything where it is.

## Looking

- **Opening a folder the first time** waits for the server, but only until the page somebody asked for is full. The rest of a long folder comes after that.
- **After that** a list comes at once from what is known, and the folder is looked at again. What is new shows up as it is found. `away.looked` says how old the list is.
- **A folder that somebody has open** is looked at every 20 seconds.
- **Everything else** is gone around with nobody waiting: about 400 folders an hour for each server, however many there are, because some servers charge for each question. That way search knows names in folders nobody has opened. Beyond 100,000 things that nobody asked for it stops, and the rest shows up when somebody opens it.
- **Somebody who knows a path** gets there without a list: `nbk cat /bucket/2024/07/report.pdf`. With a link for anybody only what is known already is found, or a stranger could keep the other server busy with names they make up.
- **One folder shows 100,000 things.** Whatever is beyond that is found by its whole name.

**The same thing or another one?** What has the name is the same thing, whatever is in it now, because many programs save by writing a new file. What lost its place is looked for by its size and version, in the same folder and among what has gone from others. If two are alike, neither is taken for it.

**What is gone goes to our trash,** with its comments and with who could open it. If it comes back, all of that does. So a disk that was not there for an hour costs nothing. If the connected folder itself is missing, nothing is believed at all.

## Access

Read, Write and Admin as everywhere, down to a single file. New things get what their folder gives.

- **A limited folder that somebody renames over there stays limited.** The other server does not say that two names were one folder, so we go by what is in it. Whenever a new folder turns up in a connection that has a limited one, it is compared before anybody sees it. If a limited folder is gone, its Admins are told.
- **This cannot be certain.** If nobody ever looked into the limited folder, or somebody over there changed most of it while they moved it, it is a new folder and gets what its place gives. The same if they move a single file out of it. Whoever has the password over there decides what is where.
- **A file is only followed into another folder if the same people can open both.** Otherwise what was said about it would come along.
- **The settings are for Admins.** They have the address and the name. What goes wrong is told without either.

## What may go in

Files and plain folders. Everything else is refused, however it tries to get in: making it, moving it or a folder that has it inside, taking it out of the trash, undo, links.

## Taking things back

Before something is replaced or removed over there, a copy comes here. So undo, the trash and older versions work. All copies together get as much room as an Admin of the folder says, 1,024 MB if nobody did, and the oldest go first.

- **What is larger than that says so before.** `away.no_way_back` is true. It cannot go to the trash, and only an Admin can delete it, for good. Writing over it still works.
- **In a folder that goes to the trash** nobody knows the sizes until somebody has looked. If it turns out to be too much, the folder comes back, nothing was removed, and whoever did it is told.
- **A server that keeps every version** needs no copies, and then nothing is too large.
- **What others do over there** cannot be taken back from here.

## Contents

Nothing is downloaded until somebody opens it, and a film starts in its middle. What a preview needs is brought here once and stays for an hour, up to 64 MB for each file.

A file that nobody has read has no hash. It has a mark, which changes whenever the contents do. A device that syncs it learns the hash when the file arrives.

Files over there take up nothing here. Only copies do, and what is on its way.

**Words in them are only found if an Admin says so,** with `inside`. It reads every file up to 8 MB, and some servers charge for that. Names are always found.

## A server that is slow or dead

Each connected folder has a few places for what is asked of its server: six for people who wait, one for looking around, two for carrying over, and one more for what is larger than 32 MB. So a server that hangs keeps ten threads busy at most, a film on its way does not hold up a note, and nothing outside that folder waits. Everybody who waits for the same folder gets the same answer.

## What was tried

[`away_random.rs`](../crates/nbk-tree/tests/tree/away_random.rs) tells random stories: people here and people there change the same few files, answers get lost after the server did what it was told, the server goes away, the program ends. In the end both sides have to be the same, every text somebody wrote here has to be somewhere, and everything we replaced has to be readable. It found thirteen mistakes while this was built, the last ones in one story of a thousand. `AWAY_SEED=17 AWAY_STEPS=80` tells one again.
