# Automations

When this happens, do these things. [docs/DRIVERS.md](../../docs/DRIVERS.md) says what a driver is, and [docs/DESIGN.md](../../docs/DESIGN.md#nodes-that-act-for-somebody) for whom an automation acts. The core decides that, and nothing in here can change it.

| Record | Is |
| --- | --- |
| `start` | What starts it, one of these |
| `step` | One step, with its place and the step it is in |
| `title` | What people call a step. Apart from the step, so that better words for it do not stop the automation. |
| `run` | One run: what started it, what each step did, what went wrong |
| `press` | Somebody wants it to run, to run again, or to stop. A runner takes it from there. |
| `switch` | When it was turned on or off, and by whom. Only to show. |

## Writing one

`save` takes all of it as one piece. The driver keeps it as records, so history says which step changed.

```json
{
  "start": { "when": "happens", "at": "/support", "what": "added", "record": "message",
             "only": [{ "what": "{start.attached}", "is": "filled" }] },
  "steps": [
    { "id": "row", "does": "call", "at": "/booking/bugs", "action": "add",
      "input": { "title": "{start.subject}", "text": "From {start.from}: {start|link}" } },
    { "does": "for_each", "over": "{start.attached}", "steps": [
      { "does": "create", "at": "/inbox", "name": "{each.name}", "file": "{each}" }
    ] },
    { "does": "call", "at": "/team", "action": "send", "input": { "text": "New bug: {row|link}" } }
  ],
  "on": true
}
```

To turn it on, with `"on": true` or with `turn_on`, the call needs a `base`: the revision of what one has seen. For one that was just made that is 0. If somebody changed what it does since then, the answer is a conflict.

| Starts | With |
| --- | --- |
| `happens` | `at`, and `what`: `made`, `wrote`, `moved`, `shared`, `trashed`, `restored` for a node, `added`, `changed`, `removed` for a record in it. `kind`, `record`, `field` and `to` narrow it. |
| `time` | `first`, and `every`: `{ "n": 2, "unit": "weeks", "days": ["mon"] }`. Goes by `zone`. |
| `hand` | Only when somebody presses Run now |

| A step | Does |
| --- | --- |
| `call` | Any action of any node, by its manifest |
| `create`, `write`, `move`, `trash`, `restore`, `link`, `comment` | What the core does with every node |
| `find` | Gets up to 100 records for the steps after it |
| `tell` | A notice to a user, `everyone` or `admins`, if they can open the automation |
| `wait` | `n` and `unit`, or `until` a value |
| `only_if` | Goes on only if its conditions hold. In a `for_each`, goes on with the next one. |
| `for_each` | The same steps for each of up to 200 things |

A job on a computer (BLA-21) will be started with `call`, like any other action, and that needs nothing here. What is missing is a step after it that waits until the job is over and has what came of it. It belongs in `Does` in `src/plan.rs`, beside `Until`: a run that waits is woken by the clock today, and there it would be woken by `hear`, when the record of that job changes.

**Values.** `{start.subject}` is a field of what started it, `{row.ref}` what a step made, `{each}` one of several. Alone in a text it stays what it is, a number or a list. After a bar: `date` (`2026-12-24`, to compare it), `day`, `time`, `moment`, `short`, `line`, `count`, `first`, `last`, `link`. What was put in is not looked at again, so a mail cannot bring a value of its own, and no file either: `{ "file": … }` counts only where the step says it. In what people read, nothing that was put in calls or mentions anybody.

**Messages** count from when they were sent. An inbox that is connected brings years of letters along, and those start nothing.

**`{start.attached}`** are the files that came with it, whatever its driver calls them.

## How a run survives

A run that goes on after a pause or a restart begins at its first step again. What was done is not done twice: each thing it does has an ID made from the run and the step, and the core answers the second time with the first answer. So the values of earlier steps are there again, and none of them has to be written down.

A run belongs to one version. If the automation was changed meanwhile, it stops and says so.

## What a run tells

Everybody who can open the automation can read its runs, and not everybody of them can open the places it works in. So a run has refs, numbers of changes, and which kind of mistake it was, and not how many things there were. The words of a mistake can have something from the other place in them, and go in a notice to whoever turned it on.

## Where it starts

It hears of every place it was given, because the core does not know which of them it waits at. `Happening::places` says where something was, and only what is at the place in `start` begins a run. So a row that somebody adds by hand, where a step adds rows, begins nothing.

## When it stops by itself

- After 4 rounds with others that start each other
- After 500 runs in an hour. The rest is left out, and it says so once.
- When it was changed, or whoever turned it on has no access any more. They and the Admins get one notice that says why. A run that is in the middle of something ends as well.
- When it was in the trash. Somebody has to turn it on again.
