# The phone apps

All of it was done on 26 December on an iPhone simulator with iOS 27, with a server on another address of the same network. **With a star, it takes a real phone, and you are the first.** What is in each app is in the other parts of this guide. Nobody wrote steps for Android.

| Step | Do | Then |
| --- | --- | --- |
| PHONE-1 | On the computer: `nbk demo --lan` | It lists every address at which a phone finds it, the best one first. Everybody else in that network can reach it as well, so not in a café |
| PHONE-2 | On a simulator or an emulator: `node apps/shell/install.ts iphone`, or `android`, on the computer. It builds all of them and puts them there, and with names behind it only those, as in `iphone chat mail`. On a real phone, install the main app, Calendar, Chat, Code, Mail or Notes, and open it | "Where is your node.black?" |
| PHONE-3 | Type the first of those addresses, without `http://` if you like, and press Continue. A real iPhone asks about devices in your network: Allow | It says that nothing protects this connection. The button is "Go on without protection" now |
| PHONE-4 * | Look at the computer | "A device at … got through", with the address of the phone. A simulator has the address of the computer itself, so nothing is said about one |
| PHONE-5 | Press "Go on without protection", and type the code of Dana, which is the end of the first link in the terminal | The main app shows the tree. Each other app opens on its own first page: the week, the channels, the repositories, the inbox, the notes |
| PHONE-6 | On an iPhone, open a second app | "Dana is signed in at … in another app." "Go on as Dana" is all it takes |
| PHONE-10 | In the app press your name at the bottom, then the button at the top right, and switch on "High contrast" at the end of that page, with the phone in dark mode. Close the app and open it again | Black up to the edges, also around the clock. After the first picture, the app opens black and never gray |
| PHONE-7 | In a browser, on the page of Dana, look for "node.black on iPhone" under Devices, and choose "Sign out" in its menu. Open both apps again | Both ask for a sign-in |
| PHONE-8 * | On a phone without our apps, point the camera at the picture in the terminal of the computer | Safari opens the demo, and you are Dana |
| PHONE-9 | In the app, sign out, which is on the same page as "High contrast". Choose "Use the browser or a phone", then "Open the browser" | The browser of the phone opens. Sign in there with a code if nobody is. It asks "Sign in node.black on iPhone?". Say yes and go back: the app is in |
| PHONE-11 | End `nbk demo`, and open the app again | "No connection", and everything you looked at before is there. "Sign out" on your own page still works, and after it "Use another address" leads to a server that moved |
| PHONE-12 | Hold a finger on a word in `handbook.md`, on a message, and on the title of a page | The word is chosen, and iOS offers what it has for that. The message and the title open their menu, and nothing is chosen |

## Not there yet

- On Android each app asks for the address and a sign-in by itself.
- Tables has no app of its own. It is in the main app.
- Sharing into an app from another one needs a build with a profile of its own. [NEEDS-YOU.md](../NEEDS-YOU.md) says how.

## Never tested

- Any real phone or tablet, apart from what the owner has tried since.
