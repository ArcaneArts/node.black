# People, sharing and AIs

All steps were done on 26 December on a fresh demo, with a browser that a script moved, and the pictures were looked at. A star means that something was played that you have for real: a finger on a sensor, an AI app, the camera of a phone.

`nbk demo` prints a link for each person. Two people at once need two browsers, or a window that remembers nothing.

What the people are allowed to do matters here: Dana is Admin of everything, Ines only of the avatars, Sam looks after an avatar called Claude that an AI works as, Jo reads most things, and Noor is a guest with one folder.

## Who can open what

| Step | Do | Then |
| --- | --- | --- |
| WHO-1 | As Dana, right-click "launch" and press Share | Who was added here, and below that who has access from Tidewater. Claude's says when it ends, and that Sam looks after it |
| WHO-2 | The same for "money" | "Kept out, except Admins", and Lee has "Only this folder" |
| WHO-3 | As Lee, open "money", and then "invoices" in it | "money" opens. "You cannot open invoices", and a button to ask |
| WHO-4 | As Mika, right-click "workshop" and press Share | "Dana and Lee decide who can open this. You have Write." Nothing can be changed |
| WHO-5 | As Noor, sign in, and press "Shared with me" | Noor's own folder, and then the one folder that Noor was given, "photos". There is no Tidewater at the left |
| WHO-6 | As Noor, change the end of the address to `/tidewater/launch`, and then to `/tidewater/nothing-like-this` | The same answer for both. A guest does not learn what there is |

## Asking and giving

| Step | Do | Then |
| --- | --- | --- |
| WHO-7 | As Jo, open "money" and press "Ask for access". Leave the page open | It says "Asked" |
| WHO-8 | As Dana, open Notices | "Jo would like to open this", for "money" |
| WHO-9 | As Dana, share "money" again. Jo is at the top. Press Jo, look at what Read, Write and Admin mean, press Share | Jo's page opens by itself, and Jo has a notice |
| WHO-10 | Close the window and open it again. Press Jo, then Remove, and close the window | Jo's page closes. The message says that access was changed, and Undo gives it back |
| WHO-11 | Share "archive" as Dana, switch "People from above" off, and close the window. Look at "archive" as Jo. Press Undo as Dana | Jo cannot open it, and then can |

## A link for anybody

| Step | Do | Then |
| --- | --- | --- |
| LINK-1 | As Dana, right-click "launch", press Share, and "Make a link" beside "Anybody with a link". Type what it is for, press "Make the link", then Copy | An address with `/open/link_` in it, shown this once |
| LINK-2 | Open it in a window that remembers nothing | What is in "launch", from there down. No name of a person, not the name of the organization, and no way up |
| LINK-3 | Open a note, a picture and a calendar in it | The note and the picture. The calendar "cannot be shown through a link" |
| LINK-4 | As Dana, switch "People from above" off for a folder in "launch", and load the page of the link again | That folder is gone from the list. Its address says "is not here", like one that never was |
| LINK-5 | Share "launch" again | The link is listed, with who made it and when it was last used |
| LINK-6 | Open its menu and press "End it". Load the page of the link again | "This link does not work any more". Undo brings it back, for whoever made it |
| LINK-7 | `nbk link /launch --until friday`, and `nbk share /launch` | An address, and below the people the link with when it ends and how to end it |

## A new person

| Step | Do | Then |
| --- | --- | --- |
| WHO-12 | As Ines, open "avatars", press Add, then "Avatar". Type `Rosa Blum`, press "Make it", and then "Make a link" | First that somebody has to come in now, a person or an AI. Then a link that works once, for a week |
| WHO-13 * | Open the link in another browser. Press "Make a passkey" | Ten codes to keep, once. After "I have them" Rosa is in, in an empty folder of their own |
| WHO-14 | Open the link again | "This code does not work" |
| WHO-15 | As Dana, share "launch" and type `rosa` in the field. Press Rosa. Under Ends choose "In a month", press Share | Rosa finds "launch" under "Shared with me", and has a notice |
| WHO-16 | As Ines, open Rosa's page and press "Turn Rosa Blum off" | Rosa's window is signed out at once. Nothing is deleted. Undo turns the avatar on, and Rosa signs in again |
| WHO-17 | As Ines, look at "Remove Rosa Blum" | It is dimmed: "Needs an Admin of Tidewater" |
| WHO-18 | As Dana, press it, and choose Mika | What Mika gets, what Rosa loses and what is cut off, before anything happens |
| WHO-19 | Press "Remove Rosa Blum", and then Undo | Rosa is gone from the list, and back, and the same passkey works |
| WHO-20 | As Ines, open Lee's page | "What Lee can open": a line for each place, with Read, Write or Admin and where that comes from. Lee's own folder is there, and what is in it is not |
| WHO-21 | As Sam, open Lee's page | Only who Lee is, and what the two of them share |

## Avatars, and who comes in to them

| Step | Do | Then |
| --- | --- | --- |
| WHO-22 | As Sam, open "avatars", then "claude" | What Claude can open and change, in a sentence and then as a list. Until when, and how often it opened something. "Lately" says what. At the right: nobody signs in, one AI is connected, and you look after it |
| WHO-60 | In that list, press "booking", and then a folder in it | It unfolds. Each line says "From booking". At the end it says that everything else is closed to it |
| WHO-61 | As Dana, open your own page, then Lee's | Yours begins with what you can open. Lee's says what is left out, such as "except legal". No color has to be read |
| WHO-23 | Press "Cut off Claude", and then Undo | Whatever works as Claude can reach nothing, and then can again. It may ask whether it is still you |
| WHO-24 | Under the list, pull the mark on the line back, and press "Undo all since …". Then "Put it all back" | What Claude did since then is undone. What others changed meanwhile stays, and is listed. The line is only there on a day on which Claude did something |
| WHO-25 | On your own page press "Connect an AI" | The address to paste into an AI app, and that it can do everything you can |
| WHO-26 | In the same window, press "A key for a script". Type a name, press "booking" on the map, press "Make the key" | "It can open booking." The key is shown this one time |
| WHO-27 | Use the key: `curl -H "Authorization: Bearer <key>" "<address>/v1/list?ref=/booking"`, and then with `/launch` | The list, and then "no access" |
| WHO-28 | Back on your page, press "Cut off". Try the key again | "this was cut off" |
| WHO-29 * | Let an AI app connect to the address of WHO-25 | It opens a page that asks "Let … in?", with the name the app gave itself. It lists you and the avatars you look after, and picks none |
| WHO-30 | Press "Make a new avatar for it", type `Helper`, press "Make it", then "Let it in", and show that it is you if it asks | Helper is picked by itself. You are back in the app, and it can open nothing but Helper's own folder |
| WHO-62 | As Jo, open "avatars", press Add, then "Avatar", type `Notes robot`, press "Make it" | Anybody can make one. "Make a link" is dimmed: "Needs somebody who manages avatars" |
| WHO-63 | As Sam, open Helper's page. At "An AI, over MCP" open the menu and press "Move to another avatar". Pick Sam, press "Move it" | The app still works, and is Sam now. Helper has nothing connected |
| WHO-64 | On your own page, the same menu, "Take off", and then "Take it off" | The app is out for good. "Let it back in" is nowhere |
| WHO-65 | On your own page, press "Add a passkey". Then, at "A person", press "Move to another avatar", pick Helper, press "Move it" | You are signed out in every browser. The same passkey signs you in as Helper, and on Sam's page it says that you look after it. The link of the demo for Sam goes along, so it leads to Helper until WHO-66 |
| WHO-66 | Do the same from Helper back to Sam | You are Sam again, with everything there as it was |
| WHO-67 | As Dana, make an avatar called `Plans` and let an AI app in to it. As Ines, open its page, open the menu at "A person", press "Let a person in" and then "Make a link", and open the link in another browser | Whoever came in is Plans. The AI is out, and Dana cannot open the folder of Plans any more |
| WHO-68 | As Dana, on your own page, at "A person", press "Take off", and then "Take it off" | It is refused: Tidewater needs at least one Admin |
| WHO-69 * | As Sam, on a computer as in [Computers](computers.md), run the job `sleep 600`, and open a terminal. Then sign in to Helper as in WHO-65 | The job says that whoever started it cannot do that any more, and the terminal is gone. As Dana, let a new person in to Sam: they see neither, and the computer that gave a terminal to `sam` refuses them |
| WHO-70 | As Sam, make a key for a script on Claude's page. Sign in to Helper as in WHO-65, and as Dana let a new person in to Sam. Use the key | "this was cut off". Whoever is Sam now looks after Claude, and can make a new one. The key for Claude that the demo printed has ended too. `nbk demo --reset` prints a new one |
| WHO-71 | As Ines, make an avatar and a link for a person, and do not use it. As Dana, share "avatars", press Ines, and then "Back to Write from Tidewater". Open the link | "This code does not work". After Undo it works |
| WHO-72 | As Sam, put a note in the folder of Helper. As Ines, open Helper's page, the menu at "A person", "Let a person in", "Make a link" | "This needs Admin": Ines cannot see what is in there, and so cannot give it away. As long as the folder was empty, it worked |
| WHO-73 | As Dana, open Lee's page and make a link for them. Look at Notices as Lee | "Dana made a link that signs somebody in as you" |
| WHO-74 | In a terminal, sign in as Dana with `nbk login --no-browser` and the address, and then `nbk op set_quota ref=/avatars/noor bytes=1000000`. As Noor, press "Connect an AI" on your page, then "Make an avatar", and upload 2 MB into its folder | It is refused: there is no room left for Noor and the avatars Noor made |

## Your own page

| Step | Do | Then |
| --- | --- | --- |
| WHO-31 * | On your own page press "Add a passkey". Sign out, and press "Use a passkey" | You are in, and nobody asked for a name |
| WHO-32 | Open the same link in a second browser. In the first, press "Sign out everywhere else" | The second browser is signed out by itself |
| WHO-33 | Press "Time zone", type `Lisbon`, press Enter. Then press the cross in it | Your zone. Without one it follows your device |
| WHO-50 | On your own page, at the bottom of the panel, switch on "High contrast". Then open the command bar and type `contrast` | Pure white, or pure black in the dark. The command bar has "Turn high contrast off" |
| WHO-51 | Press "Dark", then "System" | It is dark, whatever your computer does. Then it follows your computer again |
| WHO-52 | Under Background, move the first line, then the second | The page changes while you move. The first is the hue, the second how much of it. Everything can still be read |
| WHO-53 | Load the page again | It opens in your colors at once, and never in others first |
| WHO-54 | Open your page in a second browser, and change a color in the first | The second follows by itself |
| WHO-55 | Sign out, and sign in as Lee | The page to sign in is plain, and Lee sees nothing of yours |
| WHO-59 | With a color of your own, open the link for anybody from LINK-1, and then `/invite/abc` | Both are plain, and your own pages still have your color |
| WHO-34 | As Dana, open Notices and press "Mark all as seen" | The number at the bottom left goes away |

## Signing in

Without a password anywhere. For a new organization start `nbk serve --folder /tmp/first --listen 127.0.0.1:4796`, which has nothing to do with the demo. An authenticator app is on every iPhone, in Passwords, and in most password managers.

| Step | Do | Then |
| --- | --- | --- |
| WHO-38 | Open `http://localhost:4796` without the rest of the link | "Set up node.black", and nothing but a field for the code from the terminal |
| WHO-39 | Type `nonsense`. Then type the code from the terminal, in small letters and without the lines between | "This code does not work". Then it asks what the organization and you are called |
| WHO-40 * | Go on, press "Use an authenticator app instead", scan the picture, and type what the app shows | Ten codes to keep. Save them as a file. After "I have them" you are in, and the name is at the top |
| WHO-41 | Open the link from the terminal again, in another browser | "This code does not work" |
| WHO-42 | Sign out. Press "Use an authenticator app" and type your name and the code. Sign out and type the same code again within half a minute | You are in. The second time the code is wrong, because it was used. There is room for the next code now |
| WHO-43 * | In another browser press "Use a phone that is signed in". On a phone or in the first browser, open the address in the picture, or press "Let a device in" on your page and type the code | It says which browser asks, and from which network. After "Sign it in" the other browser is in by itself |
| WHO-44 | Open the same address again | "This code was used, or is too old" |
| WHO-45 | Sign out, press "Use a code I kept", and type one. Sign out and type it again | You are in, once |
| WHO-46 | On your page, open the menu of "Authenticator app" and look at Remove | It is dimmed: "This is your only way in" |
| WHO-47 | Press "Add a passkey". Leave the page alone for eleven minutes, and remove the authenticator app | "Is it still you?" asks for the passkey first |
| WHO-48 | Stop the server and start it again with `--let-in` and your name at the end | It prints a link that lets you in and works once, for whoever lost everything |
| WHO-49 | In a terminal: `nbk login localhost:4796 --phone`, and then `nbk prove --no-browser` | A picture each time. Say yes in the browser. The first signs the terminal in, the second shows that it is you |

## The whole organization

| Step | Do | Then |
| --- | --- | --- |
| WHO-35 | As Dana, at the top, press the three dots, then Settings | What everything takes up, with the largest folders, and who decides about everything |
| WHO-36 | Press "Add a server", type `http://nas`, press Enter. Then type `nas.home.arpa` instead | The first is not a server, and it says how to write one. The second is on the list, and Undo takes it off |
| WHO-56 | As Dana, under Colors, move the accent. Look at Mika in another browser | Mika's buttons have that color at once. There is no switch for light, dark or contrast here |
| WHO-57 | As Mika, choose an accent of your own. As Dana, change the default again. As Mika, press "Back to the default" | Mika's own stays when Dana changes it, and then the new default is there |
| WHO-58 | As Dana, move the background, and press Undo in the message | Everybody has the background they had before |
| WHO-37 | As Ines, open the address with `/settings` at its end | "Only an Admin of everything can open this" |

## What does not work yet

- The name of the organization cannot be changed in the app.

- Nobody has a picture. Everybody is a letter.
- Who looks after an avatar can cut off what is connected to it, and cannot turn the avatar itself off. That is for whoever manages avatars.

## Never tested

- Firefox, and Safari itself. Every step was done in Chromium.
- WHO-29 and WHO-30 with a real AI app. A script stood in for one, and did what such an app does.
- WHO-40 and WHO-43 with a real authenticator app and the camera of a phone. The code was worked out and typed.
- WHO-69 by hand. `pnpm --dir apps/web check:leaving` does it on a real server and a real computer.
- WHO-31 with a real finger. The browser played a device that knows one.
- Two people who change the access to the same folder at the same moment.
