# Calls

Talking in a channel or a direct message, with pictures and a shared screen. [CALLS.md](../CALLS.md) says how it works.

**You need two browsers**, because one person is in a call with one window. On one computer, use a normal window for one person and a private window for the other, or Chrome and Safari. Wear headphones, or the two windows hear each other. The browser asks for the microphone once.

Start with `nbk demo`. Sign in as Mika in one browser and as Jo in the other, and open `launch`, then `chat`, in both. The check in `apps/web/tools/check-server-calls.ts` does most of these steps by itself, with made-up microphones.

| ID | Do | Then |
| --- | --- | --- |
| CALL-1 | As Mika, press the headphones in the title | A small bar appears under the places: your face, `chat`, how long. Speak, and your face gets a green ring |
| CALL-2 | Look at Jo's window | Above the bar for writing it says "Mika is in a call here". In Chat, the list says it under the name of the channel |
| CALL-3 | As Jo, press `Join` | You hear each other within about two seconds. Whoever speaks has the ring, in both windows |
| CALL-4 | Press the microphone in the bar | The other one hears nothing. On your face is a small crossed-out microphone, in both windows |
| CALL-5 | Press the camera | The light of the camera goes on. Press the bar, and a page opens with both of you. Your own picture is mirrored |
| CALL-6 | Press the screen, and choose a window | The other one sees it large, with the people beside it. Press a face to make that one large, and again to go back |
| CALL-7 | Go to another page, such as Notices or a file | The call goes on. The bar is on every page |
| CALL-8 | On the page of the call, press the button at the top right | You can choose another microphone and camera, and in most browsers another speaker. It counts at once |
| CALL-9 | Leave with the red button, both of you | One line stays in the channel: "Mika called, 3 min, with Jo" |
| CALL-10 | Join as Jo, and close Jo's window without leaving | Mika sees Jo gone at once |
| CALL-11 | Join with a second window as Mika | The call moves there. The first window says "The call goes on in another window of yours" |
| CALL-12 | With both in a call on two computers, turn off Wi-Fi on one for ten seconds | The bar says "Connecting". Back online, you hear each other again within a few seconds. So far this was only tried by cutting everything between two browsers on one computer |
| CALL-13 | With both in a call, stop `nbk demo` with Control+C and start it again | You hear each other all the while. The bar says that there is no server until it is back |
| CALL-14 | As Dana in a third browser, share `launch` with Jo as nobody, and make the folder limited, while Jo is in a call there | Within a second Jo is out, and hears nothing. Mika sees Jo gone |
| CALL-15 | As Mika, open Chat, write a new message to Jo, and press the headphones there | A card at Jo's says "Mika is calling", with a soft sound, on whatever page Jo is |
| CALL-16 | As Jo, press `Decline` | The card is gone, on all of Jo's windows |
| CALL-17 | Mika leaves | The line says "Mika called, and nobody answered", and Jo has a notice |
| CALL-18 | Call again, and press `Answer` | Both talk, and Jo is in the conversation |
| CALL-19 | Make one window as narrow as a phone | The bar is one line above the tabs, with the microphone and leaving. Pressing it opens the rest |
| CALL-20 | Open the demo by the address of the computer in place of `localhost`, over `http`. Start it with `nbk demo --listen 0.0.0.0:4748` for that | The headphones are there. Pressing them says that calls need HTTPS, and what to do |

## Not there yet

- Calls in the phone and desktop apps. The apps have to ask the system for the microphone first. See [NEEDS-YOU.md](../NEEDS-YOU.md).
- A phone that is locked, or an app that is closed, does not ring. That needs push notices.
- Between different networks it only works with `--relay`, and then over UDP only. A network that lets nothing but web pages through still has no way.
- What is played on a shared screen is not heard.

## Never tested

- Real microphones, cameras and speakers, and whether you hear an echo. All tests used made-up ones.
- Safari itself. Its engine did all of this in a call with two Chromes, with made-up sound.
- Firefox.
- Real phones.
- Two different networks with a firewall between them. The relay was tested on one computer with every direct way cut.
- Six people on six computers. Six on one computer heard and saw each other.
