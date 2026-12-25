// Made-up files to try the editor on.

export const BRIEF = `# Launch brief

We open the boathouse booking service on **14 January**. This page says what has to be true by then and who is looking after it.

## Who it is for

People who already rent a boat from us, *about 140 of them*. They book by phone today, and most of them would rather not. See [the handbook](node:h4ndb) for how it works now.

## What has to work

- Book, move and cancel a slot from a phone
- See who has the boat right now
  - The small one
  - The big one
- Get a message when the weather closes the harbor

1. Dana writes the texts
2. Sam tries it on the water
3. Everybody else tries to break it

- [x] Pick a date
- [ ] Ask the harbor office
- [ ] Print the sign for the door

> We used to write bookings on the wall. It worked until somebody painted the wall.

## Prices

| Boat  | People | Half a day |
| :---- | -----: | ---------: |
| Small |      4 |        120 |
| Big   |      9 |        210 |

\`\`\`js
export function price(boat, hours) {
  // Half a day is the shortest we do.
  const days = Math.max(0.5, hours / 24);
  return boat.price * days;
}
\`\`\`

Run \`nbk demo\` to try it. The key hangs on hook 7.[^1]

---

Payments can wait.

[^1]: Not on hook 11, whatever the old sign says.
`;

export const WRAPPED = `---
title: Old readme
tags: [boats, water]
---

Boathouse
=========

This file was written in a program that starts a new line after about
seventy letters. Nobody who reads it should notice, so these lines are
*one paragraph* here.

Two spaces at the end  
or a backslash\\
make a real new line.

* stars instead of dashes
* and a second line in the
  same item

> a quote
> on two lines
>
> > and one inside it

    code by indentation

Text with \\*stars\\*, an &amp; and a <kbd>Ctrl</kbd> key. ~~Gone.~~ <!-- a note to self -->
`;

export const THINGS = `# Things in a page

A picture on its own:

![The small boat on the water](pictures/boat.jpg)

A node as a card, and one that is a picture:

![Harbor calendar](node:c4l)

![The small boat](node:ph0to)

One that is gone: ![Old map](maps/old.png) and a link by name, [[Handbook]].

Ask [@Dana](node:dana) or look at https://example.org/tides before you go.
`;

export const CODE = `import { Boat, type Slot } from './boat.ts';

/** How long a slot is, in hours. */
const HALF_DAY = 12;

export interface Booking {
  boat: Boat;
  slot: Slot;
  who: string;
}

export class Harbor {
  private readonly bookings = new Map<string, Booking>();
  open = true;

  /** Books a boat, unless somebody was faster. */
  book({ boat, slot, who }: Booking): boolean {
    if (!this.open || this.taken(boat, slot)) return false;
    this.bookings.set(\`\${boat.name}/\${slot.from}\`, { boat, slot, who });
    return true;
  }

  taken(boat: Boat, slot: Slot): boolean {
    for (const one of this.bookings.values()) {
      if (one.boat.name === boat.name && one.slot.from < slot.to && slot.from < one.slot.to) return true;
    }
    return false;
  }

  price(boat: Boat, hours: number): number {
    const days = Math.max(0.5, hours / 24);
    return Math.round(boat.price * days * 100) / 100;
  }
}
`;

export const OLD_CODE = CODE.replace("  open = true;\n", '').replace('!this.open || ', '').replace("const HALF_DAY = 12;\n", "const HALF_DAY = 6;\nconst FULL_DAY = 12;\n").replace("  /** Books a boat, unless somebody was faster. */\n", '').replace('Math.round(boat.price * days * 100) / 100', 'boat.price * days');

/** A long file, the same every time. */
export function long(lines: number): string {
  const out = ["import { step } from './step.ts';", ''];
  for (let i = 0; out.length < lines; i++) {
    out.push(`/** Step ${i} of the way across. */`, `export function step${i}(from: number, wind = ${i % 9}): number {`, `  const speed = Math.max(${i % 7}, wind * 1.5); // knots`, `  if (from > ${i * 3}) return step(from - speed, 'back');`, `  return from + speed * ${(i % 5) + 1};`, '}', '');
  }
  return `${out.slice(0, lines).join('\n')}\n`;
}

/** A long page of a given size in letters. */
export function book(letters: number): string {
  const parts = ['# The long book\n'];
  let size = 0;
  for (let i = 1; size < letters; i++) {
    const part = `\n## Chapter ${i}\n\nThe boat left at ${i % 24}:00 with **${i % 9} people** and *no wind*. Nobody had asked why, and [the log](node:log${i}) says nothing about it. They rowed for an hour, then somebody remembered the engine.\n\n- One thing they forgot\n- Another thing, with \`code ${i}\`\n  - and a smaller one\n\n1. First\n2. Then\n\n> It was written down afterwards.\n${i % 10 === 0 ? '\n| Day | Wind |\n| --- | ---: |\n| Mon | 4 |\n| Tue | 6 |\n' : ''}${i % 7 === 0 ? '\n```js\nconst wind = 4;\n```\n' : ''}`;
    parts.push(part);
    size += part.length;
  }
  return parts.join('');
}

export const CHAT = [
  { who: 'Dana', text: 'Two heavy ones first, then the *small* boat.' },
  { who: 'Sam', text: '[@Dana](node:dana) the key is on **hook 7**\nnot 11, see [Launch brief](node:br13f)' },
  { who: 'Lee', text: 'What I ran:\n```js\nconst wind = await ask("harbor"); // knots\n```\nand `nbk demo` after' },
  { who: 'Dana', text: '- [x] ropes\n- [ ] oars\n\n> We used to write it on the wall\n\nhttps://example.org/tides and ![Harbor calendar](node:c4l)' },
  { who: 'Claude', text: '2 * 3 * 4 is 24, <b>not</b> 26. | a | b |' },
];

/** The brief a week later. */
export const LATER = BRIEF
  .replace('**14 January**', '**21 January**')
  .replace('and who is looking after it', 'and who looks after it')
  .replace('They book by phone today', 'They book *by phone* today')
  .replace('- See who has the boat right now\n', '')
  .replace('3. Everybody else tries to break it', '3. Everybody else tries to break it\n4. We write down what broke')
  .replace('|        210 |', '|        230 |')
  .replace('Payments can wait.', 'Payments come in March. Until then Dana sends the invoices.')
  .replace('> We used to write bookings on the wall. It worked until somebody painted the wall.\n\n', '');
