# Small apps

All steps without a star were done on 26 December on a fresh demo, with a browser that a script moved, and the pictures were looked at. A star marks a step that needs something a script on this Mac does not have. It is for a person.

Sign in as Sam unless a step says otherwise. Two apps are in the demo. An AI made both, with an MCP connection and a brief of two sentences: `out today.applet` for Sam and `where the hulls are.applet` for Lee. The steps leave out the `.applet`.

## Using one

| Step | Do | Then |
| --- | --- | --- |
| APP-1 | Open `booking`, then `out today` | It does not start yet. It wants two places: it sees and changes events in `test rows`, and sees rows in `hulls` |
| APP-2 | Press "Allow this" | The app, in the look of everything else, with who is out today |
| APP-23 | Look above the app | A line that is not a part of it says who wrote it, and never to type a code for signing in |
| APP-3 | Press "Next" until somebody is on the list | Who rows in which hull, and when. The first day it goes to has two |
| APP-4 | Press "Book". Type a name, leave the time, and choose a hull that is on the list at that time. Press "Book" | The form stays open, and says who has that boat |
| APP-5 | Choose a hull that is free, and press "Book" | The new row is on the list. A line at the bottom says that the app changed something in `test rows`, with "Undo" |
| APP-6 | Press "Undo" | It is gone from the list |
| APP-7 | Book it again, and open the calendar `booking/test rows` on that day | It is there like any other event |
| APP-8 | Go back to the app and reload the page | You are not asked again |
| APP-9 | Make the window as narrow as a phone, and turn your computer to dark | It fits, and nothing scrolls sideways |
| APP-10 | As Lee, open `workshop`, then `where the hulls are`, and allow it. In the menu of a hull choose the next stage | The hull is in the next part, with "Take back" at the top. The table `hulls` says the same |
| APP-11 | In another window, change the state of a hull in the table | The app shows it by itself |

## Having one made

| Step | Do | Then |
| --- | --- | --- |
| APP-12 * | Connect an AI to an avatar of its own, and give that Write in a folder that has a table. Tell it in your own words what app you want for it | It makes a file that ends in `.applet`, tries it by itself and corrects it |
| APP-13 * | Open it, and tell the AI what should be different | The open app changes in front of you. It asks again only if it wants another place |
| APP-14 | Press the button with the angle brackets | How the app is written, with its history at the bottom like any text |
| APP-15 | In a folder press "Add", then "App", and keep `.applet` at the end of the name. Open it | It says what to tell your AI. "Start with an example" makes an app that counts |

## What it must not do

Lee has opened and allowed `out today` for these. Sam changes its code with the button with the angle brackets.

| Step | Do | Then |
| --- | --- | --- |
| APP-16 | As Sam, change a word that the app shows, such as `Nobody is out` | Lee sees the new word, and a line at the top: Sam changed this app, and when |
| APP-17 | As Sam, add `bugs: { at: '/booking/bugs' },` below the first line | Lee's app stops, and Lee is asked again |
| APP-18 | Add `dana: { at: '/avatars/dana' },` as well | It is on the list that Lee sees, gray, with why it cannot be used |
| APP-19 | Add `useEffect(() => { act('rows', 'add', { title: 'x', start: today() }); }, []);` in front of `const midnight`, and open the app | Nothing is added. It says that something can only change right after somebody pressed something |
| APP-20 | Put `fetch('https://example.org');` in that place | The app says on which line it has a mistake, because there is no `fetch` |
| APP-21 | Leave out a bracket | The page says what is wrong and on which line, with a way to the code |
| APP-22 | In the menu at the top choose "Take back what it may use" | It asks again |
| APP-24 | Look at the question itself | Under each place it says where it is, such as "In Tidewater / booking" |
| APP-25 | As Sam, put `useEffect(() => { const t = setInterval(() => act('rows', 'add', { title: 'x', start: today() }).catch(() => {}), 200); return () => clearInterval(t); }, []);` in front of `const midnight`. As Lee, open the app from its folder, and press the line at the top several times | Nothing is added. After a press on something in the app there is something |
| APP-26 | Put `useEffect(() => { for (;;) act('rows', 'add', {}).catch(() => {}); }, []);` in that place, and open the app | It says that it was stopped, or stays empty. The page around it still answers |

## What does not work yet

See [KNOWN.md](../KNOWN.md#small-apps).

## Checked without a person

- `pnpm --dir apps/web check:applet`: Sam writes an app, Dana opens it, and then Sam turns it against Dana. 20 steps on a real server, in Chrome and Safari's engine.
- `pnpm --dir drivers/applet/web check`, and `check:webkit` for Safari's engine: apps that try to get out, workers that were taken over, forged screens and ways from the page. Our builder runs the one in Chrome.

## Never tested

- APP-12 and APP-13 with the program as it is now. They need an AI with a real model.
- An app in the desktop app, on a real phone, or in one of the phone apps.
- Over HTTPS. Browsers have a few more ways to reach a network there. The policy forbids those too, and the test that tries to get out ran without HTTPS.
- An app with thousands of rows.
