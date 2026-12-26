# Automations

"When this happens, do these things." Tidewater has two: letters about booking become bugs, and the launch chat hears every working day what is late.

Status: `apps/web/tools/check-automation-demo.ts` goes through most of these steps in the real app, on a real `nbk demo`, with the same numbers. All of them were done on 26 December on a fresh demo as well, and the pictures were looked at.

Begin with `nbk demo --reset`. Open a private window for each person: Dana, Sam, Mika and Noor.

## One that works already

| Step | Do | Then |
| --- | --- | --- |
| AUTO-1 | As Dana, open `/booking/letters to bugs` | It reads as a sentence: when a message arrives in support, if it is about booking. It is on, and acts for Dana |
| AUTO-2 | Under "Runs", press "Done" | What started it, and what each step did, with links. There is one run. The older letters in that inbox started nothing |
| AUTO-3 | Open `/booking/bugs` | "Two letters for the same boat?" is a new bug, with the letter in it |
| AUTO-4 | Open `/booking/chat` | A message says who wrote to support, with a link to the bug. Beside Dana's name stands "letters to bugs", because Dana did not write it |
| AUTO-5 | In Mail, write to `support@tidewater.example` with the subject `I cannot book for Sunday`. Go back to `/booking/letters to bugs` and wait about half a minute | A second run, a second bug and a second message |
| AUTO-6 | In the menu of the newest run, "Take it all back" | The bug and the message are gone |
| AUTO-7 | "Try it", then "Two letters for the same boat?" | What every step would do, with the real words. Nothing new in the bugs |
| AUTO-19 | Look at the steps again, without opening one | Under each it says what it passes on, such as "Title: subject" and "a link to what was made" |
| AUTO-20 | In `/booking/bugs`, add a row by hand. Go back to the automation | No new run. It waits in support, and only adds rows in the bugs |

## Nobody gets anything through it

Sam runs the folder this is in, and cannot open `legal`.

| Step | Do | Then |
| --- | --- | --- |
| AUTO-8 | As Dana, "Add a step", "Keep the files that came with it". Choose `legal` and add it. Then open the same automation as Sam | It is still on. Sam reads "Keep each of them in a place you cannot open", and not the name of the folder |
| AUTO-9 | In the menu of "Tell the booking chat", "Change". Give the step another name and save | It has the new name and is still on |
| AUTO-10 | "Change" the same step again, write another message and save | "It was changed, and does nothing until somebody turns it on again" |
| AUTO-11 | Press "Turn on" | "It cannot act for you", because Sam cannot open one of its places |
| AUTO-12 | As Dana, wait up to five minutes and open Notices. Then open the automation and press "Turn on" | One notice says why it stopped. After that it is on and acts for Dana again |
| AUTO-21 | As Dana, throw the automation away and take it out of the trash again | "It was changed, and does nothing until somebody turns it on again" |
| AUTO-22 | As Sam, "Change" the message of the last step, save, and write what was there before | It is still off. Dana has to turn it on |
| AUTO-23 | Turn it on as Dana. Write a letter to support with the subject `@everyone about booking` | The message in the chat has these words, and nobody gets a notice that they were called |

## By the clock, and one of your own

| Step | Do | Then |
| --- | --- | --- |
| AUTO-13 | As Mika, open `/launch/what is late` | "When it is 9:00 on a working day" |
| AUTO-14 | In the menu at the top, "Run now". Then open `/launch/chat` | "Late", with how many tasks and which |
| AUTO-15 | In `/launch`, "Add", "Automation", and call it `done is good`. Open it. Press "Say what starts it", choose the tasks, "A row changes", and only if "Done" changes. Save | "When done of a row changes in tasks" |
| AUTO-16 | "Add a step", "Do something somewhere", choose the launch chat, then "Send". Write `Good work: `, press "Put in" and choose "A link to it". Add the step and switch it on | The step is there, it is on, and it acts for Mika |
| AUTO-17 | Mark a task in `/launch/tasks` as done, and look in `/launch/chat` | "Good work", with a link to the task |
| AUTO-24 | Give one of yours a step that writes a letter: "Do something somewhere", an inbox, "Write and send". Run it | The letter is in the outbox and does not go out until somebody presses "Send again" |
| AUTO-18 | As Noor, look for any of these three | Nothing. Noor is from outside and hears nothing of them |

## What to know

- Any change to what an automation does stops it, until somebody turns it on again. Another name for a step does not.
- Undo never turns one on. Taking back that somebody turned it on turns it off.
- It never has more than whoever turned it on, never more than Write, and only the places it names.
- Two that start each other stop after 4 rounds, and more than 500 runs in an hour are left out. Both are told once.

## What does not work yet

See [KNOWN.md](../KNOWN.md#automations).

## Never tested

- A real inbox at a real provider
- A phone. The page was used at the width of one, with made-up things.
