// What somebody typed to search, taken apart into choices and words, and put
// together again. `harbor from:dana has:file` is the word `harbor`, narrowed to
// what is from Dana and comes with a file. The server reads the same words, so
// what is typed here also works on the command line.

/** The things a search can be narrowed by with a choice. Whatever else can be
 * typed stays in the field, such as `to:lee`, `-draft` or `"these words"`. */
export const CHOICES = ['kind', 'from', 'in', 'when', 'has'] as const;
export type Choice = (typeof CHOICES)[number];

export interface Typed {
  /** What is left for the field. */
  words: string;
  /** The choices, each as it is typed: `{ from: 'from:dana', when: 'on:today' }`. */
  on: Readonly<Partial<Record<Choice, string>>>;
}

const KEYS: Readonly<Record<string, Choice>> = {
  from: 'from', by: 'from', kind: 'kind', type: 'kind', in: 'in', has: 'has', on: 'when', after: 'when', since: 'when', before: 'when',
};
/** One thing between two spaces, and the space after it. */
const PART = /((?:-(?=[\p{L}\p{N}"]))?(?:[\p{L}][\p{L}\p{N}_]*:(?!\/\/))?(?:"[^"]*"?|[^\s"]+)?)(\s*)/gu;

/** `from:"Dana Reyes"` is `['from', 'Dana Reyes']`. */
export function partsOf(part: string): [key: string, value: string] | null {
  const at = part.indexOf(':');
  const key = part.slice(0, at).toLowerCase();
  if (at < 1 || !/^\p{L}[\p{L}\p{N}_]*$/u.test(key) || key === 'node') return null;
  return [key, part.slice(at + 1).replace(/^"|"$/g, '')];
}
/** The other way round. */
export const partFor = (key: string, value: string): string => `${key}:${/[\s"]/.test(value) ? `"${value.replaceAll('"', '')}"` : value}`;

function choiceOf(part: string): Choice | null {
  const found = partsOf(part);
  if (!found || found[1] === '') return null;
  const [key, value] = found;
  if (key === 'is') return value.toLowerCase().replace(/s$/, '') === 'comment' ? 'kind' : null;
  const choice = Object.hasOwn(KEYS, key) ? (KEYS[key] ?? null) : null;
  // `on:tuesday` is no day that the server knows, and is looked for as words.
  return choice === 'when' && !/^(\d{4}(-\d{1,2}){0,2}|today|yesterday|tomorrow)$/i.test(value) ? null : choice;
}

/** Takes it apart. While somebody is `typing`, the last word is not finished
 * before there is a space after it. */
export function readTyped(text: string, { typing = false }: { typing?: boolean } = {}): Typed {
  const on: Partial<Record<Choice, string>> = {};
  const words: string[] = [];
  for (const [whole, part = '', space = ''] of text.matchAll(PART)) {
    if (part === '') continue;
    const choice = typing && space === '' ? null : choiceOf(part);
    // Two of the same narrow it twice. The second one stays where it was typed.
    if (choice && on[choice] === undefined) on[choice] = part;
    else words.push(whole);
  }
  return { words: words.join(''), on };
}

/** Puts it together again, always in the same way, so that the same search has
 * the same address. */
export const writeTyped = ({ words, on }: Typed): string => [words.trim().replace(/\s+/g, ' '), ...CHOICES.flatMap((one) => on[one] ?? [])].filter(Boolean).join(' ');
