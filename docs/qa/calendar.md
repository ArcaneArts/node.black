# Calendar

All steps were done on 26 December on a fresh demo, with a browser that a script moved, and the pictures were looked at. CAL-8, CAL-9, CAL-14, CAL-25 and CAL-26 were done in Safari's engine as well. A star marks a step that needs something a script on this Mac does not have. It is for a person.

Sign in as Sam unless a step says otherwise, and open **Calendar** at the left. For the steps that add something, go two weeks on with the arrow, where there is room.

## Looking

| Step | Do | Then |
| --- | --- | --- |
| CAL-1 | Open Calendar | This week, with the events of every calendar Sam can open. The list at the right names them. Two are called "calendar", so one says "yours" and the other "company" |
| CAL-2 | In that list, press "machines and glue", and press it again | Its events go, and come back |
| CAL-3 | Press 1, 2, 3, 4, 5 and 6 | A day, three days, a week, a month, an agenda, a year |
| CAL-4 | Go to another week, press 4 and then 3 | The month, and then the week you were in |
| CAL-5 | Press T, then the left and right arrows | Today, the week before, the week after |
| CAL-6 | Scroll the week sideways | It goes on without an end and stops at a whole day. The small month follows |
| CAL-7 | Open "Another time zone" in the menu beside the title, and choose one | Its hours stand beside yours |

## Adding and changing

| Step | Do | Then |
| --- | --- | --- |
| CAL-8 | Drag over an empty hour, type a title without clicking anywhere, press Enter | It is there at once |
| CAL-9 | Drag it to another day. Pull its lower edge down | It moves, and gets longer |
| CAL-10 | Press Undo in the message | The last change is taken back |
| CAL-11 | Press the event, then hold Alt and press the down arrow | It starts a quarter of an hour later. With Shift as well it gets longer |
| CAL-12 | Right-click it | Its menu: Open, Copy link, Show in tree, Remove |
| CAL-13 | Press the event, then Backspace, then Undo in the message | It goes, and comes back |
| CAL-14 | Press Q, type `Swim every Saturday at 7:00 at the jetty`, press Enter | While you type it says what it understood. Swim is there every Saturday, in the morning if your clock has 24 hours |
| CAL-15 | Drag one Swim to another time, and choose "Only this one" | Only that one moves. The next week is as before |
| CAL-16 | Open an event and press Edit | Its form, with repeating, place, notes and a reminder |
| CAL-17 | Close the event. Choose "New calendar" in the menu beside the title, and give it a name | It is in the list, and only you see it |

## Other people

| Step | Do | Then |
| --- | --- | --- |
| CAL-18 | As Jo, open Notices and press "invited you to Spruce arrives". Press Yes | Jo's calendar opens at the event, which says Yes. It is there once |
| CAL-19 | As Lee, open Notices | "Jo said yes to Spruce arrives" |
| CAL-20 | As Lee, open the event | Who comes, who does not, and who has not answered |
| CAL-21 | As Lee, press F | The day of each calendar side by side, with the best times under it |

## Other calendar apps

| Step | Do | Then |
| --- | --- | --- |
| CAL-22 | Choose "Use in another app" in the menu. Give it a name, press every calendar except "dates" to take it out, and press "Go on" | It may ask whether it is still you. Then a server, a user name and a password, each with a button to copy |
| CAL-23 * | In the other app, add an account of the type CalDAV with these three | It shows "dates" and no other calendar |
| CAL-24 * | Add an event there | It is in "dates" here |

On 26 December, CAL-23 and CAL-24 were done with requests in the shape that such an app sends. Before that they were done with vdirsyncer 0.21, a program for the command line. It also kept up when something changed here, there, or on both sides.

**Apple's Calendar** only signs in where the address begins with `https`, and the demo's does not. On an iPhone, the way to CalDAV is Settings, Apps, Calendar, Calendar Accounts, Add Account, "choose from a list", "Add Other Account", "CalDAV Account".

## On a phone

| Step | Do | Then |
| --- | --- | --- |
| CAL-25 | Open Calendar in a narrow window or on a phone | Today as a list, with the week above it |
| CAL-26 | Press the small bar under the week | The whole month |

## Tasks and rows with a date

As Sam, in the week after this one.

| Step | Do | Then |
| --- | --- | --- |
| CAL-27 | Look above the hours | Tasks from the table `launch/tasks`, each on the day it is due. They are drawn lightly, with a circle |
| CAL-28 | Press one, then Open | The task in its table |
| CAL-29 | Change its date there, and go back to the calendar | It is on the new day |
| CAL-30 | In the list of calendars, press "tasks". Load the page again | They are gone, and stay gone in this browser. Pressing it once more brings them back |

## What does not work yet

- Tasks cannot be moved or ticked off in the calendar, only in their table.

- The week starts on Monday for everybody.
- Typing a sentence works in English only.
- Calendars in the list cannot be put in another order.
- Finding a time always looks from Monday to Friday, nine to five.
- A reminder you set for yourself in the app reaches a calendar app only when the event changes as well.
- An invitation to a mail address leaves only when somebody opens the calendar and sends it.

The whole list is under [Calendar in KNOWN.md](../KNOWN.md#calendar).

## What was never tested

- Apple's Calendar beyond signing in. On an iPhone simulator with iOS 26.4 it found the server and signed in over `https`. The simulator then had no switch for calendars, so nothing was fetched. A real iPhone or Mac was never connected.
- Thunderbird and DAVx⁵.
- An invitation by mail to or from another provider, such as Google or Outlook.
- Firefox.
- The app on a real phone.
