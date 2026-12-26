# Known problems

What does not work yet, or not well. One line each, under its area, with what happens and when. Anything that loses data or lets someone see what they should not does not belong here: it gets fixed.

## Storage

- Notices that were seen are never removed. One row each, so it takes years to matter.
- A file that only a notice still needs is in nobody's storage total.
- Changing contents and records of one node takes two saves.
- If a flush itself fails and the program then dies, the change that was refused can still turn up. Sending the same request again is safe.
- Making thousands of nodes at once gets slower as the store grows, because SQLite moves its log into the file after every 4 MB. A longer log would be faster and would make somebody wait longer now and then.
- Never tried on Windows, on a network disk, or by cutting the power of a real computer. Copies of a small disk stood in for that, on macOS only.
- What programs such as Git write in a node's folder is not flushed by the store.
- `nbk export` takes out what the person who runs it can open. History, comments and who has access are not in it, and neither are the personal folders of others, which each of them can take out.
- `nbk export` starts over if it is interrupted.
- After an older `org.db` is put back, records that changed since the backup are missing from the list of what points at a node, until they change again.
- After an older copy of one node's file is put back, a device that has the newer one is not told until something in that node changes.
- Saying that blobs an older `org.db` does not know may go is one function in the store. No program has a button for it yet.
- Backups in a bucket or over SFTP were only tried against servers of our own on the same computer, never at a real provider.
- A bucket is written over a new connection for each pack, four at a time. Over a long line one connection that stays would be faster.
- The first backup of a repository larger than 1 GB to a slow place keeps people from pushing to it for as long as the rest takes to send.
- For as long as a backup is sent, files that nothing needs any more stay on the disk of the server, and older files are not encrypted. For the first backup over a slow line that can be hours.
- What nothing needs any more stays in a bucket or on an SFTP server for one more day than in a folder.
- If the first file of a backup, `backup.json`, is lost or replaced, that backup cannot be opened, even with the key. In a bucket with versions, bring back the older one.
- Two servers with the same organization, such as an old one and a restored one, can use the same place, and both make states in one list. If one removes old things in the very moment in which the other writes a state, that state can lack something. The next one has it again.
- Whoever adds or removes a place for backups is not in the activity of the organization.
- Backups to WebDAV and FTP are not offered. A share that the computer mounts itself works as a folder.
- A backup reads all of `org.db` each time, about 1 GB for 2 million nodes. Everything else is only read if it changed.
- If something in an older state of a backup is damaged, old states still go, and the room they took is not given back until that state goes as well.
- A mail or a message that was waiting to be sent when a backup was made is sent again after restoring it, even if it had gone out since.
- The databases, the search index and Git repositories are not encrypted on disk, only the contents of files. [DESIGN.md](DESIGN.md#encryption) says what somebody with the disk can read.
- An organization from before is encrypted one file at a time, about 15 to 100 small files a second, depending on how fast the disk saves for certain. Writing takes up to three times as long meanwhile.
- Encrypting the largest file needs that much free room for a moment. If there is none, the server says so and tries again an hour later.
- The key cannot be changed for a new one. Whoever once had it can read every file and backup they get hold of.
- An upload that was under way while the server was updated to encrypt uploads begins again.
- A copy of a film that `ffmpeg` made for a browser stays in the system's folder for temporary files if the server was killed.
- Restoring starts over if it was interrupted. It does not go on from where it was.
- What was typed in a shared text in the last seconds before a backup, ten at most, is not in it. If nobody who typed may save it any more, it can be missing for longer, until somebody else changes something there.
- Who used which program (`programs.db`), uploads that are not finished and imports that are under way are not in a backup.
- While the server runs, `sqlite3` cannot open its databases. A backup can be restored to look into one.
- When the disk of a server comes back, only `nbk serve` on macOS and Linux starts itself again in its place. `nbk demo` ends and says so. On Windows a lost disk was never tried.
- A disk that breaks slowly, so that some of it can still be written, is not taken for one that is gone. Each error is told by itself then.
- A program that has two organizations open, on two disks, can take a new disk for one that is gone and call what is on it locked or damaged, until it is started again. Nothing we have does that. Only our own tests did.

## Computers

- The computer believes the server about who asks. A server that somebody took over can say that it is Sam. What is off in the settings stays off.
- A code is only in memory. If the server is started again, somebody makes a new one.
- Who used a computer for what is in `programs.db`, which is not in the backups.
- `nbk worker` does not start by itself when the computer does. Until then, `launchd`, `systemd` or the Task Scheduler can do it.
- A command without a container that leaves its process group on purpose, as a daemon does, goes on after its job.
- Commands without a container that run at the same time on one computer run as the same user, so one can read the files and variables of another.
- A job in a container can reach the network the computer is in, and what listens there.
- A container can use any image that is on the computer already, and whatever its owner is signed in to with Docker.
- In an image that does not run as root, `/work` belongs to root. Such a job cannot write there.
- A secret with several lines needs a script, and does not work with a program and its arguments in a container.
- The last sign of a secret in Base64 can stay in sight, because it also depends on what comes after it.
- What jobs print, and their files on the server, count in nobody's storage.
- Whoever copies the folder of a worker to a second computer has two with one key. They throw each other off the line, and a job of the one can start again while the other still ends it. A second computer with a key of its own, joining in the place of the first, does wait the full time before anybody else gets its jobs.
- The mark that `jobs` and `uses` give for the next page is a running number of all such rows on the whole server, so it can tell somebody that there are some between theirs that they cannot see. Never what they are, nor how many.
- More than 200 jobs that fit no computer, waiting at once, keep newer ones that would fit from being given out until the old ones are stopped.
- `end_use` ends a terminal or a command, and not a job in the list of what goes on. A job is stopped with `stop_job`.
- An avatar whose handle is written exactly like another avatar's ID matches a line in `settings.toml` that holds that ID, if it asks before the real one does. Name computers by handle, or pin by the ID of an avatar whose handle is not itself an ID.
- The end button of one terminal ends that terminal and what it started. Losing access, being cut off, and `end_use` end every terminal of that person on the computer, and what they left running in ones that are over.
- Nobody gets a notice when a job fails. A driver that started it hears of it and can tell people.
- Files for a job are chosen with the command or the API. The dialog in the app has no field for them.
- A driver gets what its job left as files in a folder, and not as blobs of its own.
- On a Linux with neither Landlock nor user namespaces, commands without a container do not run, because the key of the computer cannot be hidden from them. `hide_key = false` allows it anyway.
- A command without a container can leave something behind that starts later, outside of the job, and that can read the key of the computer. Only a worker that root started runs commands as somebody else.
- On Linux, a command without a container cannot make something new right in the home folder of whoever runs the worker, only in what is in there. `sudo` does not work in one.
- Jobs of many nodes that somebody cannot open make their list of jobs slower to read.
- A program that somebody starts in a terminal with `sudo` belongs to root, and can stay when they are cut off. So can one on a Mac that hides from whoever started it within a second.
- Somebody with an account can say that their computer has any address in a private network, also one it does not have. Others who may read the same file then try to connect there, eight addresses at most, and send the start of an encrypted greeting. They never connect to anything outside of their own networks.
- With a made-up address, somebody with an account can also find out whether a computer of somebody here is in that network, and not whose.
- Somebody who says that they have the key of another computer keeps others from getting files from that one for five minutes. They come from the server then. Nobody gets anything wrong.
- Whoever may read one large file that others have can hold all 64 places of a computer that gives files. Everybody else gets them from the server.
- What somebody left running in a terminal with `nohup` or `tmux` ends when a terminal of theirs is cut off. If they have none open when they lose access or leave the avatar, it goes on, like something they started with SSH.
- In a terminal, an AI can run commands and read what they print. It cannot use a program that fills the screen.
- A terminal does not read its text aloud to somebody who cannot see it.
- Somebody who types in a terminal over a slow line sees each letter once it came back.
- A picture that a program prints in a terminal is not shown.
- A file on a computer that only the server can make readable, such as a Word file, a table or an archive, has to be copied into the tree first. Of a table the text is shown.
- A text on a computer is read in the app and not changed there. `nbk put`, or a copy, does that.
- A folder on a computer cannot be downloaded in one piece. `Copy to` brings it into the tree, and `nbk cp` as well.
- Folders on a computer that somebody looks at are asked for again every ten seconds, because nobody says when something changed.
- Names on a computer that the tree does not allow, such as one with an invisible sign, are left out when copying, and it says so.
- What is being copied is only known until the server is started again. Then it stops, and what was copied stays.
- Whoever has a terminal without being in `full` can read the files of jobs that run on that computer at the same time.
- The screen of a Mac was never seen here, and neither its bar nor its mouse and keyboard were tried. The bar's script compiles, and that is all. The same goes for waking a display that sleeps.
- The screen of a desktop with Wayland is not shown.
- A film on a screen takes two to five times what a video would. Everything else takes about the same.
- Sound does not come over with a screen.
- Only text up to 8 KB goes from one clipboard to the other.
- On a Mac and on Windows, the pointer is always an arrow in the app, whatever it is over there. If a Mac does not allow control, it is not shown at all.
- Keys that the browser or the system keeps for itself, such as Command and Tab, do not get to the other computer. The menu of the page has three of them.
- The bar on Linux writes what its small font does not have, such as Chinese, as boxes.
- Whoever controls a screen can press `End it` in it as well, also in somebody else's bar.
- Whoever controls a screen with a clipboard that is shared can paste there what was copied before they came, and see it.
- A computer whose program somebody changed can put a text in the clipboard of whoever looks at its screen, if they share it.
- Throwing something away on a computer needs its path, because the trash of a system takes nothing else. Somebody on that computer who swaps a folder for a link in exactly that moment decides what goes into the trash.
- Copying a folder on a computer into a link that leads back into it puts copies in copies, until the path is too long or somebody stops it.
- Certificates of your own authority are not accepted, only those that browsers trust. Without TLS it works, because the line is encrypted anyway.
- Never run on Windows, also not the screen. Commands without a container say there that the key cannot be hidden from them.

## Workflows

What GitHub does and we do not, or not the same:

- Tried on a Mac with Docker, where every test of the steps passes, and on Linux only with the worker in a container that shares the network of Docker's own machine. Never on a Linux computer of its own, and never with Podman. Steps on Windows itself will hardly work.
- A firewall on Linux that keeps containers from reaching their own computer also closes the door of a job in a container. Then checking out fails.
- There is no Docker inside of a job in a container. `docker build`, `docker/build-push-action` and the like need `runs-on: self-hosted`. The page of the workflows says so for a job that names Docker.
- No tokens for signing in at a cloud (`id-token`), so no publishing to PyPI or npm without a password, and no provenance.
- Environments have no reviewers, no rules and no secrets of their own. A deployment that waits for a person at GitHub does not wait here. The page says so.
- Nobody can write issues, pull requests, packages or checks with the key of a run. Its API only answers questions: about the repository, a commit, a branch, a pull request and the files that it changes. Everything else gets "501" and says why. GraphQL is missing.
- Steps that ask GitHub about GitHub fail, because that API is not there: CodeQL, Scorecard, and everything that uploads results to the "Security" page.
- The keys of a run open this repository. Checking out another one of the organization, or a private one at GitHub, needs a token of its own. A public one at GitHub needs `github-server-url: https://github.com` and a `ref` next to its name, because names are looked up here.
- A step in a container is root, and at GitHub it is an account that may use `sudo`. So a test that wants to be refused something fails, as one of Gin does, and PostgreSQL does not start from a step. As a service it does. `container:` with `options: --user 1001` is another account, without `sudo`. Doing it as GitHub does means that a program in there may become root, which we forbid (`no-new-privileges`).
- Problem matchers do nothing, so what a compiler prints becomes no mark on a line. `::error` with a file does.
- `pre` of something ready-made runs right before it, and not before the first step.
- `hashFiles` gives another hash than GitHub. It only matters to somebody who writes one down.
- Pushing more than one commit at a time to a branch, or twice within a second, makes one run, for the newest.
- A branch or a tag that is removed starts nothing. Neither do comments, reviews, issues, releases, deployments and the queue for merging.
- `github.server_url` is the address at the door of the job, so a link that a step makes from it leads nowhere for people.
- A secret for a workflow that another one uses can only be handed on as `${{ secrets.NAME }}`, and a job that is a workflow cannot run in several combinations.
- A service that is reached at `localhost` has the same port on both sides. `8080:80` does not work there.
- Variables of a container cannot have several lines, and neither can some variables for a step that is a container, such as `HTTP_PROXY`.
- On a Mac itself, `actions/setup-python` needs the folder `/Users/runner/hostedtoolcache`, made by whoever owns the Mac and open to whoever runs the worker. It is the same with GitHub's own runner.
- An image made of Alpine has to have Node.js for steps in JavaScript. For others it comes from the official image.
- An image that somebody has to sign in for needs `credentials` in the file.
- A run that a push caused is lost if the server ends in the second between the two. The next push runs.
- What `toJSON` gives, and a matrix that comes out of `fromJSON`, has its names in the order of the alphabet and not as they were written. So a job of such a matrix can be called `20, linux` where GitHub says `linux, 20`.
- A job in a container takes a network of its own, and Docker has addresses for about thirty of them, also for other projects on that computer. Without a free one the job fails and says what Docker said. `docker network prune` makes room.
- Two workflows that wait for each other look every ten seconds whether it is their turn.
- Somebody whose name changes keeps their runs. What a job left in the caches of a branch that is gone stays until nobody used it for a week.
- Caches and files on their way do not count in the storage of the repository. The files that a run leaves do.
- The checks of a pull request are for its newest commit. Whether it still works after merging is only known then.
- How long a step took is what the clock of the computer said.
- A workflow is not run again by itself when its computer vanishes in the middle. The run says so, and one press runs what failed again.
- What somebody types to start a workflow by hand is one word in a script. Several flags in one input need `env`. A script that is an input as a whole, `run: ${{ inputs.command }}`, needs `env: { RUN: ... }` and `bash -c "$RUN"`.
- What a schedule runs can use other files of the repository, and everybody who can push to the main branch changes those. It still runs for whoever changed the file with the schedule last. Protect the main branch if that matters.
- In the moment between a push and the first look at its workflows, a check that somebody reported by hand is the only one there. A merge in that moment counts it.
- What the main branch keeps in a cache can be read by every branch, as at GitHub. A secret does not belong in there.
- A script that hands a text of somebody else to one more program which runs it is recognized for the usual ones: shells, `eval`, `ssh`, `sed`, `awk`, Python, Node.js, Perl, Ruby, PHP. For others, such as `psql -c`, it is a variable in quotes and no more. Now and then the step stops where nothing would have happened.
- A job can keep up to 10 GB of unfinished caches and files on the server for a day. With many connections at once it can be somewhat more.
- The programs for `nbk worker github` were tried up to the point where GitHub lets one in. Nobody had a token.

## Chat

- A status for each person, and quiet hours for everything at once, wait for the core. A single channel can be quiet until a moment.
- Every message gives search its sender and whether it has a file. Asking search for those waits for the core.
- What a message said before it was edited or deleted stays in the history of the channel. Only whoever wrote it, or changed it from that, can still read it.
- A direct message belongs to whoever started it. If that person is removed, it goes to whoever gets their things, like the rest of their folder.
- Two people who start a direct message with each other at the same moment get two.
- For somebody who never opened a channel of 100,000 messages, the first count of what is unread takes about a second.
- Emoji of your own are not there yet.
- A thread shows its latest 1,000 replies.
- A message whose files were still on their way when the app was closed keeps its text and asks for the files again. Without a connection, files between two people wait only as long as the app is open.
- A message has cards for the first three things it leads to.
- There is no list of messages that somebody saved. `Remind me` sends a notice, and that is all it does so far.
- A poll shows its first 1,000 answers.
- After a `/`, files such as a web page or a notebook offer `set_value`, although they have no settings to change.
- Commands are for things straight in the folder of a channel, and there are none in a thread. What happens in the folder is shown for the latest 100 lines.
- In a command, `quick_add` of a calendar reads `friday 9:00`. Its `add` wants a time such as `2027-01-08T09:00`, and opens its form for anything else.
- Offline, the line that says so is at the top of the page, and a channel opens at its end. Each message that waits says so itself.

## Calls

- They were tried in browsers. The main app and the Chat app may ask for the microphone and the camera, and nobody has made a call in one. An Android phone that is locked may end it, because that needs a service of its own.
- What a real iPhone does with a call in the background was never tried.
- People in different networks need `nbk serve --relay`. It passes on over UDP only, so a network that allows nothing but web pages has no way in. It listens on IPv4 only.
- Somebody who floods the relay with made-up addresses while there is a call can keep others from getting in through it. Whoever is in stays in, and the server is not hurt.
- The relay does not limit how much somebody in a call sends through it.
- A phone that is locked does not ring, and neither does an app that is closed. In a browser it makes a sound once somebody has pressed something on the page. Until then only the card and the title of the page say it.
- Not every browser lets a page choose the speaker. Then the sound comes out where the device plays everything else.
- A shared screen comes without its sound.
- node.black does not know who is from outside the organization, so it does not hide their address by itself. Everybody can do that for themselves, if the server passes calls on.
- If the server is killed in the second after a call ends, the line about that call is missing.
- After a restart of the server, the line only names people who came back.
- In the two minutes after a restart, somebody with Read can open a call of the last 24 hours again if they know it. They are in it in their own name.
- Right after a restart, somebody who lost access in that very moment can be heard for up to 10 more seconds by people who have not heard of it.

## Mail

- The flags of England, Scotland and Wales are shown as a black flag. They are spelled with invisible letters, and those are taken out.
- A message that arrives with the ID, sender, time and subject of another counts as a copy of it, and only the first is shown. Somebody who got a mail earlier than you could send you a changed one in its place.
- Only the first 200 files and addresses of a message are listed. `message.eml` has all of them.
- Whoever knows the ID and the subject of a mail can write a letter that lands in its conversation.
- Never tried with a real provider. Gmail's way of working was tried on our own copy of it.
- An address of our own has never seen the internet. No real server has sent us anything or taken anything from us.
- Other mail programs cannot open an inbox with an address of our own, because we do not speak IMAP or take mail from them. The apps and the web do.
- Our server gets no certificate by itself. It makes its own, or takes one from files. So a domain here cannot insist on encryption (MTA-STS), and does not ask for reports about it unless you add that record.
- Whether another domain insists on encryption is asked for each letter and not remembered. Somebody who can change the answers of name servers on the way can hide it.
- Behind a proxy on the same computer, all mail seems to come from this computer. Then nobody is counted, and nobody is asked to come again.
- Who came before is only in memory. After a restart somebody new waits a minute once more.
- An address has only letters, digits, dots, dashes, underscores and apostrophes. Others with letters like ü cannot be written to either.
- Reports from other servers about forged mail (DMARC) arrive as ordinary letters, if you ask for them. Nothing reads them, and we send none.
- Between two domains on the same server, mail goes out and comes back in. At home that needs `--mail-name`, because many boxes let nobody in who is inside already.
- An address that leads to an inbox that was deleted for good is still in the list of the domain. Mail to it is refused.
- Microsoft accounts cannot be connected, because they need more than a password. See [what needs the owner](NEEDS-YOU.md#mail).
- Drafts are kept here and are not put in the drafts folder of the server. Drafts from other programs are shown.
- If a provider changes the ID of what we send, as some large ones do, the copy it files shows up as a second message.
- A domain that keeps its mail at Google or Microsoft is not recognized, because we cannot ask for `MX` records. The servers have to be typed in.
- Each message is held in memory once while it is fetched or sent. More than 100 MB is not fetched, and more than 25 MB of files is not sent.
- When a label that only is a mark on a message gets another name, the server keeps the old one.
- Pictures from outside are fetched again each time somebody looks. They are not kept.
- Quotes in a page are only folded away if the mail program marked them as quotes. Outlook does not.
- Of the screens, writing a letter and reading on a phone were tried in Safari's engine, and the rest only in Chromium.
- An answer to an invitation is sent, but the screen forgets it when the page is loaded again.
- Search looks at subjects, names, addresses and the first words. The rest comes from the search of the whole organization, once that is there.
- A draft that was written without a connection is not in the list of drafts until there is one again.

## Domains

- Never tried with a real domain, a registrar, or from outside of one computer. BIND, NSD and Knot were not tried as the second server either.
- Answers are not signed (DNSSEC). A domain that is signed where it is now has to be unsigned at the registrar first, or nobody finds it after the move.
- A server at home cannot hand its domain to the second one. The second one comes for it, so it has to reach home through an open port or a private network.
- Before `nbk serve --dns` answers, it reads every domain. Until then a question waits.
- On a computer with several addresses, an answer over UDP can leave from another one than was asked, and is then thrown away. Give `--dns` the one address the world knows.
- A name in another alphabet is shown the way it goes over the wire, as `xn--…`.
- In a copy, records of a type we do not know are left out, and nobody is told. The first server still has them.
- "What the world sees" asks one server of the ending. If the others disagree, it does not notice.
- The page shows the first 1,000 records of a domain. A zone file and the command line have all of them.
- A change to the comments or the price of a domain also gives it a new number, so that second servers look once for nothing.
- On disk a domain is nothing yet, apart from its zone file when somebody takes it out.
## Automations

- An address that can be called from outside does not start one yet.
- A form that was sent starts one, like any other new row. The automation cannot tell the two apart.
- On the page, steps that find, move, link or write something can be moved and removed, and changed only with `save`. The same goes for a condition with several in it.
- What a step passes on is said with the names of the fields, such as "how it starts", and not with an example of what is in them.
- A run that waits until a time from a closed place shows that time to everybody who can open the automation.
- A step on something new that turns out to be a link fails, because it follows only links that it was given.
- Whoever may change an automation can give it another name, and that name stands beside what it did, also in places they cannot open.
- A mail of more than 5 MB arrives without its list of files at first, so a condition about files does not hold for it.
- A run that waits is stopped when the automation is changed, also by a change that has nothing to do with it.
- Whoever sees that it did something sees its name, also if they cannot open it.

## Vaults

- Opening the Vaults app opens every vault that does not ask, and within the minute after somebody showed who they are, all others too. "Who looked" has a line for each, also if they came for one of them.
- The search in the Vaults app finds nothing in a vault that is closed, and says how many it did not look in.
- Whoever controls the server can change the program that a browser gets from it, and then read a vault that is encrypted end to end once somebody opens it. The apps bring their own program. [VAULT.md](VAULT.md#what-it-protects-against) has all of it.
- A server that lies can bring back an older version of an entry, or leave one out, and nothing notices. To somebody who opens a vault for the first time it can show one of its own, and read what they write there.
- Somebody whose avatar was removed or turned off is shut out of an encrypted vault with the next thing somebody saves there. Until then the key is the old one.
- Removing a person who alone could open an encrypted vault loses it, unless there is a file. Whoever gets their things gets a vault that nobody can open, and is not told before.
- What was removed from a vault stays in the history of the server, sealed, until the vault is deleted for good. Nobody can look at it, and undo brings it back.
- Whoever has Read sees how much space a vault takes, and that somebody changed something and when.
- Undo in a vault needs no proof from a person. It shows nothing, and somebody at an unlocked computer could take back a change with it.
- An AI or a script on somebody's avatar can change its choices, and with that keep their key for encrypted vaults from getting to a new device. A browser that has the key goes on with it.
- A CSV that is taken out of a vault has every value as it is. One that starts with `=` is a formula to a spreadsheet, and somebody else may have written it.
- In an encrypted vault, showing a code or one field sends all hidden parts of that entry, encrypted, and the log says that something was looked at and not what. The server cannot tell them apart.
- A code of an ordinary vault that stays in sight asks for the next one every half a minute. In the log that is one line for five minutes.
- A key for encrypted vaults is made in the first browser that opens one. If two do at the same moment, one of them has to get it from the other.
- An encrypted vault opens the names of all its entries at once. On the Mac this was built on, 1,000 took 0.3 seconds, 5,000 took 0.6 and 10,000 took 1.3, measured outside a browser. A phone was not measured.
- The `nbk` command gets what the server has. For an encrypted vault that is encrypted. The file that opens one is in the format of [age](https://age-encryption.org), but nothing outside of our screens puts the two together yet.
- A site's icon is not shown, because asking for it would tell the site.
- Without HTTPS, and not on the same computer, there are no encrypted vaults, and no passkeys either.
- In a browser on a phone, the picture for the list of open apps may be taken before the page has covered itself. The apps cover themselves.
- On Android, the clipboard forgets a password after a minute only while the app is still running. That part and the covering were built for Android and never run there. On the iPhone both were tried in a simulator.
- Nothing warns of a password that is weak, used twice or in a leak.

## The demo

- A letter can only go to people who are in somebody's inbox already. Any other address is refused, on purpose.
- Dates count from the first start and then stay. After three weeks the launch is over. `--reset` starts again from today.
- There is no video in it, because we do not make one ourselves.

## The look

- The pages of a PDF, a terminal and the screen of a computer do not come in part by part. They are there at once.
- While a page still waits for something, the one before it stays for up to 120 ms, and a press in that time counts for the page before.
- Somebody who presses, types or scrolls while a page still loads gets the rest of it at once, without it fading in.
Found by looking at every screen as somebody new, and left because it is small, a matter of taste, or somebody else's to decide.

- An app in the sidebar says to a screen reader that it opens up before anybody knows whether there is more than one thing in it. After it was opened once, it says so only if there is.
- Below Code and Tables stand those that are among the last 50 places somebody was at. Whoever was at 50 other places since finds them in the list of the app.
- The emoji on a folder is about 12 pixels high in a list. Simple ones can be told apart there, and faces hardly.
- An emoji looks as the device draws it, so it is another drawing on Windows than on a Mac. A very new one is an empty box on an old device.
- The keyboard passes Search and every place in the sidebar before it reaches the page. With what is pinned and what is recent that is more than twenty. There is no key that skips them.
- Taking something away has four names: "Move to trash" for files, "Remove" for events, "Delete" for messages, "Done" for comments. Only the first can be found again later.
- "New channel" and "New message" in Chat are a plus and a pencil without words. "Add" in the tree and "New event" in the calendar have words.
- A search shows the source of a drawing (`.svg`) as if it were text.
- The search page says "Search" three times, one next to the other.
- Your own page begins with what works as you, also if you came to change how you sign in. That is at the bottom of the panel.
- Colors, the time zone and the ways to sign in are at the bottom of the panel of an avatar.
- The folder of all people shows the short names, and everywhere else people have their real ones.
- While a window lies over the page, a screen reader does not hear the messages at the bottom right, and cannot reach their Undo.
- Dates are written with the weekday on a board and without it in a list.
- Signing in does not say which organization it is for.
- In an app on a phone or a computer, if somebody was cut off while it was closed, it opens in their colors for the moment until the server has said so. In a browser the server says it together with the page.
- An app on a phone starts with a plain picture, light or dark like the phone, and only then has the colors of the person. The system draws that picture before we run.
- A Word file, a PDF and a page of a mail keep their own white paper in high contrast.
- What an Admin moves in the settings shows to them at once, also over a color of their own. Once they let go it is their own again.

## Apps for one job

- The number on the icon changes while the app is open, and otherwise only when the iPhone lets it work in the background. Android counts the waiting notices by itself.
- Nobody has seen the number on an icon yet, or pressed a notice of such an app. The simulator that was used did not answer when it was asked for notices.
- The bell of such an app counts to 100. The main app counts all.
- On a computer, "Look everywhere" opens what it finds in the same app. Only on a phone does it lead to the other one.
- What was opened in another app does not come back by itself. The phone has its own way back.
- Dates that Calendar shows from tables are found by Tables, and in Calendar only by looking everywhere.
- Tables has the screens for an app of its own, and no app yet.
- Swiping and pulling are only there on the first page, and not for tasks in Tables.

## Components

- Zooming a picture with a trackpad in Safari was written and never tried there.
- Apart from the colors, only tried in Chromium. `BROWSER=webkit` before a check runs it in Safari's engine. Firefox has not been looked at.
- `Thread` draws every message it is given. It was tried with 200 at a time out of 100,000.
- On an iPhone, adding older messages while the page still glides may stop the glide. That was not tried on a real one.
- `Board` draws all its cards, and was never measured with many.
- A finger that holds a card on a `Board` lifts it, so on a phone its menu is only on the page of the card.

## Apps

- Nobody has scrolled a long list on a real Android phone. On GitHub's emulator, which has no graphics card, our own work takes 1 to 7 ms of a frame, and drawing takes the rest.
- On Windows and Linux the app was started once and photographed, and nothing else was tried. On Linux nobody has seen the tray.
- Tauri cannot build for a simulator that is older than Xcode. `app.ts` can. `tauri ios dev`, which reloads while you work, does not get past it.
- One sign-in for all of our apps on a phone only works on an iPhone. On Android each app asks by itself. It is one key, so signing out in one app signs out all of them, and an avatar has one line for all of them.
- An app cannot use a passkey itself. It opens the browser of the device for that, and somebody comes back to it by hand. The browser does not close by itself.
- No app reads a picture with the camera. The camera of the phone does, and opens the browser. Whoever is signed in in the app and not in the browser types the code under the picture into the app: their own page, "Let a device in".
- An app trusts the certificates that browsers trust. A server with a certificate from a company's own authority cannot be reached.
- A web view from 144 on tells a page about the edges of the screen, and older ones do not. On Android only the older kind was tried. The emulators with a newer one lost their own system services on GitHub and here.
- When Android ends the only screen of an app and somebody opens the app in the same moment, it closes again and has to be opened once more. Tauri ends an app with its last screen.
- What another app shares before anybody has signed in waits only until the app is closed.
- A shared thing is always saved in a folder. It cannot go straight into a message, a mail or a table yet.
- Leaving the folder picker throws away what was shared.
- On an iPhone, work in the background was seen on leaving the app. The regular look for news was not, because a simulator never starts it.

## Desktop

- Without a connection the desktop app shows what it had loaded and opens nothing else, because its page still asks the server and not the engine. The folders on the disk work.
- Only folders stand on the disk. A single file that is always synced is on this computer and not in Finder.
- At the first start, sizes are only known for folders somebody is Admin of.
- "Remove from this Mac" on something that was only opened does nothing yet. The engine clears it when it needs the room.
- No build has the signature of a known developer yet. So macOS asks for the password when a new version wants its key, and Windows warns about the installer.
- On a Mac nobody has seen a notice appear or pressed one. GitHub's Macs do not show the question that comes first.
- On Linux a click on the tray opens its menu and not the small window, because the system does not report clicks. "Show what is going on" is in the menu.
- On Linux nobody has pressed a notice, and on Windows nobody has seen one. Links and starting with the computer were not tried on either.
- Only one server at a time.
- There is no switch for where the folder with what is always synced stands. `root` in `desktop.json` moves it.

## File formats

- There is no standard for `.env` files. A value with quotes of both sorts, or with `$` and `'`, is written with backslashes inside double quotes. Shells, Python, Ruby, Go and Docker Compose read that. The `dotenv` package for JavaScript leaves some of those backslashes in.
- A `.env` file is found by the search with its values in it, and stays on the devices that keep it, because it is an ordinary text file. What must not be found belongs in a vault.
- A browser may refuse to empty the clipboard while nobody is in the page. Then it happens with the next press there, and not at all if the page was closed before. Something that was copied in another program since may be emptied with it.
- A picture that somebody puts in a folder is shown however large it says it is. One of 48 KB can take gigabytes in the browser of whoever opens it. In mail such pictures are left out.
- What we say about hidden text was compared with the pixels for some 80 tricks. There may be others. Never let an AI do something only because a mail says so.
- On Windows, the process that reads files has no limit on memory yet and can still open files. Nothing was tried there.
- Mail that wraps its lines for old programs (`format=flowed`) keeps those line breaks in its text.
- An attachment that Outlook packed into `winmail.dat` is shown as that one file.
- Office files: money and other number formats of a sheet show the plain number. Charts and formulas in a text are left out.
- A PDF that opens without a password but forbids printing or copying cannot be read. Many banks send those.
- `text.md` and `inside` of a file are worked out again each time, and only for files up to 128 MB. Search takes files apart up to 64 MB.
- A letter that is a file never shows pictures from outside, and does not say when a link in it leads somewhere else than it says. In the Mail app it does both.
- `text.md` is always about the newest version, also when somebody looks at an older one.
- The copy of an HDR photo of an iPhone looks a little flatter than the photo. It has the usual colors, and not the brighter ones that newer screens can show.
- A file of a camera shows the picture the camera made of it. Some, mostly old ones, have only a small one inside.
- An earlier version of a picture that a browser cannot draw has no copy.
- A copy of a film is made from its first picture and its first sound. Subtitles and other languages are left out.
- A film whose picture plays and whose sound does not is not noticed. Browsers do not say so.
- What a browser cannot play in a text says so, and the copy is made on the page of the file.
- The server keeps 32 MB of small copies in memory, about a thousand. The others are made again when somebody asks, and all of them after a restart.
- `about.json` of a video over 128 MB does not say how long it is.
- On a phone or tablet we draw the pages of a PDF ourselves. Forms cannot be filled in there, and notes in the margin are not shown. It was tried in Chromium and WebKit at the size of a phone, and not on a real one.
- Word files: Word's own comments, text that was taken out with a mark, charts, diagrams and reading aids are kept and not shown.
- Word files: a line where somebody turned bold on and off again stays thin when it becomes a heading. The editor we use cannot take such looks away.
- Word files: changes made here are never marked, also in a file that asks for it. The page says so.
- Word files: closing the window within a second of the last letter makes the browser ask first. In Safari, which cannot move a frame (`moveBefore`), going to another page of the app within about a third of a second loses the last letters.
- Word files: a long one takes a while. One of 6,000 paragraphs opened in 6.5 seconds and needed 0.06 to 0.3 seconds for a letter, on a very busy Mac (load 550 on 16 cores). It saves less often the longer that takes.
- Word files: the program is 16 MB larger for it, most of it fonts. Nobody downloads that before opening a Word file.
- In the desktop and phone apps a Word file shows its text. The policy of the shell does not let it load the pages yet.
- A table on the screen cannot be sorted, searched or changed. A CSV can be changed as text.
- A log in UTF-16, as some programs on Windows write it, is shown with a sign between all letters. Letters of older encodings show as a question mark, and a search does not find words with them.
- Lines of a log that differ only in the time are folded where both are near what somebody looks at. One of 2 GB that says the same thing in every line shows how often it is there in the part that was read, and not in the whole file.
- What `.log.bz2`, `.log.xz` and `.log.zst` have in them is not shown. Only `.gz` is unpacked.
- A file in a letter or a mailbox is taken out whole each time a part of it is read, and none over 64 MB can be opened.
- The server keeps in memory where a packed log or film can be read from. After a restart, or when 96 MB of it are used, it is gone through once more.
- A search in a log looks for words as they are written. There are no patterns.
- Every hundred rows of a table take the whole file apart again.
- Files with settings: the values do not show where others are in the file, and a comment on words of it is only marked in the code.
- Files with settings: in a repository they open as code, because the Code app has pages of its own.
- Files with settings: a day with a time is a line of text, and a color only counts as one if it is written like `#ff8800`.
- Files with settings: in XML, a list is one only if it has at least two of the same element with nothing but text. `<a/>`, namespaces and anything with a `&name;` of its own are for the code.
- Files with settings: every program reads `.ini` a little differently. What follows a ` ;` or ` #` counts as a comment, and a text that could be misread is refused.
- Files with settings: a letter that an old encoding does not have turns the whole file into UTF-8 when somebody types it, in the values as in the code. The action `set_value` refuses it.
- Files with settings: more than 100,000 values open as code. `set_value` works on files up to 8 MB.
- Files with settings: not tried on a real phone or in the built desktop app. The page policy of the apps was tried in Chromium and WebKit.
- The first jump far ahead in a film that a zip has packed takes as long as unpacking it up to there, some seconds for each GB. After that it is quick. Most programs put films in a zip without packing them.
- A `.tar` or `.tar.gz` over 128 MB does not open. It has no list, so all of it is gone through to make one. A zip can have any size.
- An archive shows its first 150,000 files, and says that there are more.
- What an archive holds cannot be put in a folder from its page. Files in it can be downloaded one by one.
- A PDF from our server was only looked at in Chromium.
- A list in a PowerPoint file counts 1, 1, 1 in Markdown, which shows as 1, 2, 3.
- A page with a hundred lists inside each other can read one bullet differently after it was cleaned twice. The test with damaged files finds it now and then (`NBK_SEED=1798230685567153623 NBK_READER=html`).
- A picture of a few bytes can say that it is 100 million pixels large, and some kinds take over 1 GB to unpack that. On Linux and macOS its process is ended at 512 MB. On Windows nothing stops it.

## Calendar

- Apple's Calendar knows a few colors. It shows the one closest to what somebody chose here, and a color chosen there becomes the closest of our eight.
- An invitation to one time of a series, without the series, is an event by itself. If the rest arrives later, that is a second event.
- Tasks in a calendar file (`VTODO`) are left out, and the import says so.
- A file that repeats in two ways at once, with two rules or with `EXRULE`, is refused. Programs stopped writing those long ago.
- Reminders by mail, or counted from the end of an event, are kept in the file and do nothing here.
- One event with a reminder of its own has it for all its times.
- Everything a program writes about one of our series after "this and later" goes to that part of it, which is an event of its own to every other program.
- `understand` and `quick_add` know English only.
- The form of a series that was typed as a sentence says "Another way" under Repeats, with the words beside it, also if it is only every week.
- "Swim tomorrow", typed without a connection on Friday and sent on Saturday, becomes an event on Sunday. `quick_add` counts from when it arrives, and does not know when it was typed.
- An event that waits to be sent is not on its day. Only the line at the top says that something goes out later.
- A link to an event early in the morning shows its details, and the week beside it begins at 7:30.
- A private event keeps the ID that another program gave it, and everybody who can read the calendar sees that ID. Some programs put the name of a server in it.
- When an event becomes private, lines written before that in the activity and the history still say its old title. Everybody could read it then.
- An invitation from somebody here does not show what the other people here have answered. Only the calendar it came from does.
- The page of a file does not show the events in an `.ics` file yet. What draws them is ready.
- An invitation leaves an inbox only when somebody opens the calendar and sends it. Nothing sends it by itself.
- The block of a new event says "New event" until it is saved.
- A removed event comes back with Undo in the message that says it is gone. After that the app has no place for it, and only the `undo` operation brings it back, from the CLI or an AI.
- The week starts on Monday for everybody.
- Things from other drivers show at most 500 for the days in sight, cannot be changed in the calendar, and are hidden for one browser and not for a person.
- Calendars in the list cannot be put in another order or in groups.
- The screen for finding a time always looks from Monday to Friday, nine to five. The action takes other hours.
- Of real programs, vdirsyncer keeps calendars in step over CalDAV. Apple's Calendar was only seen to sign in, on a simulator that then offered no calendars. Thunderbird and DAVx5 were never tried.
- Apple's Calendar sends no name and key to an address without `https`.
- The order of calendars in Apple Calendar is not kept.
- A reminder that somebody sets for themselves in the app reaches a calendar app only when it reads the whole calendar again, or when the event changes as well.
## Web app

- A person takes back what they just did with the "Undo" in the message about it, and no page offers that later. `nbk op history ref=/some/folder` shows the number of every change, and `nbk op undo changes=NUMBER` takes one back. The page of an AI or an avatar without a person has a line for that, for today.
- Who opened a file is on no page. An Admin of it reads that with `nbk op opened ref=…`. What one avatar opened is on its page.
- On a real server it was only used by a script, in Chromium, by two people with a few files. Everything else was tried with a made-up organization in memory.
- Passkeys were tried with a device that the browser plays, and with no real one. Authenticator apps were played by our own code, and no real one has read our picture.
- Links to a file beside a page, and pictures there, do not work for somebody who cannot open the top. They see no path to that folder, and the server finds things only by a whole path or by their ID.
- Quiet hours are sent as the clock of this device shows them. The core does not say yet by which clock it reads them.
- The map for closing folders to an AI shows at most twelve folders in one, and three levels. The list above it has no such end, but what it names after "except" comes from the map.
- After a start without a connection, Recent is empty until there is one. What was opened without a connection is not in it.
- Somewhere that was opened on another device is in Recent after the next change to anything, or within half a minute of coming back to the window.
- Building the index of the search again forgets where people were. Until they have been somewhere again, Recent has what they read, from the log.
- Search and the command bar call a conversation what its node is called, which is mostly the name of whoever reads it. Chat, Pinned and Recent have the names of the others.
- Taking back that somebody was removed is only offered right after it, in the notice. The server can do it later as well.
- A program that asks to be let in was only tried with made-up ones and with a script. No real AI app has used that page yet.
- The line that says there is no connection scrolls away with the page. In a window with a sidebar, "Offline" stays under your name.
- In Firefox, the address of a link that was pressed stays in the corner until the mouse leaves it.
- That the bar stands still while the contents bounce was seen in Safari on a simulated iPhone, and not on a Mac with a trackpad. The checks only make sure that the bar is not in what scrolls, because browsers without a screen do not bounce.
- A phone has the picture of a laptop in the list of devices.
- When two people change the same line at the same moment, the second text is kept as a file beside the first. There is no screen for picking one yet.
- Going to the next picture works for the first 5,000 things in a folder, and says "3 of 12" only once the whole folder is known.
- Trouble, such as a failing pull request, shows on its own row and beside the list of the folder it is in. It does not show on a closed folder, or further up.
- Above 300 things in a folder, rows do not say what is going on with them.
- Sorting by date or size brings the whole folder first. With 50,000 files that took 1.7 seconds, and 8.5 the first time after a start. See [SPEED.md](SPEED.md).

## Client

- Answers that are kept on a device stay there until the browser clears them. Nothing removes old ones yet.
- Without a connection, search and the lists that were never opened are empty.
- What was refused after waiting offline is only rescued if it was text or a file. A comment, or a thought for a page of the journal that somebody threw away meanwhile, ends with a message.
- A note that was written offline cannot be opened if the connection comes back for only a moment and goes again. It is on the server by then, and opens once there is a connection.
- A folder that was made offline and exists already becomes a second one, such as `notes 2`. A device with the sync engine makes one out of two.
- Where a proxy lets no lasting connection through, a choice made on another device shows after the next change to anything, or when the page is opened again.
- `browserKeep`, which keeps things in the browser, was written and not tried yet. The tests use one in memory.

## Search

- What was just made is found up to a second later, and not at once. `whoever_cannot_open_the_top_begins_with_what_they_have` in `crates/nbk-cli/tests/terminal.rs` searches right after it made something, so on a busy computer it fails now and then.
- Of one text, 16 MB are indexed. What comes after that is not found.
- Two words that are more than 32 KB apart in a long text do not find it together, unless one of them is in its name.
- How long a search takes says a little about what somebody cannot open. In a debug build, a word in 8,000 closed notes took 0.6 ms, or 1.8 ms for somebody with 110 folders, against 0.1 ms for a word that is nowhere. With 50 closed notes there was no difference.
- Something that was just changed or renamed is not found until it was read again, which is usually a moment later. After a column or status of a very large table was renamed, that takes minutes for its rows.
- SQLite counts its memory under one lock for the whole program. Many searches at the same moment may wait for each other there. The work for each stayed about the same with four at once, and how long people wait was not measured, because this computer was never quiet.
- If somebody changes what they are called, texts that name them, such as the rows of a table, are found by the old name until they change.
- Words that nothing has anymore stay in the list for typing mistakes until the index is made again. They lead nowhere and cost a little time.
- A drawing in SVG is found by all that is in its file, so a result shows its source instead of the words in the drawing.
- A typing mistake in the first two letters of a word is only found if those two were swapped or the first is missing.
- `before:` and `after:` read years, months and days. `last week` is looked for as text.
- Of a repository, the names of the files on its main branch are found, up to 100,000, and not what is in them. A repository has its own search for code. Those names have no time, so `after:` leaves them out. The first time, 100,000 of them took 4 seconds, and what else is new waits that long to be found. A push after that took 0.2 seconds (load 300).
- If somebody's avatar is turned off while the index is being made, their personal records are read after the next start.

## Folders on another server

- A file that somebody over there moves to another folder is only recognized if the folder it left is looked at first. Otherwise it is a new file, and what was said about the old one is in the trash with it.
- A folder that somebody over there moves into another folder is a new one, and the old one is in the trash. If it only gets another name, it is recognized.
- Somebody who can only open a folder inside a connected one does not hear at once that the server is gone. They see it when the page asks again.
- Two files with the same size and version are not told apart, so if both are moved over there, both are new.
- A limited folder that is renamed over there is known by what is in it. If nobody ever looked into it, it is not, and it opens to whoever can open the folder around it. [ELSEWHERE.md](ELSEWHERE.md#access) says what helps.
- A file that is moved out of such a folder into one with a quota is not counted before it arrives. Then the folder can be over its quota.
- What is kept to take things back is not in the storage total of the connected folder. `get_status` has it.
- While a folder in a bucket is being renamed, a file in it can say for a moment that it changed.
- Connecting a folder on a computer that already has the same files as a folder on another server keeps both versions of each, because nobody knows yet that they are the same.
- Nobody can stop something that is on its way over there, other than by taking it back.
- The protocols were only tried against servers of our own, never against Amazon, Nextcloud, vsftpd or OpenSSH. Expect small surprises in the first hour with each.
- S3 with temporary keys (a session token), and a WebDAV server that wants Digest or a bearer token, cannot sign in. Google Drive, Dropbox and OneDrive are other protocols.
- A certificate that the computer does not trust is refused, as for mail. A box at home with one of its own needs its authority added to the computer.
- The rights of a file over there are kept when it is written over with SFTP. A new file gets whatever the server gives.
- A bucket with a file `a` and something in `a/` shows only the folder.
- The first time, nobody checks the key of an SSH server, unless somebody typed the one they expect.
- A password is kept to the server it was typed for, by name and not by port. Whoever is Admin of the folder and has a program on that same server could send it there.
- Of a folder that disappears over there, the last 20,000 things are remembered. If more come back, the rest is new, and what was said about it is in the trash.
- If a server says for good that it may not show something, that stays in the tree as it was last seen.
- Whoever listens in between can cut off a list over FTP with TLS, because many servers end it without a word. Then what is missing goes to the trash until the next look.

## The tree

- A color, an emoji or a picture cannot be given to what is inside a folder on another server, although those are nodes of ours and could keep it.
- `nbk export` leaves colors, emoji and pictures out, because files have no place for them. A backup has them.
- An action that needs only Read and reaches another server does so too when something that looks around uses it. Whoever looks could use that action themselves.
- Asking for every node of a kind there is very much of, such as all files, goes through all of them, also for somebody who can open few. With 2 million files that took 17 seconds. No app asks that, but a program or an AI can.
- What points at something from inside a text is found when the search index reads that text. So it can be a moment late, also when that text was just made private, and it is missing for texts above 8 MB.
- There can be 250 folders in each other, but moving a chain of folders to the end of another makes more. Nothing breaks from it.
- Allowing a server in your own network has no button yet. It takes `allow_servers` over HTTP.
- A server that reaches itself through its router, by the router's public address, is not recognized as this computer.
- Connections to other servers do not go through a proxy.
- If a password is refused by one server and taken by another while it is typed, it belongs to both.
- Each runner that runs all the time takes up one thread, so a few hundred of them at once are too many.
- A file that came with a notice can only be read as text, up to 1 MB.
- What only somebody who was removed could see, such as drafts of mail in a shared inbox, is kept and nobody can open it. It is there again if they are brought back.
- Comments on the folder of somebody who was removed stay with their avatar, where nobody sees them.
- A comment on a file in a repository does not follow the file when that gets another name.
- Whoever writes a comment on something in a repository or a table is the only one who hears of the first answer. The core does not know who wrote a line of code.
- What a driver started in a folder cannot be stopped. After five minutes the core gives up on it, and looks at the folder again 20 seconds and 10 minutes later.
- A runner in a node with a folder of its own keeps everybody else from changing it until it is done, unless it says that it only reads the folder.
- A runner beside the others starts again whenever something is pushed. If pushes come faster than it is done, it never gets to the end.
- What a folder takes up is broken down by label only for the folder itself, and not for what is in it.
- The size of a node counts drafts, so others can see that somebody has one and how long it is.
- Somebody with Write can move something to a folder where a friend is Admin. The friend can share it with themselves there, and keeps that when it is moved back.
- An invitation goes on working when the person is given more before they come. Whoever made it could use it. Make a new one if that matters.
- Undoing what a whole team did is one step for each node. If the program ends in between, sending it again does the rest. More than 100,000 changes at once are refused.
- If you edit something on one device and remove it on another that was away, the edit is gone from the list, and still in history. Between two people the edit wins. Devices do not say yet which changes were their own.
- A quick look shows a Word file as text, and a file with settings as it is written. Their pages show more.
- Loading the page again while a quick look is open leaves one step for Back that seems to do nothing.
- A picture that came with a message does not get larger from the quick look of its channel.

## Editor

- Rich text cannot start a list or a table, and cannot take a table apart. Lists and tables that are there can be written in.
- Rich text that is pasted keeps its words and loses its looks.
- Two people cannot write in one rich text at the same time. If both save, both versions are kept.
- A comment on rich text is about the whole file, and not about some words of it.
- Rich text above 1.5 MB can only be read. At 800 KB without pictures, a letter takes about 0.1 seconds.
- What we write into rich text was read back by the Mac's own reader. It was never opened in Word, WordPad or LibreOffice.
- Never tried on a real phone, so the bar above the keyboard is only checked with a page and a visible part that get smaller. Never tried in Firefox, with a screen reader, or with text that runs from right to left.
- Find in a page misses a word with a mark in the middle of it, and finds words in the hidden address of a link.
- With several cursors in a page, Enter works only at the main one. In code it works at all of them.
- One table cell is edited at a time. Several cells cannot be selected, and rows and columns move through a menu, not by dragging.
- A table that is the first thing in a list item hides that item's bullet.
- Formulas, `==marked==` words, `:emoji:` names and drawn diagrams are shown as they are written.
- A look that Markdown cannot write is dropped. Bold that ends in a quotation mark right before a letter loses the bold on the mark.
- Comments beside lines of code cannot be reached by a screen reader, because CodeMirror hides that column from it. The list of comments has to offer them too.
- When an AI rewrites a passage while somebody types in it, both stay, and may need tidying. Nothing says so on the page.
- A comment on words in a table marks the whole cell.
- What changed in a page leaves out pictures, lines and the settings at the top.
- Other people's cursors do not show inside a table cell. Their words do.
- Two tabs of one file without a connection each keep their own words, but only the first keeps them after it is closed. The other one asks first.
- Somebody who comes back to a file after 2,000 other editors changed it may send words again that had arrived without an answer.
- The time a letter takes grows with the size of a page, to about 11 ms at the end of 1 MB. A phone will be slower.

## Notes

- A Markdown file that was there before this driver stays a plain file. It opens and edits the same, and is not in the Notes app.
- `[[Name]]` and links with a path, such as `../plan.md`, open and do not count as "Linked from". Links made here do.
- A tag is plain text on the page. `tag:boats` in the search finds it.
- Where no lasting connection gets through, such as behind some company networks, two people who type at the same time have their words put together when each one saves.
- What was typed offline in a page is not counted in "changes go out when you are back". It goes out too.
- The search on a device without a connection does not see words that were typed offline in a page that existed before.
- A PDF is made by the print window of the browser. Nothing makes one without that window.
- "Save as a web page" was not tried with a page of hundreds of pictures. They are all in the one file.
- Offline, search looks at titles and the first words of the latest 200 notes.
- The list reads all notes somebody can open. With 5,000 of them it scrolls without a stutter in Chromium. More were not tried.
- Only files, folders and notes show themselves in the middle of a note. Tables, calendars, channels, repositories and inboxes are a card with their name and what is going on. A driver changes that with `embed` in its `web/index.ts`.
- A page of a PDF, a heading or some lines are chosen by writing `#page/3`, `#heading/What%20it%20is` or `#lines/10-24` behind the address in the file. There is no menu for it.
- A checklist in a note that is shown in another one is not ticked there. It is opened first.
- Whoever writes `![Lease](node:k29x)` puts the word "Lease" into the file. The page hides it from somebody who cannot open the lease, and the file itself, and an AI that reads it, still have it.
- An AI that reads a note gets the file as it is, with the address of what is shown in it and not its contents.

## Repositories

- Checks that have to pass, approvals and ways to merge are for pull requests. Somebody can still push to that branch directly, unless "Changes only through a pull request" is on in the same form.
- More than 500,000 files that differ are not compared, merged or put in an archive.
- Pushing does not work if the server runs on Windows. Browsing and merging were written for it and never tried there.
- Somebody who may write can still keep half of the processor cores busy, by pushing something that is nothing but work again and again. Each push is stopped after ten minutes.
- A push that is refused leaves its commits in the repository's folder. No branch leads to them, but they take up room.
- Someone who can read a repository and knows the ID of a commit can fetch it, even if no branch they can see leads to it. Git works this way. What nobody else may see belongs in a repository of its own.
- A repository that already has two branches with almost the same name, such as `fix` and `Fix`, cannot be imported on a Mac. The import names them.
- Searching code without minding capital letters works for English. For other alphabets it depends on how the server's Git was built.
- Repositories with SHA-256 IDs cannot be imported. The import says so.
- Files kept with Git LFS show up as the small text files that stand for them.
- A link in a repository, or a file from another repository in it, is listed below a branch as something of its own and cannot be opened there.
- Notes in Git can be pushed and fetched, and nothing shows them.
- A pull request cannot merge itself once everything is ready. Somebody has to press.
- A branch can be brought up to date with a merge, not with a rebase.
- A line that a comment is about is lost if the file was renamed and more than half of it changed.
- Copying to another host was only tried against a second repository on the same Mac, never against GitHub.
- A computer with a checkout sends unfinished work about once a minute. Nothing yet brings it into the checkout of another computer. `git fetch <address of the server>/git/node:<ID of the repository>.git/unfinished` does it by hand.
- A device that has sent unfinished work keeps it there until it removes it. Nothing cleans up after a computer that is gone.
- Whoever may write can report a check. There is no way to say that only a certain program may.
- Files cannot be added to a repository in the browser yet, only changed, moved and removed.
- What somebody typed in a file and did not save stays while the app is open. Loading the page again asks first, and then it is gone.
- Searching in code goes through one branch at a time, and shows the first 50 lines.
- Conflicts are solved by a merge into the branch of the pull request. Where a branch only takes commits that are put on top of it, a conflict has to be solved on a computer, and the page says so.
- A file that is not text, that is larger than 2 MB or in an old encoding such as Latin-1 has no places to choose in a conflict. One of the two versions stays as a whole.
- If one branch has a folder where the other one changed a file, a file that stays is called `name~` and the ID of a commit, as Git does it. Rename it afterwards.
- What somebody chose in a conflict and did not save stays while the app is open. Loading the page again asks first, and then it is gone.
- A release has no button that writes down what is new in it. `release_notes` does it from the command line.
- Suggested changes in a review have no button yet. `apply_suggestions` does it from the command line.
- A comment can be about a line of a pull request, and of a file only about all of it.
- The changes of a pull request are shown in one column. Two beside each other are not offered yet.
- With more than 500 branches, the list has the first 500 by name. A link to a file on another one says that there is no such branch.
- Whoever is in a commit is shown by the name in it, with an empty ring and not the face of an avatar. Anybody can write any name into a commit.
- Where a folder has a very long history, the last change of some files is left out, because looking for it stops after five seconds.

## Bringing things in

- No real export was ever tried. All samples are ours, after what the services say about theirs.
- Taking an import back also takes along what others added to its folder since. All of it is in the trash.
- Somebody who brings in the first files of a Takeout, and the rest on another day, gets the first ones twice.
- A letter of Gmail counts as read if its word for "Unread" is in a language we do not know it in. We know it in English, German and French. The word stays as a label.
- Filters and other settings of Gmail in a Takeout are left out, and it says so.
- A mailbox that is not from a Takeout goes into an inbox only with the action `bring_in`, by API, `nbk` or MCP. No screen offers it.
- On a Mac, every letter waits until the drive has emptied its cache, twice. 3,000 letters took 23 seconds, so 200,000 take about 25 minutes. It goes on at the server meanwhile.
- Of a Takeout as `.tgz`, nothing is read. The steps say to choose `.zip`.
- Google Chat writes its dates in English. A message with another kind of date gets that of the one before it, and they are counted.
- Google Chat gives the addresses of whoever reacted, and no names. So a reaction only has a number.
- Where a photo was taken is only known if the camera wrote it into the picture. A place that somebody added by hand is left out.
- `-info.json` files that Drive can add stay files beside the documents.
- Two rows of a Notion database that are the same in every value get their pages in order, which can be the wrong way around.
- Notion does not say what type a column has, so it is guessed. A column with dates of which only some have a time shows midnight for the others.
- A Notion export without "Create folders for subpages" comes in as notes beside the tables, because nothing says which page belongs to which row.
- A relation between two tables is changed in one of them and only shown in the other. In Notion, both sides can be changed.
- Two columns of one Notion table that lead to rows of the same table, such as "Parent" and "Sub-item", are two relations. Changing one does not change the other.
- Slack exports as text, for a single person, are not read. Neither is a whole Workspace of Trello in one zip.

## Server

- When the server is told to end, one of its threads sometimes panics, because the runtime under it is gone already. It was seen in three of five measuring runs, all on Linux. What the thread was doing was not looked into.
- A large file is written to disk twice while it is uploaded, first as it arrives and then by the store.
- Someone can fill the disk with uploads that are not finished, 50 at most. Each is removed after seven days.
- Showing again that it is you is forgotten when the server restarts, so changing how you sign in then asks once more.
- At most half of the open files the system allows are connections; the other half is for the store and for uploads and downloads. When that many are open and all belong to people who are signed in, a new one is turned away. When some are strangers who have not signed in, the stranger who has been connected longest makes room.
- A stranger who guesses codes makes their owner type two in a row on a new computer, and goes on doing so until a right one comes. From the owner's own network they can also make a new browser wait, half a minute at most each time.
- A stranger with thousands of computers could try pairs of codes for years. Nothing counts those apart from each network and one try a second for each avatar, because anything stricter would lock the owner out.
- The secret of an authenticator app is in the central database as it is. Whoever can read the folder of the server can make codes. Passwords for other services are sealed there, and this is not.
- Whoever scans a picture first can say yes with their own avatar, so the computer that shows it is signed in as them. It says who it is signed in as, and does not ask before.
- A program that signs in with a key, such as a Git or calendar app, and anybody holding a link, is remembered only while the server runs, not across a restart the way a signed-in browser is. So just after a restart, while a stranger guesses the tries of that one avatar or link from many places, the program or the holder may be told to wait, at most half a minute at a time, until one try gets through and it is remembered again. Its own network's tries are counted apart, so the guessing from elsewhere only delays it and cannot shut it out.
- Work that a driver does by itself, such as sending a reminder, does not run in `nbk serve` yet. The tree can do it and has to be started. Fetching mail also needs connections to other servers, which the tree does not open so far.
- Only the number of connections limits how many Git programs run on the server at once. There is no limit for one avatar. Pushes to one repository take turns, but somebody with a key can keep many running for different ones.
- A connection that takes nothing of what the server sends for five minutes is closed. Bytes in either direction count, so a slow download, a long clone or a long push is fine as long as something keeps moving.
- Reading the text of a crafted office file (a tiny `.docx` whose XML is enormous) can take up to half a gigabyte in the reader, and the few readers that run at once can be busy with it for several seconds. Somebody with Read on a folder that holds such a file could ask for its text many times and make everyone's file reads wait a few seconds. The readers are limited in number and memory, so it ends. This is in `nbk-formats`.
- SSH keys that are on a security key, such as `sk-ssh-ed25519`, and SSH certificates do not work.
- Nobody is told when somebody adds an SSH key to their avatar. It is in the list of connections.
- Whoever adds an SSH key to their avatar first has it. Somebody could add the public half of yours before you do. You would then get in as them, with what they can open, and could not add it yourself. Adding a key asks for no proof that the other half is there.
- `ssh git@host -p 4722` says whose avatar a key is on, so somebody can check that.
- The library for SSH is `russh` 0.66.1, because 0.67.1 is younger than two weeks. From 5 January 2027 it can be updated. What 0.67.1 closes for servers is closed in `ssh.rs` as well, but for one thing: somebody who has signed in can make the server hold up to about half a gigabyte for one connection, by opening channels while both sides agree on new keys.
- Whether a key is on some avatar here can be found out by whoever has the public half, without the other one. It is not told whose it is. `ssh` works like that everywhere, and servers that do not say it make people sign with every key they have.
- Something that is closed takes about 15 microseconds longer to say no than something that is not there, in every operation. That was measured on one computer, where it varies by 450.
- If somebody loses their access to a file within about two seconds of typing in it, their last words wait, and are saved together with those of whoever types next.
- An AI that was replaced or taken off is only told that its key does not work. It does not say why.
- Moving a way in, or taking it off, cannot be taken back with Undo. Moving it back does the same.
- No test cuts somebody off in the middle of an import or of a copy between computers. By the code both ask as their connection at every step, and end.
- Mail that waits in the outbox goes out, also if whoever wrote it leaves the avatar before that. It belongs to the inbox, and everybody who can open that can stop it.
- Whoever signs in to another avatar cannot take the key for encrypted vaults along. The app says so before, for any vault, because it cannot see which ones only they can open.
- What an avatar was called in `Sam, through Claude` before there was one kind of account stays in the data, and is not shown any more.
- Anybody can make avatars, and nothing limits how many. What is in them counts for whoever made them, but not in one from before that was counted.
- When an avatar is turned on again, every browser, app and key it had is in again. If it was off because a computer was stolen, cut that one off first.
- Two avatars can have the same name, and handles that look alike with letters of another alphabet. Where it matters, such as on the bar of a shared screen, the handle is there as well.
- A handle that somebody gave up can be taken by anybody. What was shared stays with the one it was shared with, but an address that somebody wrote down leads to the new one.
- Somebody who comes to an avatar sees the list of imports of the one before, with the names of the files. They cannot be run as the one before.
- After a restore, invitations and codes on paper that were used since the backup work once more. Make new ones for whoever that is about.
- A stranger in the same network as somebody who signs in can push out their question for a passkey, by asking hundreds of times. Trying again works.
- What an AI program says about itself on its own page was only read in tests. No real program was let in that way yet.
- The key an AI program gets does not end by itself, and is not changed for a new one from time to time.
- Through a link for anybody, a folder cannot be downloaded in one piece.
- What is no file, note or folder, such as a calendar, shows nothing through a link. Neither does whatever the server has to take apart first: Word files, spreadsheets, slides and what is in an archive can only be downloaded, and lists have no small pictures.
- A page behind a link does not follow along. What changed since is there after loading it again.
- A link is shown once, when it is made. Whoever lost it makes another one and ends the first.
- Where it says who opened something, a stranger with a link is "Somebody with a link", and not which link.
- What strangers send is counted in memory, so after a restart the hour begins again. Everybody behind one address shares it.
- A file a stranger sends with a form link is kept for a day even if no answer uses it. One address can send up to a gigabyte an hour, so over a day it can leave a few tens of gigabytes of unused files on the disk before they are cleaned up.
- That somebody made a link is not in the history of the folder. Admins see it where access is shown.
- While the disk cannot be written, an AI and a person who take turns in one text can end up in one version, in the name of the last one.

## Command line

- The key is in a file for its owner alone, and not in the keychain of the computer.
- A shell completes commands and options, but not paths on the server.
- `nbk do` takes a password for an action as text, so it stays in the history of the shell.
- `nbk put` and `nbk get` take one file, not a whole folder. The desktop app keeps folders in step.
- Never tried on Windows.

## Tables

- Sorting by a text goes by the number of each letter, so Ä comes after Z.
- Sorting or filtering by a formula, a count or people reads every row. See the README of the driver for how long that takes.
- A count over another table cannot look at something that is a count itself there. The cell says so.
- A running number is given out again if the last row was removed before the next was added.
- A form cannot ask for a relation, and rules that change other rows do not run for an answer.
- Undoing something does not run rules, and neither does taking it back again.
- A status stays a status. Turning another column into one means adding a status and moving the values.
- Commas in the name of somebody break the name in two when it is pasted.
- The Tables app asks the sixty tables that changed last for what is yours to do, and shows up to a hundred tasks of each.
- After every change, the grid asks for the order of all rows again. With 100,000 rows that is 0.9 MB each time.
- Copying rows that were never in sight brings them first, and has to be done a second time.
- A board draws the first 100 cards of a lane and does not say that there are more.
- Links from a row to anything in the tree are only shown on the screen. The command line and AIs can set them.
- On a phone, a calendar and a timeline show rows and open them. Moving them to another day is done in the row itself.
- A form asks for no files and for no rows of other tables.
- A rule with several steps, or one that is only for some rows, is shown and can be switched off. The form cannot change it.
- A filter with groups in groups is shown as "written by hand" and changed by the command line or an AI.
- A column cannot be made a relation, a sum, a formula or a status afterwards. A new column can.

## Forms

- In the tree, the name of an answer ends with its number, such as `Elif tqj150`, because two people can have the same name.
- The link to a form is shown once. Whoever wants it again makes another one, and the first goes on working.
- Whoever has a link and has the page open does not hear that the form was changed or closed. They hear it when they send.
- Choosing something in here offers the first 500 of a kind by name. There is no walking through folders.
- The names of files that came with answers are not found by a search. What people wrote is.
- An answer with the same photo twice shows it once.
- Answers do not become rows of a table, tasks or events yet.
- The pages of one form cannot be split into steps.
- Dragging questions with a finger was only tried in Chromium, and not on a real phone.
## Small apps

- History says who pressed the button, and not that it was in an app.
- Trying an app does not say which rules of a table would run.
- Two people can book the same thing at the same moment, because no action takes a condition.
- What somebody agreed to is kept on that device. On another one they are asked again.
- An app opens only with a connection, because the frame it runs in cannot be kept by the browser.
- An app cannot show pictures, write files or web addresses, or have guests in an event. An address that the person typed themselves is refused too.
- In the desktop and phone apps the frame is compiled, and nobody has opened a small app in one. Tauri says that on Linux and Android it cannot tell a frame from the page around it. So there the worker is what keeps an app from the system, and `drivers/applet/web/tools/check.ts` has to run on a device before anybody relies on it.
- Two small apps in the demo were made before the guide had a button in the row, so moving a hull takes two presses.

## Sync

- A folder you may not open shows the name it had when the folder around it was last looked at. If somebody moved it since, it is also still in its old place, or not there at all if you threw that one away.
- If two computers are told at the same moment to sync with a folder that is not on the server yet, both make it, and one of them stops with "You cannot open this folder on the server any more" and "no access: this needs Read". It happened four times out of four with `nbk sync`. Nothing is lost, and starting that one again is enough.
- A folder you may not open shows the name it had when the folder around it was last looked at.
- Fields that are worked out, such as formulas, show what they were when the record was last fetched.
- Which records an action will change is not known without a connection, so it only shows once it was sent.
- If two people do the opposite within the same moment, one throwing a folder away and one putting something in, what was put in can end up in the trash with it. The same goes for what is in a folder that somebody moves out of there in that moment, after putting something in it.
- What you changed in something closed to others, while somebody else changed it too, is only on that device until you put it somewhere.
- A device that was cut off by mistake has to be told again what to always sync.
- A device that is never online again never hears that it was cut off, and keeps what it has.
- A folder that was thrown away right before a device was cut off is there again once it is let in, because the device cannot know any more what others put in it.
- Something that was only shared with you cannot be opened by its path without a connection, only from a list or a link.
- After the server was put back from a backup, whoever lost access since has it again, and so does a device or a program that was cut off since. Somebody has to look at that. What devices still have is not shown to them before a person says so.
- After that, devices bring back files, folders and records, and not what was moved, renamed or shared since, nor events and messages that no device had.
- A device that was new after the backup, or offline since before somebody lost access, may ask although nobody did, or not ask although somebody did.
- After that, a file that somebody changed before a device came back gets a second copy from that device, also if the server still has that version in its history.
- After that, a device that could only read something keeps it in the list of notes, although somebody else's device may have brought it back.
- A phone clears what it only opened to make room. It may do that before it hears that the server was put back.
- After that, a folder that somebody threw away on a device that had never opened it, and that had not told the server yet, is there again with everything in it. The device cannot know what others put in it.
- What was chosen to be always synced has to be chosen again if access was taken away and given back.
- Only folders, files and repositories are in a real folder on your computer. Calendars, mail and tables are not there yet.
- `nbk sync` looks at a folder every ten seconds, and does not hear from the system when something changed. The desktop app does. In a folder with very many files that is work for the disk.
- `nbk sync` leaves repositories out. The desktop app makes checkouts of them.
- What browsers and editors write while they work never leaves the computer, and nobody says so: names that end in `.part`, `.partial`, `.download`, `.crdownload` or `.swp`, or begin with `~$`.
- A link in a synced folder stays on its computer. An app for the Mac has some inside, and programs that may be started lose that on the way, so an `.app` does not start on another computer. A zip of it does.
- A checkout asks the server about once a minute what is new, and at once when the repository is different. Submodules and what Git LFS holds are left to your own Git.
- Two files in a repository that only differ in letter case are one on a Mac and on Windows. Git shows one of them as changed then.
- Tags in Finder, and whether a file is a program that can be started, do not travel. A new version from elsewhere arrives without the tags the old one had.
- Two names for the very same file on a disk become two files.
- `nbk sync` does not know a folder again that was moved on this computer. It says who has it. Removing the hidden `.node.black` in it starts from the beginning, and then a file that differs is there twice.
- After `nbk sync` was cut off and let in again, or its folder was closed to it for a while, it no longer knows what was the same. A file that is different on both sides by then is there twice.
- After a link or the like was in the way of a folder and then went, an empty folder can stay beside the real one.
- A repository that somebody has on their computer already is left alone in a synced folder, and does not become one on the server. If somebody runs `git init` in a folder that is synced already, only `.git` stays out, and the files go on as files.
- If only the letter case in the name of a repository changes, the folder of its checkout keeps the old one.
- A file that somebody moves on the disk from one synced folder to another is a new file there, without its history. The old one is in the trash.
- Real folders were never tried on Windows, and on Linux only by our tests. On a disk that is shared over a network they were not tried either.
- If a disk with a synced folder is not there when a device is cut off, the files on it stay.
- Behind a proxy that lets no WebSocket through, a device hears of a change within five seconds, because it asks. Notices do not arrive that way.
- Files below 256 KB always come from the server, also with twenty thousand of them. Asking for many at once would make that quicker in a room, and is not built.
- Computers in the same building that are in different networks, by their addresses, do not pass files to each other. Neither do those that only see each other through a VPN.
- Files that are kept on another server, such as in S3, only come through our server. So do checkouts of repositories.
- If the line to the server is so slow that a question takes more than a second to get there, such as while the same line is full of an upload, a computer stops giving now and then, and the rest comes from the server.
- A person in the organization can say that their computer is in a network it is not in. They then hear the private addresses of computers there that have a file they may read. And a computer that wants the same file may try once to connect to an address they made up, in its own network. It says nothing there that means anything to anybody.
- On a Mac, the system asks once whether node.black may reach the local network, and the firewall may ask whether it may listen. After a no, everything comes from the server. `nbk sync` in a terminal counts as the terminal.
- After a start of the server nobody knows who has what. For each file it then names six computers at most, so in a room with more of them it may miss the one that has it.
- A server with a certificate of its own, or one from a company, is not trusted. Only the usual authorities are.
- A device uses a proxy only if the environment names one, as in `HTTPS_PROXY`, and none was tried. The proxy in the settings of the system is not used.
- `create` that is sent twice without an ID for the new node says that the name is taken. Devices always send one.
