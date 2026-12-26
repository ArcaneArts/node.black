# Computers

[COMPUTERS.md](../COMPUTERS.md) says how it works. The steps are for a terminal on the computer that runs the server, signed in with `nbk login` as somebody who may write in `/`. `ADDRESS` is the address of the server.

## Joining

| Step | Do | Then |
| --- | --- | --- |
| COMP-1 | `nbk op create in=/ name=workshop kind=computer`, then `nbk op join_code ref=/workshop` | A code such as `7K3Q-M2ZD-81VX-R9TA-CW5E`, and until when it works |
| COMP-2 | `nbk worker --folder /tmp/w1 join ADDRESS CODE` | It says what it is called now, the short form of both keys, and where its settings are. Then "Connected to …" |
| COMP-3 | In another terminal, `nbk op programs` | `here` is true, and since when |
| COMP-4 | `nbk worker --folder /tmp/w2 join ADDRESS CODE`, with the same code | "this code does not work. It may be too old, or somebody used it already" |
| COMP-5 | End the worker with Ctrl+C, then `nbk op programs` | `here` is false at once, and `joined` is still true |
| COMP-6 | `nbk worker --folder /tmp/w1 run` | It is back, without a code |

## What it allows

| Step | Do | Then |
| --- | --- | --- |
| COMP-7 | `nbk worker --folder /tmp/w1 show` | Everything is for you, and jobs are for everybody with Write |
| COMP-8 | While it runs, set `on = false` below `[terminal]` in `/tmp/w1/settings.toml` | Within a second it says that the settings are different, and `nbk op get_record ref=/workshop#about/it` does not list `terminal` any more |
| COMP-9 | Write `on = flase` in there | It says where the mistake is, and that nobody gets anything until it is gone |

## Taking it away

| Step | Do | Then |
| --- | --- | --- |
| COMP-10 | `nbk op cut_off ref=/workshop` | The worker says that nobody knows it any more. Starting it again changes nothing |
| COMP-11 | A new code, and join again with `--folder /tmp/w1` | It is back, with the settings it had |

## Jobs

| Step | Do | Then |
| --- | --- | --- |
| COMP-12 | On the page of the computer, `Run something`: `for i in 1 2 3 4 5; do echo $i; sleep 1; done`, on the computer itself | The page of the job opens, a number appears each second, and then "Done, 5 s" |
| COMP-13 | The same with the image `alpine:3` and `uname -a` | "Linux", also on a Mac. The first time, it fetches the image and shows that |
| COMP-14 | `sleep 600`, then `Stop` | "Stopped", and who did it. `ps` on the computer does not show it any more |
| COMP-15 | `nbk job run /workshop --tries 3 --wait 2 --run 'echo try; exit 3'` | It says each try and that it waits in between. `echo $?` is 3, and the page shows three tries |
| COMP-16 | `TOKEN=sesame-open nbk job run /workshop --secret TOKEN --run 'echo $TOKEN'` | `***` |
| COMP-17 | Start `sleep 600` with two tries, and kill the worker with `kill -9`. Start it again with `run` | The `sleep` ends within seconds of the kill. The page says that the first try ended with the program on the computer, and there is a second |
| COMP-18 | The same, but pull the network of the computer for half a minute | The job goes on as if nothing had happened, with every line |
| COMP-19 | `nbk job run / --tag gpu --run 'echo x' --detach` | In the Computers app, below Jobs, it waits and says that no computer has these tags. Give the computer the tag, and it runs |
| COMP-20 | Share a folder with somebody who has only Read, and start a job in it | They read along, and `Stop` says "Needs Write" |

## Terminal

| Step | Do | Then |
| --- | --- | --- |
| COMP-21 | On the page of the computer, `Terminal`. Type `vim`, `htop` or `less /etc/services` | It fills the window, also after making the window smaller. The mouse and the arrows work |
| COMP-22 | `for i in $(seq 100); do echo $i; sleep 1; done`, then switch the network off for 20 seconds | It says that the connection is gone. After that every number is there, once |
| COMP-23 | On a phone, open the same page while it counts | It goes on there. The computer says "It is open on another device now", and `Go on here` takes it back |
| COMP-24 | On the phone: tap, type `cat`, Enter, then `ctrl` and `c` | `cat` ends. The last line stays above the keyboard, and the keys above that |
| COMP-25 | On the phone: drag up and down, pinch, hold a finger on the text | It scrolls, the letters change their size and keep it, and the text opens for choosing some of it |
| COMP-26 | Lock the phone for ten minutes with `sleep 300; echo done` running, and come back | "done" is there |
| COMP-27 | `nbk shell /workshop`, then `sleep 1000 &`, then a new line, `~` and `.` | It says how to go back, and `nbk shell /workshop --again ID` does |
| COMP-28 | `echo hello \| nbk shell /workshop 'tr a-z A-Z; exit 3'; echo $?` | `HELLO` and `3` |
| COMP-29 | With an SSH server on the computer: `scp -o ProxyCommand='nbk shell --ssh /workshop' notes.txt you@workshop:` | The file is there |
| COMP-30 | Let somebody with Write have a terminal (`to` in the settings), and let them start `sleep 600 &`. Take their access away | Their terminal closes within a second or two and says "access was taken away". The `sleep` is gone |
| COMP-31 | As the same person, before that: `cat` the file `key` in the folder of the worker | "Operation not permitted" |

## Never tested

- Windows, and a computer that sleeps for a night.
- A server behind a proxy of a hosting company.

## Workflows

In the app, signed in as somebody with Admin, with a computer that is connected. `PROJECT` is a repository of yours with a file in `.github/workflows`, such as this one. The steps with a container need Docker.

| Step | Do | Then |
| --- | --- | --- |
| RUN-1 | Add a repository, push `PROJECT` to it, and open Runs | "Workflows do not run here", with a list of them. One that cannot run says so in red. Press it, and it says why, with the line |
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
| RUN-12 | A job with `container: { image: alpine, options: --privileged }` | The run fails at once and says that it could reach the computer with it. Nothing was started |
| RUN-13 | `runs-on: self-hosted`, pushed by somebody who is not in `commands` of the computer | "Waits for a computer". The page of the job says why |
| RUN-14 | End the worker in the middle of a job in a container, then `docker ps -a`, `docker volume ls` and `docker network ls` | Nothing with `nbk-` in its name is left after twenty seconds |
| RUN-15 | `on: workflow_dispatch` with inputs, then "Run one" | It asks for them, and the steps get them |
| RUN-16 | Open a run on a phone | Everything can be read, and nothing has to be moved sideways |
| RUN-17 | As somebody with Read, open Runs | They see all of it. "Run again" says that it needs Write |

What only you can try, a repository at GitHub, is in [NEEDS-YOU.md](../NEEDS-YOU.md#a-repository-at-github-that-uses-your-computer).
