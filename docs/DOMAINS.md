# Domains

Status: written and tested between two servers on one computer, with made-up names. No real domain ever pointed here. The driver is [`drivers/domain`](../drivers/domain/src/lib.rs), and `nbk serve --dns` lets it answer. [NEEDS-YOU.md](NEEDS-YOU.md#a-domain-of-your-own) has the steps with a real one.

A domain is a node. You keep it where you bought it, and here you say what it leads to. Its records are changed on its page, with `nbk do`, over the API and by an AI, and every change can be taken back.

## From a domain you bought to one that works here

The page of a domain says how far you are, in this order.

1. **Where this server is.** The world asks name servers about a domain. A new one begins with `ns1` and `ns2` in the domain itself. Give them the public address of this server. Both may have the same one.
2. **Let it answer.** Whoever runs the server starts it with `nbk serve --dns 0.0.0.0:53`. Port 53 has to be open for UDP and TCP. On Linux a program needs to be allowed to use it once: `sudo setcap cap_net_bind_service=+ep "$(command -v nbk)"`.
3. **Enter it at the registrar.** The page has the names and the addresses that go there.
4. **See whether it worked.** "Check now" asks the servers of the ending, such as `.org`, whom they send people to. They have what the registrar entered. Anybody else may still have yesterday's answer.

Moving a domain that is in use: export the zone file where it is now, bring it in, and only then change the name servers at the registrar.

**A server at home** often has no address that stays the same, or none that others can reach. Then a small rented server answers in its place, see [below](#a-second-server).

## Records

People type what they mean, and it is kept tidy.

- A name is what comes before the domain. `www`, `www.example.org` and `www.example.org.` are the same.
- In a value, a name without a dot belongs to the domain. `mail` is `mail.example.org`.
- A long text is cut into pieces on the way out, and the quotes of a zone file are taken off.
- A record that is switched off is kept, and nobody outside sees it.
- The name servers of the domain have their own list, and make their own records.

**Hints, not locks.** What cannot be sent at all is refused, such as a name in an `A` record. Everything that is only odd is said while you write it, and saved if you want it: an alias beside other records, a mail server without an address, an address that only works at home, two SPF records, a name that leads out of the domain by mistake. [`hints.rs`](../drivers/domain/src/hints.rs) has all of them.

**Zone files** go in and out. The file is below the node, as `example.org.zone`. Reading one never gives up: a line that makes no sense is left out, with its number and the reason. `$INCLUDE` is never followed, because it would read other files of the server.

## The name server

It keeps every domain in memory, and reads one again when it changed. A change is there after one to two seconds.

| Somebody | Gets |
| --- | --- |
| Asks about a domain that is kept here | The answer, or that there is nothing |
| Asks about any other | A short no. It never asks around for anybody |
| Asks for everything at once (`ANY`) | One line that says no |
| Asks for the whole domain | A no, unless they prove that they know its key |
| Asks from a made-up address, to flood somebody | Nothing that is worth it, see below |
| Sends something that is not a question | An error of 12 bytes, or nothing |

**It is of no use to flood others.** Over UDP anybody can write somebody else's address on a question, and the answer goes there. So an answer has at most 1,232 bytes, and each network gets 50 of them a second, with 200 at once. After that, every other question gets an empty answer that says to ask over TCP. Real ones do that, and nobody can with a made-up address.

**Nobody can fill it.** There are 256 connections at most, 16 for one network. One that says nothing for ten seconds is closed, however slowly it sends.

**The number of a version** is the second of its last change. So it goes up after an undo and a restart as well. A version is only given out once its second is over, or two changes in one second would have the same number.

In the trash, a domain is answered with a no. If two nodes have the same domain, the one that was made first answers. Making a second one is refused.

## A second server

Another server can fetch a domain and answer for it as well: another node.black, or BIND, NSD, Knot or any other name server. People go on changing it in one place.

```mermaid
flowchart LR
  you[You] --> home[At home: the domain is changed here]
  home -- "something changed" --> rented[Rented: a copy with a public address]
  rented -- fetches it with the key --> home
  world((The world)) --> rented
```

- **A key both know.** The page makes one and shows it once, with what to paste into BIND and NSD. Neither side ever says it. Each message is signed with it ([TSIG](https://datatracker.ietf.org/doc/html/rfc8945), with HMAC and SHA-256), and an old one cannot be sent again five minutes later. The key stays among the secrets of the node. Not even the driver sees it.
- **It is told about changes**, and comes for them. If the word gets lost, it looks by itself every five minutes.
- **If the first one is gone**, the copy answers for two more weeks. Its page says that it cannot be fetched, and its Admins get a notice.
- **A copy is only read.** "Look after it here" makes it the one that is changed, with the records it has.
- **It has to reach the first one.** So home needs an open port or a private network between the two, such as WireGuard. A server in a private network has to be allowed by an Admin of the organization, as [any other](DESIGN.md#other-servers).

Only an Admin of the domain can set this up, because whoever has the key can read all of its records.

## Mail

The Mail page has the addresses of the domain, and each leads to an inbox. How the mail itself works is in [MAIL.md](MAIL.md#addresses-of-our-own). The first address turns mail on and makes a key that signs it.

Others look at five records before they send mail here or believe that some is from you. The page says which are missing and adds them with one press:

| Record | Says |
| --- | --- |
| `MX` | Which server takes the mail |
| `A` or `AAAA` for that server | Where it is. The address is taken from the name servers if they have one |
| SPF, a `TXT` | Who may send for the domain |
| DKIM, a `TXT` under `nodeblack._domainkey` | The public half of the key that signs |
| DMARC, a `TXT` under `_dmarc` | What to do with mail that only claims to be from here: put it in spam |

**A domain that has mail elsewhere** keeps it until you say so. What is there already is shown and not touched. "Take the mail here" switches the old records off and keeps them, so that one Undo brings all of it back. In SPF only what is missing is added, before its end.

"Check now" asks the name servers of the world what they say about all of this, and whether the address leads back to the name. It cannot say whether port 25 is open. Only a mail from outside can.

**Who may do what.** Whoever can write in the domain gives out addresses. Sending through another server is for Admins, because that one sees everything that goes out.

## When it runs out

Where you bought it, until when, and what it costs are typed in. "Ask now" asks the registry of the ending when it runs out. Many endings of countries do not say. The list of registries comes from IANA, and nobody else is asked.

**Nothing is asked by itself.** Asking tells somebody outside that you want to know. So it happens when you press the button, or every week if you switch that on.

Its Admins get a notice 60, 30, 14, 7, 3 and 1 days before, and on the day. For one that renews by itself, they come 30 and 7 days before, with the price.

## How it was tested

- The [two kits](DRIVERS.md#how-drivers-are-tested) for every driver, in memory and on the real core.
- Two whole programs on one computer, the way a server at home and a rented one work together: a key that is wrong, a change that travels (in 1.3 seconds), an undo, the first one gone and back, the trash. The only name server they could ask was one of the test's own, which wrote down every question. The test fails if one of them is about anything but the made-up domain.
- The name server over real sockets: every bit of a question flipped, half questions, answers sent as questions, somebody who sends one byte and waits, too many connections, too many questions, everything about [names that stand for others](../drivers/domain/src/zone.rs).
- Signatures: a wrong key, a wrong name, an old message, every byte changed, a message left out in the middle.
- The page in Chromium and WebKit, on a computer and a phone. `pnpm --dir apps/web check domain` does it, and with `BROWSER=webkit` in front in the engine of Safari.

BIND, NSD and Knot were not tried. What the page says for the first two was written from their manuals.
