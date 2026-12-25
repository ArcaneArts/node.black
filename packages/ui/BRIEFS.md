# Briefs

For finding out whether the components work. Give one to an agent with no history, together with [README.md](README.md), and nothing else. Look at what comes back at both widths, light and dark. If it looks wrong, the components are wrong or badly described, so fix those and try the same brief with another agent.

A result is good when

- `pnpm lint` and the type check have nothing to say,
- it could stand between the other screens and nobody would notice,
- the empty, loading and offline states are there without having been asked for,
- the most used thing takes one press, and what cannot be done says why.

| Brief | Built |
| --- | --- |
| **Backup schedules.** What is copied, how often, where to, and how long copies are kept. At a glance: did last night work? People add and change schedules, pause them, and run one now. One of them is failing. | [Yes](workbench/screens/briefs.tsx) |
| **Lending.** The boathouse lends out life jackets, keys and a trailer, to people here and to strangers. Who has what, since when, and when is it due back? Lend something, take it back, and see at once what is late. | [Yes](workbench/screens/briefs.tsx) |
| **A poll.** Somebody asks a question with a few answers. Everyone picks one or several, until a day. The result is in sight while people vote. | No |
| **Who is away.** Holidays and sick days of twelve people. Ask for days off, and say yes or no to somebody who asks. How many are here next Friday? | No |
| **A deploy.** One run of a script on a server: which step it is at, what it printed, and how it went the last twenty times. Stop it, or start it again. | No |
| **Contacts.** 4,000 people and companies outside the organization. Find one, call or write, see what was said last, and notice two that are the same person. | No |
