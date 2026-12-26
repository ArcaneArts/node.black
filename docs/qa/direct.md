# From computer to computer

Two or more computers in the same network that keep the same folder in step. [The design](../DESIGN.md#straight-from-the-next-desk) says how it works.

Every step without a star was done on 26 December, with the real program on one Mac, where up to three of them stood for computers. **With a star, you are the first to do it.** Those need two computers in one Wi-Fi.

## Three programs on one computer

`NBK_DIRECT_ALONE=1` keeps all of it on this computer. Nothing listens in your network then.

Start the demo, as in [the guide](../QA.md). Each of the three stands for a computer, and a computer is told by its key. So make three keys on Sam's page: "Connect an AI", "A key for a script", "Also change them", and press Tidewater. Then, in three terminals, with `one`, `two` and `three` and another key in each:

```sh
mkdir -p ~/try/one
NBK_SERVER=http://localhost:4748 NBK_KEY=nbk_… NBK_DIRECT_ALONE=1 nbk sync ~/try/one /Work --state ~/try/one.state --computer one
```

Start the first alone. It makes `/Work`, and two that do that at the same moment [get in each other's way](../KNOWN.md#sync).

| | Do this | And this happens |
| --- | --- | --- |
| NEAR-1 | Start the first | "Computers in the same private network pass large files straight to each other. --no-direct turns that off here." It does not say that it listens. |
| NEAR-2 | Start the second | Within half a minute both say "Another computer is near. This one listens for it at 127.0.0.1:…" |
| NEAR-3 | Put a film into the folder of the first | It goes to the server, and is in the folder of the second a moment later |
| NEAR-4 | Start the third with `--no-direct`, and put in another film | The third gets it as well, from the server. It never says that it listens. |
| NEAR-5 | End the first with Ctrl-C while the second is getting something large | The second goes on, and has all of it at the end |
| NEAR-6 | End all but one, and wait two minutes | "No other computer is near. This one does not listen any more." |
| NEAR-16 | Start two at the same moment, with new folders and `/New`, which is not on the server yet | One folder `New` is there, and both go on. Whatever was in either folder is in both. |

## Two computers

| | Do this | And this happens |
| --- | --- | --- |
| NEAR-7 * | Open the app on two Macs in one Wi-Fi, signed in to the same server. Choose the same folder to always sync on both. | macOS may ask whether node.black may find devices in the local network. Allow it. |
| NEAR-8 * | Click the dots in the menu bar and scroll to the end | "In the same network", with a switch "Pass files directly". Below it stands that another computer is there, and at which address this one listens. |
| NEAR-9 * | Put a film of some gigabytes in the folder on one of them, on a slow line to the server | Once it is up, the other has it as fast as the Wi-Fi is, and not as slow as the line |
| NEAR-10 * | Turn the switch off on one of them | "All files come from the server." The other one says within two minutes that nobody is there, and that nothing is open. |
| NEAR-11 * | Turn it on again. While a film goes from one to the other, close the lid of the one that has it. | The other one gets the rest from the server |
| NEAR-12 * | Take one of them into another Wi-Fi, such as that of a phone | Everything goes on, over the server |

## For an Admin

| | Do this | And this happens |
| --- | --- | --- |
| NEAR-13 | As Dana, open the three dots of Tidewater and "Settings", and turn off "Pass files directly" under Computers | It says "All files come from the server now", and offers to undo it |
| NEAR-14 | Look at the terminals from above | Within half a minute they say that this computer does not listen any more |
| NEAR-15 | As Dana, limit `/Work` to Sam and Jo, give one of the three a key of Jo, and take Jo's access away while a film of a few hundred MB goes there | It stops within a second, and what had come of the film is gone. That program says "You cannot open this folder on the server any more". Files that were complete before stay in a folder that they had themselves, as always. |
