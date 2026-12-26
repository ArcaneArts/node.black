# Calls

Voice and video for a few people, in any channel or direct message. Press the button with the headphones, and talk. Everybody who can open the conversation sees who is in the call and joins with one press.

## What a person does

| Where | What |
| --- | --- |
| The title of a conversation | Start a call, join the one that is going on, or leave it |
| Above the bar for writing | Who is in a call here, and `Join` |
| The list in Chat | Who is in a call, under the name |
| The bar under the places, or above the tabs on a phone | The call goes on while they look at other pages. Microphone, camera, screen, leave |
| The page behind that bar | Everybody, with their pictures. A shared screen is large |

- A channel never rings. A direct message rings for 30 seconds, on every window and device where the app is open, and can be declined. During quiet hours, and from a conversation that somebody silenced, it makes no sound. Whoever calls sees whether it rings, was declined or was not answered.
- Somebody is in one call at a time. The card of a second one says that answering leaves the first.
- Starting a call needs Write, because speaking in a channel does. Joining needs Read.
- Six people is the most. Everybody sends to everybody else, so each one more is more work for all of them.
- Avatars are called, and whoever is one of them hears it ring. An AI on an avatar can join as well, like any other screen of it.
- Somebody is in a call with one screen. Joining on the phone takes it over from the laptop.
- When it is over, one line stays: "Mika called, 12 min, with Dana and Jo". In a channel, somebody who waited alone leaves none. In a direct message, whoever missed it gets a notice.
- Nothing is recorded, by the server or by the page.

## What it needs

**HTTPS, or the same computer.** Browsers only open a microphone on a page that nobody on the way could have changed. That is one that came over HTTPS or from `localhost`. On a server at home over plain HTTP the button is there, and says what is missing. A proxy with a certificate in front of `nbk` solves it, with `--address https://…`.

**A way from one browser to the other.** On the same network they talk directly, also without any internet. No other server is asked for anything, not even for one's own address.

People in different networks usually cannot reach each other like that. Then the server can pass the call on:

```sh
nbk serve --relay calls.example.org:3478
```

The address is where others reach this computer, with one port for UDP that has to be open in the firewall. Without `--relay` the call says "No connection to Dana", and goes on with everybody else.

- Only whoever is in a call can use it, with a password that is made for that call. Before every packet the relay asks whether both are still in the call. So whoever loses access is out within about a second, also with a browser that was changed to hang on. In the check, with both sides holding on, the last sound arrived after 0.6 seconds.
- Whoever does not say who they are hears nothing while there is no call. While there is one, at most 200 strangers a second are told to say who they are, and 100,000 in all. Nobody gets more than 100 of the 4,000 places.
- It passes packets from one person in a call to another, inside the program. It cannot be used to reach anything else in the network it stands in.
- Sound and pictures are encrypted from browser to browser. The server passes on what it cannot read.
- It costs what it passes on, twice: once in and once out. A camera is up to 1.5 megabits a second, and less with more people.

## Your address

**Connecting directly shows the others your IP address.** Whoever knows what they are doing can read it in their browser. It roughly says where somebody is, and who their provider is.

If the server passes calls on, there is a switch for that in the call, under "Microphone, camera and speaker": `Hide my address`. Everything then goes through the server, and nobody in the call learns the address. It stays switched on for this browser.

node.black does not know who is from outside the organization, only what somebody can open. So it does not hide anybody's address by itself.

## Who is in it, and who is not any more

The server knows who is in a call, and keeps that in memory only. What one browser tells another goes to that one screen, and nobody else can take its name. In a browser, a connection belongs to a person and their screen, and only the server says who somebody is. Every browser says every 5 seconds that it is still there. Whoever has said nothing for 20 seconds is out, and so is whoever closed the window, at once.

The server looks at everybody in a call once a second. If somebody cannot open the conversation any more, was cut off, signed out or left their avatar, they are out: the server tells everybody else, and their browsers end the connection, whatever the one who was sent away does. In the check that took 0.7 seconds.

**The server is started again.** The call goes on, because sound and pictures do not need it. The browsers say again that they are there. The ID of a call proves where it was, when it began and who began it, so only a call that really was there goes on. For at most 10 seconds they wait for somebody who has not. If the server stays away for two minutes the call ends, because nobody could hear who may not be in it any more.

**The network breaks, or changes from Wi-Fi to cable.** The browsers look for a new way until they find one. After 15 seconds the call says who cannot be reached, and goes on trying.

**The line is bad.** If more than a tenth of the sound gets lost for six seconds, or it takes more than a second there and back, the bar says "Bad connection to Dana". Pictures get smaller by themselves before the sound suffers.

**Headphones.** Whoever chose a microphone or a speaker once gets it back when it is plugged in again, also in the middle of a call. If the one in use is pulled out, the next one takes over.

**A phone.** While somebody looks at another app, the phone takes the camera away, and the others see a face in its place. During a phone call it takes the microphone, and the call says that nobody hears them. Both come back by themselves. The page of a call keeps the screen on.

## Where things are

| Where | What |
| --- | --- |
| [`crates/nbk-tree/src/calls.rs`](../crates/nbk-tree/src/calls.rs) | Who is in a call, and what one browser tells another |
| [`crates/nbk-server/src/relay.rs`](../crates/nbk-server/src/relay.rs) | Passing calls on |
| [`packages/app/src/call/`](../packages/app/src/call) | `mesh.ts` has the connections, `calling.ts` the call this window is in, `media.ts` the devices, `call.tsx` what is on the screen |
| [`packages/ui/src/call.tsx`](../packages/ui/src/call.tsx) | The bar, the tiles and the card that rings |
| [`drivers/chat/src/calls.rs`](../drivers/chat/src/calls.rs) | The line that stays |

Any kind of node can have calls. A driver says so with `calls` in its manifest, see [DRIVERS.md](DRIVERS.md#what-some-kinds-need).

## How it was tested

`pnpm --dir apps/web check:calls` starts the demo and three browsers, for Mika, Dana and Jo. Jo has the engine of Safari and the size of a phone. Each has a pitch and a color of its own. The check listens to what arrives, finds the pitch in it, and looks at the color of the pictures. It does not trust a connection that says it is there.

It has four parts, and `PART` picks one:

- `talk` mutes, turns on cameras, shares a screen and goes to other pages. With `SIX=1` six people see and hear each other.
- `breaks` loses a third of all packets, cuts the network between the browsers for 15 seconds, kills the server, moves to a second window, takes away access and closes a window.
- `ring` rings, declines and answers, also in the middle of another call.
- `relay` closes every direct way, and both have to hear each other through the server. Then one loses access, and neither browser lets go.
