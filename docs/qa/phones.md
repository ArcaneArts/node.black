# The phone apps

Only the start was done step by step so far, on 25 December, for all six apps on an iPhone simulator, with a server on another address of the same network. What is in each app is in the other parts of this guide. Nobody wrote steps for Android.

| Step | Do | Then |
| --- | --- | --- |
| PHONE-1 | On the computer: `nbk demo --lan` | It lists every address at which a phone finds it, the best one first. Everybody else in that network can reach it as well, so not in a café |
| PHONE-2 | On a simulator or an emulator: `node apps/shell/install.ts iphone`, or `android`, on the computer. It builds all of them and puts them there, and with names behind it only those, as in `iphone chat mail`. On a real phone, install the main app, Calendar, Chat, Code, Mail or Notes, and open it | "Where is your node.black?" |
| PHONE-3 | Type the first of those addresses, without `http://` if you like, and press Continue. A real iPhone asks about devices in your network: Allow | It says that nothing protects this connection. The button is "Go on without protection" now |
| PHONE-4 | Look at the computer | "A device at … got through", with the address of the phone |
| PHONE-5 | Press "Go on without protection", and type the code of Dana, which is the end of the first link in the terminal | The main app shows the tree. Each other app opens on its own first page: the week, the channels, the repositories, the inbox, the notes |
| PHONE-6 | On an iPhone, open a second app | "Dana is signed in at … in another app." "Go on as Dana" is all it takes |
| PHONE-10 | On your own page in the app, switch on "High contrast" with the phone in dark mode. Close the app and open it again | Black up to the edges, also around the clock. After the first picture, the app opens black and never gray |
| PHONE-7 | In a browser, on the page of Dana, cut off the line of the phone, and open both apps again | Both ask for a sign-in |
| PHONE-8 | On a phone without our apps, point the camera at the picture in the terminal of the computer | Safari opens the demo, and you are Dana |
| PHONE-9 | In the app, sign out and choose "Use the browser or a phone", then "Open the browser" | The browser of the phone opens. If somebody is signed in there, it asks "Sign in node.black on iPhone?". Say yes and go back: the app is in |

## Not there yet

- On Android each app asks for the address and a sign-in by itself.
- Tables has no app of its own. It is in the main app.
- Sharing into an app from another one needs a build with a profile of its own. [NEEDS-YOU.md](../NEEDS-YOU.md) says how.

## Never tested

- Any real phone or tablet, apart from what the owner has tried since.
