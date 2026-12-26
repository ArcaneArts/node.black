# Domains

Start with `nbk demo --reset`. The demo has one domain, `plover.example`, in the `launch` folder. The program answers for it at `127.0.0.1:4753`, and only this computer can ask. If that port is taken, it picks another and says so at the start.

All steps were done on 26 December on a fresh demo and on two servers of their own, with a browser that a script moved. DNS-30 was done with the key of the demo's AI and a script. [A test](../../crates/nbk-cli/tests/domain.rs) does DNS-23 to DNS-27 as well, without the pages.

`dig` comes with macOS. On Linux it is in `dnsutils` or `bind-utils`.

## Records

As **Mika**.

| | Do this | Then |
| --- | --- | --- |
| DNS-1 | Open `launch`, then `plover.example`. | Its records, the domain itself first. A line at the top says that the world does not ask this server yet. |
| DNS-2 | Look at `guest`, and open it. | It is marked. Below the form: its address only works inside one network. |
| DNS-3 | In a terminal: `dig @127.0.0.1 -p 4753 www.plover.example +short` | `plover.example.` and `192.0.2.10` |
| DNS-4 | Press "Add a record". Type `Shop` as the name and `www` as the address. | It says that this is a name, and that names go in a CNAME record. Nothing you typed is gone. |
| DNS-5 | Choose CNAME as the type. | Under the form: `shop.plover.example CNAME www.plover.example`. That is how it will be kept. |
| DNS-6 | Add it, and ask for it: `dig @127.0.0.1 -p 4753 shop.plover.example +short` | After about two seconds, three lines that end in `192.0.2.10`. |
| DNS-7 | Press Undo, and ask again. | Nothing any more. |
| DNS-8 | Add an `A` record named `cellar` with `192.168.1.5`. | A hint says that it only works inside one network. "Add the record" adds it all the same. |
| DNS-9 | Right-click `photos` and press "Switched on". | It is gray, and its value begins with "Off". `dig` does not find it. |
| DNS-10 | Click `booking` with `Cmd` or `Ctrl` held, then another with `Shift` held, and press Backspace. | Everything from the first to the last is gone, and one Undo brings all of it back. |
| DNS-11 | `dig @127.0.0.1 -p 4753 example.org` | `REFUSED`. It answers for nobody else. |
| DNS-12 | `dig @127.0.0.1 -p 4753 plover.example AXFR` | `Transfer failed`. Nobody gets all of it without a key. |

## Zone files

| | Do this | Then |
| --- | --- | --- |
| DNS-13 | Signed in with `nbk login`: `nbk cat /launch/plover.example/plover.example.zone` | The whole domain as a zone file, with the notes as comments. |
| DNS-14 | In `launch`, press Add, then Domain. Type `kit.example`, choose "From a zone file" and give it a file with `@ A 192.0.2.7` and a line of nonsense. | It is there with one record, and says that one line did not fit. |
| DNS-15 | Add a domain called `plover.example` in another folder. | Refused, because it is looked after here already. |

## Until the world finds it

| | Do this | Then |
| --- | --- | --- |
| DNS-16 | Open "Name servers" of `kit.example`. | Four steps. The first says that the addresses are missing. |
| DNS-17 | Press "Set the address" and type `192.0.2.53`. | Both names have it, here and under "Enter this at the registrar". One Undo takes it from both. |
| DNS-18 | Read step 2. | It only answers this computer, with the command that changes that. |
| DNS-19 | Press "Check now". This asks real name servers about `.example`, which is nobody's. | After a few seconds: the registrar has no name servers for it yet, so nobody finds it. Without the internet it says that they do not answer. |

## When it runs out

| | Do this | Then |
| --- | --- | --- |
| DNS-20 | Look at Mika's notices. | `plover.example` runs out soon, with the day. |
| DNS-21 | Open Details of `plover.example`. | The day and how long that is, where it was bought, 14.90 EUR a year. |
| DNS-22 | Press Change, and a day in 20 days. | The page says 20 days. In `launch`, its row says "20 days left". |

## Two servers

Two terminals, two folders. The second one plays the rented server.

```sh
nbk serve --folder /tmp/home   --listen 127.0.0.1:4801 --dns 127.0.0.1:5301
nbk serve --folder /tmp/rented --listen 127.0.0.1:4802 --dns 127.0.0.1:5302
```

Each prints a link. Open both, make the organization, and add an authenticator app or a passkey. If one says that it cannot listen for SSH, that is no matter. On both, allow the server on this computer, because it is in a private network: `nbk op allow_servers servers='["127.0.0.1"]'`, after `nbk login http://localhost:4801`, and the same with 4802.

| | Do this | Then |
| --- | --- | --- |
| DNS-23 | At home, add `boat.test` with `www A 192.0.2.1`. Under Name servers, press "Use a second server" and type `127.0.0.1:5302`. | A name and a key, and what to paste into BIND and NSD. |
| DNS-24 | On the rented one, add the domain `boat.test`, "Fetched from another server", from `127.0.0.1:5301`, with that name and key. | It has the same records. "Add a record" is not there. |
| DNS-25 | Type a wrong key instead. | It says that the other one does not have the same key. Nothing is made. |
| DNS-26 | At home, add `new A 192.0.2.8`. Ask the rented one: `dig @127.0.0.1 -p 5302 new.boat.test +short` | The address, within about ten seconds. |
| DNS-27 | Stop the one at home. | The rented one goes on answering. After a quarter of an hour its page says that it cannot be fetched. |

## Access

| | Do this | Then |
| --- | --- | --- |
| DNS-28 | As **Noor**, search for `plover.example`, and look around. | Nothing, not even a count. |
| DNS-29 | As **Jo**, who can write in `launch`, press "Use a second server". | It needs Admin. |
| DNS-30 | As **Claude**, over MCP: "Add a record blog to plover.example that leads to www." | It is there. History says Claude, and Undo takes it back. |
