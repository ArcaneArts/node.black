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
