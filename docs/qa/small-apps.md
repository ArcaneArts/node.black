# Small apps

On the demo, as Sam, unless a step says otherwise. Two apps are in it. An AI made both with an MCP connection and a brief of two sentences: "which hull is at which stage" for Lee, and "who is out on the water on a day" for Sam.

## Using one

| ID | Do | Then |
| --- | --- | --- |
| `APP-1` | Open `booking`, then `out today` | It does not start yet. It says that it wants two places: it sees and changes events in `test rows`, and sees rows in `hulls` |
| `APP-2` | Press "Allow this" | The app is there, in the look of everything else. It says how many are out today |
| `APP-3` | Press "Next" | The day of the next test rows, with who rows in which hull, and when |
| `APP-4` | Press "Book", fill in a name, a time and a boat, press "Book" | A line at the bottom says that the app changed something in `test rows`, with "Undo". The new row is on the list |
| `APP-5` | Book another one for the same boat at the same time | The form stays open, and says who has that boat |
| `APP-6` | Open the calendar `booking/test rows` on that day | Your booking is in it like any other event, made by Sam |
| `APP-7` | Go back to the app, book one more, and press "Undo" | It is gone from the list |
| `APP-8` | Reload the page | You are not asked again |
| `APP-9` | Open the app on a phone, or in a narrow window, and in dark | It fits, and nothing scrolls sideways |
| `APP-10` | As Lee, open `workshop`, then `where the hulls are`. Allow it. In the menu of hull 9, choose "To Oiled" | The hull is in the next part. The table `hulls` says the same |
| `APP-11` | In another window, change the state of a hull in the table | The app shows it by itself |

## Having one made

| ID | Do | Then |
| --- | --- | --- |
| `APP-12` | Connect an AI to your account, with Write in one folder that has a table. Tell it in your own words what app you want for that table | It makes a file that ends in `.applet`. It tries it by itself and corrects it |
| `APP-13` | Open what it made, and tell it what you would like to be different | The open app changes in front of you, and does not ask again as long as it wants the same places |
| `APP-14` | Press the button with the angle brackets | How the app is written, with its history at the bottom, like any text |
| `APP-15` | In a folder, choose "Add", then "App" | An empty app, which says what to tell your AI. "Start with an example" makes one with a button that counts |

## What it must not do

| ID | Do | Then |
| --- | --- | --- |
| `APP-16` | As Sam, let `out today` be used by Lee (Lee opens and allows it). Then, as Sam, change a word in the code | Lee sees a line at the top: Sam changed this app, and when |
| `APP-17` | As Sam, add a place to the first lines, such as `bugs: { at: '/booking/bugs' }` | Lee is asked again before it goes on, and the app does not run until then |
| `APP-18` | Add `diary: { at: '/users/lee' }` | That place is refused, and says why |
| `APP-19` | Put `useEffect(() => { act('rows', 'add', { title: 'x', start: today() }); }, []);` in the component, and open it | Nothing is added. A line says that something can only change right after you pressed something |
| `APP-20` | Put `fetch('https://example.org');` in the component | The app says that it has a mistake: there is no `fetch` in it |
| `APP-21` | Break the code, such as by leaving out a bracket | The page says what is wrong and on which line, with a way to the code |
| `APP-22` | In the menu of the page, choose "Take back what it may use" | It asks again |

## What does not work yet

See [KNOWN.md](../KNOWN.md#small-apps).

## Never tested

- An app on a real phone.
- Over HTTPS, where browsers have a few more ways to reach a network. The policy forbids those as well, and the test ran without them.
- An app with thousands of rows on a slow computer.
