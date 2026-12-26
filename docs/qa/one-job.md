# An app for one job

Chat, Calendar, Mail, Notes, Code and Vaults as apps of their own on a phone. [The phone apps](phones.md) says how to install them and sign in. Have at least Chat, Calendar and the main app. Dana is on the phone, and Sam is in a browser on the computer.

On 25 December this was done on an iPhone simulator with iOS 27, with Chat and Calendar against a demo: ONE-1, ONE-4 and ONE-5, ONE-7, ONE-9 to the right and ONE-10, ONE-12 to ONE-16, and ONE-20 to ONE-23. The checks in `apps/web/tools/check-alone.ts` do most of the steps in a browser, where a stand-in takes the place of the other apps. Links to a message, an event and a comment started both apps from nothing. ONE-18 and ONE-19 were not seen: the app set the number and asked, and the notice service of the simulator never answered.

On 26 December the steps without a star were done again in a browser window of the size of a phone, on the made-up organization below. A star means that it needs a phone.

Without a phone, `pnpm --dir apps/web dev` and a narrow window at `http://localhost:5182/?only=chat` shows the same pages on a made-up organization. Only what leads to another app is missing there.

## The list is the app

| Step | Do | Then |
| --- | --- | --- |
| ONE-1 | Open each app | No bar at the bottom. Chat shows channels and conversations with what is new first, Calendar today, Mail the inbox, Notes the latest ones, Code the repositories. The bell and your face stand at the top right, with a magnifier in Chat, Calendar and Code |
| ONE-2 | In Chat, press the round button at the bottom right, and "New message" | Whom to write to |
| ONE-3 | Press your face | "Your avatar", "What you hear about" and "Trash". Each opens, and the arrow leads back to the list |
| ONE-4 | Open a channel, and in it a link to another channel. Press the arrow | The list, and not the first channel |
| ONE-5 * | On the list, swipe from the left edge | Nothing. It is the first page |
| ONE-6 * | Hold the icon of Chat and of Calendar on the home screen | "New message" and "New event". Each begins at once, also if the app was closed |

## With a finger

| Step | Do | Then |
| --- | --- | --- |
| ONE-7 | Pull the list of Chat down and let go | An arrow turns, and the list is looked at again |
| ONE-8 | Do the same in Mail | It asks the mail servers for new mail |
| ONE-9 | In Chat, swipe a channel with something new to the right, and another one to the left | The first is read. The second is quiet, and says so, with a way back |
| ONE-10 | In Calendar, swipe the list of the day to the left | The next day |
| ONE-11 | Hold a channel, an event, a repository and a note | The menu of each |

## The bell

| Step | Do | Then |
| --- | --- | --- |
| ONE-12 | As Sam, write `@Dana` in a channel. Open an event that Dana made, and write a comment at the end of its panel | Both are there |
| ONE-13 | Look at Chat, Calendar and the main app on the phone, and open none of the two | The bell of Chat counts the message, the one of Calendar the comment, and the main app has both |
| ONE-14 | In Calendar, search for something, then open the bell and press "Mark all as seen" | The bell of Calendar is empty |
| ONE-15 | Look at Chat and at the main app | The message is still new in both |
| ONE-16 | In Calendar, press the notice about the comment | The event, with the comment at the end of its panel |
| ONE-17 | As Jo, ask for access to a calendar of which Dana is Admin | Only the main app tells it |
| ONE-18 * | Open the bell in Chat and press "Turn on" | The iPhone asks. After that the icon has the number of the bell. It goes when all are seen |
| ONE-19 * | Close Chat, and press one of its notices on the phone | Chat opens at the message. The arrow leads to the list |

## Looking for something

| Step | Do | Then |
| --- | --- | --- |
| ONE-20 | In Calendar, press the magnifier and type a word that is in an event and in a file | Only the event |
| ONE-21 | Press "Look everywhere" | The file and messages as well |
| ONE-22 | Press a message | Chat opens at it |
| ONE-23 | Press the file | The main app opens at it |
| ONE-24 * | Delete the main app, and press the file again | It opens in Calendar. The arrow leads back to the results |
| ONE-25 | In Notes, type in the field above the list | Notes. "Look everywhere" stands below them |

## On a computer

| Step | Do | Then |
| --- | --- | --- |
| ONE-26 | Open one with a window as wide as usual | The sidebar has the app with what is in it, the trash, and at the bottom you and the bell. The number at the bell is the one of this app |
| ONE-27 | Press Command+K and type a word | What belongs to the app. The last line looks everywhere |
| ONE-28 | Do the same with Calendar, Mail and Vaults | Below the app stand its calendars, inboxes or vaults, and the one you are at is marked |

What does not work yet is in [KNOWN.md](../KNOWN.md#apps-for-one-job).
