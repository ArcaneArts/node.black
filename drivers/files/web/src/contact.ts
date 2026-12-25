// What a card says about somebody, in the order people look for it.

interface Labelled { label: string; value: string }

/** As the server gives it. */
export interface Contact {
  name: string;
  nickname: string | null;
  organization: readonly string[];
  title: string | null;
  emails: readonly Labelled[];
  phones: readonly Labelled[];
  links: readonly Labelled[];
  addresses: readonly Labelled[];
  birthday: { year: number | null; month: number; day: number } | null;
  note: string | null;
}

export interface Fact {
  name: string;
  value: string;
  /** The value as a link, in Markdown. */
  link?: string;
}
export interface Card {
  name: string;
  /** Their work, in a line. */
  does: string | undefined;
  facts: readonly Fact[];
}

const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];

/** Only what is an address and nothing more becomes a link. The rest is a
 * stranger's text. */
const MAIL = /^[^\s<>()[\]\\"]+@[^\s<>()[\]\\"]+$/;
const WEB = /^https?:\/\/[^\s<>()[\]\\"]+$/i;

export function cardOf(one: Contact): Card {
  const facts: Fact[] = [];
  const add = (what: string, all: readonly Labelled[], link?: (value: string) => string | undefined) => {
    const seen = new Map<string, number>();
    for (const { label, value } of all) {
      const name = label ? `${what}, ${label}` : what;
      // Two with the same name, such as two numbers at work.
      const times = (seen.get(name) ?? 0) + 1;
      seen.set(name, times);
      const to = link?.(value);
      facts.push({ name: times > 1 ? `${name} ${times}` : name, value, ...(to && { link: `[${value}](${to})` }) });
    }
  };
  add('Mail', one.emails, (value) => (MAIL.test(value) ? `mailto:${value}` : undefined));
  add('Phone', one.phones);
  add('Address', one.addresses);
  add('Web', one.links, (value) => (WEB.test(value) ? value : undefined));
  if (one.nickname) facts.push({ name: 'Called', value: one.nickname });
  const { birthday } = one;
  if (birthday) facts.push({ name: 'Birthday', value: [birthday.day, MONTHS[birthday.month - 1], birthday.year].filter(Boolean).join(' ') });
  if (one.note) facts.push({ name: 'Note', value: one.note });
  // A company is often called like its own card.
  const work = [one.title, ...one.organization].filter((part): part is string => Boolean(part) && part !== one.name);
  return { name: one.name || 'No name', does: work.join(', ') || undefined, facts };
}
