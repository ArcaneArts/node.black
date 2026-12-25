# What needs the owner

Things that stop at an account, a signature, money or a real address. Each says what is ready and what the last steps are.

## Mail

**A real account.** The driver was only ever tested against servers on this Mac. To try a real one, connect it yourself, best a second account that does not matter.

- Fastmail, iCloud, GMX, Posteo and most others take a password made for one app, from their security settings.
- Google takes an [app password](https://support.google.com/mail/answer/185833?hl=en), and only with 2-Step Verification on. Accounts of a company or school may not offer it.
- Microsoft does not take passwords from other programs any more. Outlook.com stopped in 2024, and Microsoft 365 is [switching off the last of it](https://techcommunity.microsoft.com/blog/exchange/reminder-smtp-auth-basic-authentication-will-be-disabled-by-default-soon/4583078).

**"Sign in with Google" and "Sign in with Microsoft".** Both need node.black registered with them under your name. With [fewer than 100 people](https://support.google.com/cloud/answer/13464323) Google does not have to check it, and shows them a warning when they sign in. With more, it wants a [security assessment every year](https://support.google.com/cloud/answer/13465431). *Ready:* the connection can already carry such a key without the driver seeing it. *Left:* the registrations, and then the sign-in page.

**Mail on your own domain.** Not built. It would take, in this order:

1. A domain, and a server with a fixed address that is allowed to send mail. DigitalOcean and Google Cloud block that.
2. [Stalwart](https://github.com/stalwartlabs/stalwart) running beside us. It is AGPL-3.0 like we are. Some features for large companies have a paid license, and we would not need those.
3. DNS records: `MX` for receiving, `SPF`, `DKIM` and `DMARC` so that others believe it is you, and a name for the server's address that leads back to it.
4. Reputation. A new address lands in spam for weeks. A paid relay for sending avoids that, and receiving works without one.
5. The driver then connects to it like to any other server.

## Calls

- **HTTPS.** Browsers open a microphone only on a page that came over HTTPS, or on the computer the server runs on. At home that takes a name and a certificate: a proxy such as Caddy in front, and `nbk serve --address https://home.example.org`.
- **Between different networks.** Start with `--relay home.example.org:3478`, and open UDP port 3478 in the router. *Ready:* the relay is in `nbk`. *Never tried:* over the real internet.
- **With real devices.** Every test used made-up microphones and cameras. Two people have to talk once, best on a laptop and a phone, and listen for an echo.
- **Ringing on a locked phone.** It needs push from Apple and Google, see below.

## Apps on real phones and other people's computers

Everything builds without an account. [APPS.md](APPS.md#real-phones) has the details.

- **Your iPhone.** Ask for the `ota` skill with `apps/main/gen/apple/nbk-main.xcodeproj`, after `node apps/shell/app.ts main iphone --device --release`. Not tried yet.
- **An Android phone.** A signing key has to be made once and kept safe. Every update needs the same one.
- **Sharing into an app, widgets and push on an iPhone.** One explicit profile per app, made once.
- **Push.** An Apple key and a Firebase project. Without them, a phone hears about news when it is opened, or when the system lets the app look.
- **Links that open an app without asking.** A real domain with two small files on it. Until then a link to the server opens in the browser. On a computer, `nodeblack:` in front of it opens the app.
- **Marks on the icons in Finder**, such as "on its way". That takes a Finder extension, which has to be allowed once in System Settings. One was tried, signed without an account, and Finder loaded it. "Sync with node.black" in the menu of a folder works without it.
- **Macs and Windows computers of other people.** An Apple developer account to notarize, and a Windows certificate. Without them the system warns.
- **Simulators.** Xcode 27.3 is installed here with an iOS 27.0 simulator. Installing the 27.3 one in Xcode's settings makes Tauri's own commands work too.
