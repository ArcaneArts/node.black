# What needs the owner

Things that stop at an account, a signature, money or a real address. Each says what is ready and what the last steps are.

## Mail

**A real account.** The driver was only ever tested against servers on this Mac. To try a real one, connect it yourself, best a second account that does not matter.

- Fastmail, iCloud, GMX, Posteo and most others take a password made for one app, from their security settings.
- Google takes an [app password](https://support.google.com/mail/answer/185833?hl=en), and only with 2-Step Verification on. Accounts of a company or school may not offer it.
- Microsoft does not take passwords from other programs any more. Outlook.com stopped in 2024, and Microsoft 365 is [switching off the last of it](https://techcommunity.microsoft.com/blog/exchange/reminder-smtp-auth-basic-authentication-will-be-disabled-by-default-soon/4583078).

**"Sign in with Google" and "Sign in with Microsoft".** Both need node.black registered with them under your name. With [fewer than 100 people](https://support.google.com/cloud/answer/13464323) Google does not have to check it, and shows them a warning when they sign in. With more, it wants a [security assessment every year](https://support.google.com/cloud/answer/13465431). *Ready:* the connection can already carry such a key without the driver seeing it. *Left:* the registrations, and then the sign-in page.

**Mail on your own domain.** *Ready:* receiving, sending, signing, checking who sent something, and the records, tried between two servers on one Mac. [MAIL.md](MAIL.md#addresses-of-our-own) has how it works. What it takes from you:

1. **A server that the world can reach at port 25**, with an address that stays the same. Receiving works with that alone. Sending also needs a provider that lets port 25 out. DigitalOcean and Google Cloud do not, and few do at home. Hetzner and OVH do, some after you ask.
2. **A domain**, kept here or anywhere else. If it is kept elsewhere, copy the records from its page by hand.
3. **Start it there** with `nbk serve --mail 0.0.0.0:25 --mail-name mail.example.org`. On Linux the program has to be allowed to use that port, and it says how.
4. **Add an address** on the Mail page of the domain, then press "Add the missing records".
5. **Let the address lead back to the name.** Whoever gave you the address can set that, and calls it reverse DNS or PTR. Many servers refuse mail without it. "Check now" on the same page says whether it is there.
6. **Write to yourself from an account elsewhere**, and answer. In Gmail, "Show original" has to say PASS three times.
7. **Give it time.** A new address lands in spam for weeks, whatever anybody does. Begin with a few letters to people who know you. If it matters from the first day, or if port 25 is closed, choose a sending service under "How it goes out". Those cost money and see your mail.

Begin with a domain that does not matter, and leave your old address running beside it.

**A certificate for the mail server.** It makes its own, which is enough for most. A few servers insist on a real one, and only with one can the domain ask others to always encrypt. *Ready:* `--mail-cert` and `--mail-key` take one from any program that gets them, and notice when it was renewed. *Left:* getting it. We do not do that by ourselves yet.

## Calls

- **HTTPS.** Browsers open a microphone only on a page that came over HTTPS, or on the computer the server runs on. At home that takes a name and a certificate: a proxy such as Caddy in front, and `nbk serve --address https://home.example.org`.
- **Between different networks.** Start with `--relay home.example.org:3478`, and open UDP port 3478 in the router. *Ready:* the relay is in `nbk`. *Never tried:* over the real internet.
- **With real devices.** Every test used made-up microphones and cameras. Two people have to talk once, best on a laptop and a phone, and listen for an echo. Then once more in the apps, with the phone locked for a while.
- **Ringing on a locked phone.** It needs push from Apple and Google, see below.

## A domain of your own

*Ready:* everything in [DOMAINS.md](DOMAINS.md), tried between two servers on one Mac. What it takes from you:

1. **A server that everybody can reach**, with an address that stays the same, and with port 53 open for UDP and TCP. The cheapest rented one is enough. At home it only works with a fixed address.
2. **Start it there** with `nbk serve --dns 0.0.0.0:53`. If something else has port 53, as `systemd-resolved` does on many Linux systems, use the public address in place of `0.0.0.0`.
3. **Try it before anything depends on it.** Add the domain with the zone file from where it is now, and compare both: `dig @your-address example.org` and `dig example.org`.
4. **If it is signed (DNSSEC), switch that off at the registrar** and wait a day. We do not sign yet, and everybody would refuse our answers.
5. **Enter the name servers at the registrar.** The page of the domain has what goes where, and "Check now" says how far it is. Leave the old ones running for two days.
6. **Better with two servers.** With one, the domain is gone whenever that one is. The page says how a second one fetches it.

Begin with a domain that does not matter.

## A repository at GitHub that uses your computer

*Ready:* `nbk worker github` starts GitHub's own program in a container and lets it in with a token. It was tried up to the point where GitHub looks at the token, because nobody here has one.

1. Choose a **private** repository. In a public one, anybody can open a pull request that runs code on your computer. GitHub advises against it as well.
2. In that repository, press Settings, Actions, Runners, "New self-hosted runner". The page shows a line with `--token` and a word behind it. The word is good for an hour.
3. On the computer, with Docker running: `nbk worker github https://github.com/owner/name`, and type in the word.
4. The page of GitHub lists the computer as "Idle". Write `runs-on: self-hosted` in a workflow there, and push.
5. To end it, `nbk worker github https://github.com/owner/name --leave`, and remove it on the page of GitHub.

*From you:* nothing else. No account of ours is in it, and the token stays on your computer.

## Passkeys from a vault

*Ready:* a vault keeps passkeys, brings them in from Bitwarden with everything in them, and gives them out again. Nothing can sign in with one yet, because a site asks the browser or the phone, and those only ask programs they know. The same way would fill in passwords. What each takes:

1. **Chrome, Edge and Firefox:** an extension. Chrome lets one answer for passkeys with its `webAuthenticationProxy`, which is made for remote desktops, or it takes the place of `navigator.credentials` in the page, as Bitwarden's does. *From you:* an account for the Chrome Web Store, which costs $5 once, and one for Firefox. Edge takes the one of Chrome.
2. **iPhone and Mac:** an extension of our app of the kind "credential provider", for passkeys from iOS 17 and macOS 14 on. *From you:* the Apple developer account, with the permission "AutoFill Credential Provider" for the app and for the extension. Everybody then switches it on once in the settings of their device.
3. **Android 14 and later:** a credential provider service in our app. It needs nothing from Google and nothing from you. Everybody switches it on once in the settings of their phone. For a passkey in a browser we have to know which browsers may speak for a site. Google publishes the list that its own password manager uses, and we could ship that one.
4. *Left to build, for all of them:* signing with the key of a passkey, asking who somebody is each time, and counting up. An encrypted vault also has to open in there, with the key of that device.

It is best begun with Chrome, where everything can be tried without anybody's permission.

## Apps on real phones and other people's computers

Everything builds without an account. [APPS.md](APPS.md#real-phones) has the details.

- **Your iPhone.** Done on 25 December for six apps, without the share sheet. Again with the `ota` skill: `node apps/shell/app.ts main iphone --device --release --no-share`, and then the skill with the `.app` it names. The first build needs `rustup component add llvm-tools`, because of Xcode 27.
- **An Android phone.** A signing key has to be made once and kept safe. Every update needs the same one.
- **Sharing into an app, widgets and push on an iPhone.** One explicit profile per app, made once.
- **Push**, so that a phone hears about news at once. See [below](#push).
- **Links that open an app without asking.** A real domain with two small files on it. Until then a link to the server opens in the browser. On a computer, `nodeblack:` in front of it opens the app.
- **Marks on the icons in Finder**, such as "on its way". That takes a Finder extension, which has to be allowed once in System Settings. One was tried, signed without an account, and Finder loaded it. "Sync with node.black" in the menu of a folder works without it.
- **Macs and Windows computers of other people.** An Apple developer account to notarize, and a Windows certificate. Without them the system warns.
- **Simulators.** Xcode 27.3 is installed here with an iOS 27.0 simulator. Installing the 27.3 one in Xcode's settings makes Tauri's own commands work too.

## Push

*Ready:* a phone asks the server what is new and shows it as its own notices. It does so when an app is opened, a moment after somebody leaves it, and when the system lets it: on Android at most every 15 minutes, on an iPhone a few times a day, and only if iOS likes. Reminders for events are different. The phone keeps those for two weeks ahead, and they come on the minute, also without a connection.

What is missing is a message that arrives at once. Only Apple and Google can wake a phone for that. It would take:

1. **Apple:** a key for push from your developer account, and the permission for push in the profile of each app.
2. **Google:** a Firebase project with the seven Android apps in it, and its key.
3. **A small relay of yours.** Both keys belong to whoever publishes the apps, and must not be handed to everybody who runs a server. So a server tells the relay "wake this phone", and the relay tells Apple or Google. What happened stays out of it: the phone wakes and asks its own server.
4. *Left to build:* a phone leaves its address with the server, the server tells the relay, and on an iPhone a small extension asks for the words before the notice is shown.

Whoever builds the apps under their own name needs no relay, because then the keys are theirs.
