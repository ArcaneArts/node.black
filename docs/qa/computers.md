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

## Never tested

- Windows, and a computer that sleeps for a night.
- A server behind a proxy of a hosting company.
