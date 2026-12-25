// The start of an answer, made on this device. The driver makes the same, and
// is asked whenever it can be. This is for when there is no connection.

import { type Letter, NO_SUBJECT, personOf } from './model.ts';

const plain = (written: string): string => personOf(written).address.toLowerCase();

/** The fields of the draft. `own` is every address this inbox writes from. */
export function answerHere(letter: Letter, how: 'reply' | 'all' | 'forward', own: readonly { address: string; signature: string }[]): Record<string, unknown> {
  const received = [...letter.to, ...letter.cc];
  const mine = own.map((one) => one.address.toLowerCase());
  // From the address it was sent to.
  const from = (letter.mine ? [letter.from] : received).flatMap((to) => own.find((one) => one.address.toLowerCase() === plain(to)) ?? [])[0];
  const signature = (from ?? own[0])?.signature ?? '';
  const sender = letter.name === letter.from ? letter.from : `${letter.name} <${letter.from}>`;
  const seen = new Set<string>();
  const once = (all: readonly string[], ownToo: boolean) => all.filter((one) => {
    const address = plain(one);
    if (address === '' || seen.has(address) || (!ownToo && mine.includes(address))) return false;
    seen.add(address);
    return true;
  });
  const to = how === 'forward' ? [] : once(letter.mine ? letter.to : letter.replyTo.length > 0 ? letter.replyTo : [sender], true);
  const cc = how === 'all' ? once(received, false) : [];
  const mark = how === 'forward' ? 'Fwd:' : 'Re:';
  const subject = letter.subject === NO_SUBJECT ? '' : letter.subject;
  return {
    answers: letter.id, how, quote: true, to, cc, ...(from && { from: from.address }), ...(signature && { text: `\n\n${signature}` }),
    subject: subject.slice(0, mark.length).toLowerCase() === mark.toLowerCase() ? subject : `${mark} ${subject}`.trim(),
  };
}
