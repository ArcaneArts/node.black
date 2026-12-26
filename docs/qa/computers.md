# Computers

[COMPUTERS.md](../COMPUTERS.md) says how it works. The steps are for a terminal on the computer that runs the server, signed in as somebody who may write in `/`. On the demo that is `nbk login http://localhost:4748` as Sam. `ADDRESS` is the address of the server, such as `http://localhost:4748`. The computer is called `tower` here, because the demo has a folder `workshop`.

**The worker gives Sam a terminal, your files and your screen on this computer.** Everybody who can open a link of the demo can be Sam. Say `nbk demo` without `--lan`, and end the worker afterwards.

A script or whoever wrote this did everything without a star on 26 December: the terminal, files and jobs on a Mac, and the screen on a Linux desktop in a container. **With a star, you are the first to do it.**

## Joining

| Step | Do | Then |
| --- | --- | --- |
| COMP-1 | `nbk op create in=/ name=tower kind=computer`, then `nbk op join_code ref=/tower` | A code such as `7K3Q-M2ZD-81VX-R9TA-CW5E`, and until when it works |
| COMP-2 | `nbk worker --folder /tmp/w1 join ADDRESS CODE` | It says what it is called now, the short form of both keys, and where its settings are. Then "Connected to …" |
| COMP-3 | In another terminal, `nbk op programs` | `here` is true, and since when |
| COMP-4 | `nbk worker --folder /tmp/w2 join ADDRESS CODE`, with the same code | "this code does not work. It may be too old, or somebody used it already" |
| COMP-5 | End the worker with Ctrl+C, then `nbk op programs` | `here` is false at once, and `joined` is still true |
| COMP-6 | `nbk worker --folder /tmp/w1 run` | It is back, without a code |

## What it allows

| Step | Do | Then |
| --- | --- | --- |
| COMP-7 | `nbk worker --folder /tmp/w1 show` | Everything is for you, and jobs are for everybody with Write |
| COMP-8 | While it runs, set `on = false` below `[terminal]` in `/tmp/w1/settings.toml` | Within a second it says that the settings are different, and `nbk op query ref=/tower query='{"kind":"about"}'` does not list `terminal` any more |
| COMP-9 | Write `on = flase` in there | It says where the mistake is, and that nobody gets anything until it is gone |

## Taking it away

| Step | Do | Then |
| --- | --- | --- |
| COMP-10 | `nbk op cut_off ref=/tower` | The worker says that nobody knows it any more. End it with Ctrl+C and start it with `run`: it says the same, and ends |
| COMP-11 | With no worker running: a new code, and join again with `--folder /tmp/w1` | It is back, with the settings it had |

## Jobs

| Step | Do | Then |
| --- | --- | --- |
| COMP-12 | On the page of the computer, `Run something`: `for i in 1 2 3 4 5; do echo $i; sleep 1; done`, on the computer itself | The page of the job opens, a number appears each second, and then "Done, 5 s" |
| COMP-13 | The same with the image `alpine:3` and `uname -a` | "Linux", also on a Mac. The first time, it fetches the image and shows that |
| COMP-14 | `sleep 600`, then `Stop` | "Stopped", and who did it. `ps` on the computer does not show it any more |
| COMP-15 | `nbk job run /tower --tries 3 --wait 2 --run 'echo try; exit 3'` | It says each try and that it waits in between. `echo $?` is 3, and the page shows three tries |
| COMP-16 | `TOKEN=sesame-open nbk job run /tower --secret TOKEN --run 'echo $TOKEN'` | `***` |
| COMP-17 | Start `sleep 600` with two tries, and kill the worker with `kill -9`. Start it again with `run` | The `sleep` ends within seconds of the kill. The page says that the first try ended with the program on the computer, and there is a second |
| COMP-18 | The same, but pull the network of the computer for half a minute | The job goes on as if nothing had happened, with every line |
| COMP-19 | `nbk job run / --tag gpu --run 'echo x' --detach` | In the Computers app, below Jobs, it waits and says that no computer has these tags. Give the computer the tag, and it runs |
| COMP-20 | `nbk job run /booking --run 'sleep 60' --detach`, and open it as Jo, who can only read there: Computers, Jobs | Jo reads along. `Stop` is gray, and says "Needs Write" when you point at it |

## Terminal

| Step | Do | Then |
| --- | --- | --- |
| COMP-21 | On the page of the computer, `Terminal`. Type `vim`, `htop` or `less /etc/services` | It fills the window, also after making the window smaller. The mouse and the arrows work |
| COMP-22 | `for i in $(seq 100); do echo $i; sleep 1; done`, then switch the network off for 20 seconds | It says that the connection is gone. After that every number is there, once |
| COMP-23 | On a phone, open the same page while it counts | It goes on there. The computer says "It is open on another device now", and `Go on here` takes it back |
| COMP-24 | On the phone: tap, type `cat`, Enter, then `ctrl` and `c` | `cat` ends. The last line stays above the keyboard, and the keys above that |
| COMP-25 | On the phone: drag up and down, pinch, hold a finger on the text | It scrolls, the letters change their size and keep it, and the text opens for choosing some of it |
| COMP-26 * | Lock the phone for ten minutes with `sleep 300; echo done` running, and come back | "done" is there |
| COMP-27 | `nbk shell /tower`, then `sleep 1000 &`, then a new line, `~` and `.` | It says how to go back, and `nbk shell /tower --again ID` does |
| COMP-28 | `echo hello \| nbk shell /tower 'tr a-z A-Z; exit 3'; echo $?` | `HELLO` and `3` |
| COMP-29 | With an SSH server on the computer, and `ssh = 22` below `[terminal]` in its settings: `scp -o ProxyCommand='nbk shell --ssh /tower' notes.txt you@tower:` | The file is there |
| COMP-30 | Let Mika have a terminal (`to = ["sam", "mika"]` below `[terminal]`), and as Mika start `sleep 600 &`. As Dana, press Share at the computer, limit it, and take Mika out | Within a second or two Mika's page says "You cannot open tower", and the `sleep` is gone. Somebody who can still read it sees the terminal close, with "access was taken away" |
| COMP-31 | As Mika, before that: `cat` the file `key` in the folder of the worker | "Operation not permitted" |

## Files

| Step | Do | Then |
| --- | --- | --- |
| COMP-32 | On the page of the computer, `Files`, and into a folder | It looks like any folder. Pictures, text, code, PDF, films and sound open |
| COMP-33 | Drop a few files on it, one of them over 1 GB. Pull the network of the computer for 20 seconds in the middle | It stops and goes on. The file is there once, whole, and not before |
| COMP-34 | Rename something, move it, and move it to the trash | It is in the trash of that computer, where its own system can put it back |
| COMP-35 | `Copy to` on a folder with a few hundred files, into the tree. Go somewhere else in the app, without loading the page again | It goes on, about ten small files in a second, and says at the end how many it was, and which ones could not be copied |
| COMP-36 | `Copy to` on a folder in the tree, onto the computer | The same |
| COMP-37 | In a folder that is given: `ln -s /etc out`, and open `out` in the app | It is there, dimmed, and cannot be opened |
| COMP-38 | Give the folder that has `w1` in it: `folders = ["/tmp"]`. Then `nbk ls /tower/tmp` | It is not in the list, and neither is the one with `-jobs` at its end |
| COMP-39 | Set `folders = [{ path = "~/Pictures", change = false }]` | Within a second only that folder is there, and nothing in it can be changed |
| COMP-40 * | On a Mac, open `~/Documents` or `~/Desktop` for the first time | If macOS does not allow it, it says where its owner does that |

## Screen

Use a computer that is yours, and sit where you can see both. On a Mac, begin with COMP-42.

| Step | Do | Then |
| --- | --- | --- |
| COMP-41 | On the page of the computer, `Screen` | Its screen is there, sharp. On that computer, a red bar at the top says "Sam controls this screen", with your handle behind your name if that is another one |
| COMP-42 * | On a Mac, the first time | It says what macOS does not allow yet, and where to change that. After that, open the page again, and it works |
| COMP-43 | Type a few lines with capitals, `@`, `[`, `~` and umlauts, also with another keyboard layout there | Every sign is the one you typed |
| COMP-44 * | Scroll a long page, drag a window, play a film | The first two are smooth and sharp. The film is rough, and sharp within a second after `Pause` |
| COMP-45 | Copy a text there and paste it here, then the other way round with the keys that this device pastes with | It goes over. What was copied there before you came does not |
| COMP-46 * | With two screens, pick the other one | It is there, and the mouse is in the right place on it |
| COMP-47 * | Fill the screen there with a film or a game | The bar is still above it |
| COMP-48 | Press `End it` over there | It ends here at once and says who ended it. `Try again` works after a minute |
| COMP-49 | Open it on a second device as well | There are two bars, one below the other, and both can be read |
| COMP-50 | On a phone: pinch, drag, tap a small button, hold and move a window, two fingers to scroll, and the keyboard | The pointer goes where you want it. The keys above the keyboard work |
| COMP-51 | Hold Shift, and pull the network of this device | Within about a minute the Shift key is up over there |
| COMP-52 | Set `control = false` | You still see it, and nothing you do changes anything |
| COMP-53 | As Dana, give an AI Write on the computer, and put the name of its avatar in `to` below `[desktop]`. Ask it to open a program there and tell you what it sees | It looks, clicks and types. The bar has its name |
| COMP-54 * | Let a Mac's display fall asleep, and open `Screen` | It wakes up, and you see it |

## Trying to get out

| Step | Do | Then |
| --- | --- | --- |
| COMP-55 | Let somebody run commands. Start `nbk job run /tower --run 'cd ..; rm -f printed; ln -s /tmp/w1/key printed; echo tried'` | The job fails, because what it printed is not there any more, or it shows `tried`. No part of the key is anywhere, and the key on the computer is unchanged |
| COMP-56 | `nbk job run /tower --image alpine:3 --into /avatars/sam --keep dir --keep dir/x --run 'ln -s /tmp dir'` | "dir was not there at the end". What is in `/tmp` is unchanged, and nothing of it came back |
| COMP-57 | Open two terminals. In one, open the three dots and choose "End this terminal" | That terminal ends. The other goes on, and anything you left running with `nohup` elsewhere goes on |
| COMP-58 | `chmod 666 /tmp/w1/settings.toml`, then `nbk worker --folder /tmp/w1 run` | It says at its start that the settings can be changed by others, and goes on running |
| COMP-59 | Start `sleep 600` with `--tries 2`. Find the worker and its child, and `kill -9` both. Start the worker again with `run` | The `sleep` is gone within seconds of the start, and the page shows a second try, not two that run at once |

## Never tested

- Windows, and a computer that sleeps for a night.
- The screen of a real Mac. All of that part was done on Linux.
- Two screens at once, other than made-up ones.
- A server behind a proxy of a hosting company.

## Workflows

In the app, signed in as somebody with Admin, with a computer that is connected. On the demo that is Sam in `booking`. `PROJECT` is a repository of yours with a file in `.github/workflows`, such as this one. The steps with a container need Docker.

What a push starts may use what the key it came with may use. **Make the key for everything** ("A key for a script", press Tidewater), or the jobs wait and say that the key cannot reach a computer.

| Step | Do | Then |
| --- | --- | --- |
| RUN-1 | Add a repository, press "Show the address", push `PROJECT` to it, and open Runs | "Workflows do not run here", with a list of them. One that cannot run says so in red. Press it, and it says why, with the line |
| RUN-2 | "Turn on", allow steps from GitHub, Save | "Nothing ran yet". What was pushed before starts nothing |
| RUN-3 | Push a small change | Within a second or two there is a run for each workflow that waits for a push |
| RUN-4 | Open one while it goes on | Its jobs. The step that runs is open, and what it prints comes as it is printed. "Waits for a computer" stands behind jobs that none has taken yet |
| RUN-5 | Make a test fail, and push that | The run is red, you have a notice, and the step that failed is open. For one that works there is no notice |
| RUN-6 | "Run what failed again" | Only that and what needs it runs. The others stay as they were |
| RUN-7 | Set up, Secrets, Add: `NPM_TOKEN`, any value, no branches. In a workflow, `run: echo "${{ secrets.NPM_TOKEN }}"`. Push it to the main branch and to another one | On main it prints `***`. On the other it prints nothing, and below "Good to know" the run says that the secret was empty |
| RUN-8 | Protect the main branch, with the name of a job below "Checks that have to pass". Open a pull request | It cannot be merged before that job has passed. The check leads to the run |
| RUN-9 | In a pull request, change the workflow itself | On the run, "This pull request changes the workflow" |
| RUN-10 | A step with `echo "::error file=README.md,line=1::Too short"`, in a pull request that changes that file | The words stand with the file, below Changes, and lead to the line |
| RUN-11 | A pull request with the title `$(touch /tmp/owned)`, and a step `run: echo "${{ github.event.pull_request.title }}"` | It prints the title. There is no `/tmp/owned` |
| RUN-12 | A job with `container: { image: alpine, options: --privileged }` | The list of workflows says "Cannot run", and why: it could reach the computer with it. A push makes a run that failed at once, and nothing was started |
| RUN-13 | `runs-on: self-hosted`, pushed by Mika, who is not in `commands` of the computer | It waits: "No computer that fits takes a job like this." |
| RUN-14 | End the worker in the middle of a job in a container, then `docker ps -a`, `docker volume ls` and `docker network ls` | Nothing with `nbk-` in its name is left after twenty seconds |
| RUN-15 | `on: workflow_dispatch` with inputs, then "Run one" | It asks for them, and the steps get them |
| RUN-16 | Open a run on a phone | Everything can be read, and nothing has to be moved sideways |
| RUN-17 | As somebody with Read, open Runs | They see all of it. "Run again" says that it needs Write |
| RUN-18 | `on: workflow_dispatch` with an input `to` that is a text, and `run: echo "${{ inputs.to }}"`. Run it with `$(touch /tmp/owned)` | It prints that. There is no `/tmp/owned` |
| RUN-19 | The same with `run: bash -c "echo ${{ inputs.to }}"` | The step stops, and says that this would be code for another program |
| RUN-20 | A job in `alpine:3` with `options: --env HOME` | The run fails at once and says that `--env` needs a value |
| RUN-21 | An action in the repository with `runs: { using: docker, image: ../../../../etc/passwd }`, and a job that checks out and uses it, in a container that has Git, such as `node:24` | The step fails, and says that this is no file next to it. No line of that file is shown |
| RUN-22 | Two jobs of one workflow with `name: test`, one that fails and one that passes, and `test` as a check that has to pass | The pull request cannot be merged |
| RUN-23 | Call yourself something else than your handle, and open the screen of a computer | The bar there has your handle behind your name |

What only you can try, a repository at GitHub, is in [NEEDS-YOU.md](../NEEDS-YOU.md#a-repository-at-github-that-uses-your-computer).
