// Every component an app can use, and what each takes. This one table checks
// what an app hands over, inside the app to help whoever writes it, and again
// outside, where nobody trusts it. The guide lists it too.
//
// Nothing in here may hold an address, HTML, a style or a file. That is what
// keeps an app from loading or sending anything by drawing it.

/** What a value has to be. */
export type Shape =
  | 'text' | 'number' | 'bool'
  /** Milliseconds, or null. */
  | 'moment'
  | 'icon' | 'tint'
  /** The ID of a user. */
  | 'user'
  /** Whatever was filled in. */
  | 'values'
  /** A function of the app. It gets what is in the brackets of the guide. */
  | 'does'
  | { one: readonly string[] }
  | { list: Shape }
  | { of: Props };
export interface Prop {
  is: Shape;
  must?: true;
  /** For the guide, where the name is not enough. */
  about?: string;
}
export type Props = Readonly<Record<string, Prop>>;
export interface Part {
  about: string;
  props: Props;
  /** Whether other things go between its tags. */
  holds?: true;
  /** Only words go between its tags, and what stands in a line with them. */
  words?: true;
}

export const TINTS = ['blue', 'orange', 'teal', 'yellow', 'pink', 'green', 'purple', 'red'] as const;
export const ICONS = ['alert', 'anchor', 'archive', 'bell', 'book', 'box', 'calendar', 'camera', 'car', 'check', 'clock', 'coffee', 'copy', 'edit', 'eye', 'file', 'flag', 'folder', 'heart', 'home', 'key', 'list', 'lock', 'mail', 'map', 'message', 'minus', 'money', 'moon', 'phone', 'play', 'plus', 'refresh', 'sailboat', 'search', 'settings', 'star', 'sun', 'tag', 'tool', 'trash', 'truck', 'undo', 'user', 'users', 'waves', 'x'] as const;

const text = (about?: string): Prop => ({ is: 'text', ...(about && { about }) });
const must = (prop: Prop): Prop => ({ ...prop, must: true });
const bool = (about?: string): Prop => ({ is: 'bool', ...(about && { about }) });
const does = (about: string): Prop => ({ is: 'does', about });
const list = (is: Shape, about?: string): Prop => ({ is: { list: is }, ...(about && { about }) });

const TAGS = list({ of: { name: must(text()), tint: { is: 'tint' } } });
const WHO = list('user', 'IDs of users');
const LABEL = must(text());
const OPTIONS = must(list({ of: { id: must(text()), name: must(text()), note: text(), tint: { is: 'tint' } } }));
/** Something that can be done to a row. */
const ACTS = list({ of: { label: must(text()), icon: { is: 'icon' }, does: must(does('id')), main: bool('a button in the row itself, for the first one that is for that row. The others are behind three dots'), only: list('text', 'IDs of the rows it is for. Left out, all of them'), not: text('why it cannot be done now, the same for every row') } }, 'what can be done to one');

export const PARTS: Readonly<Record<string, Part>> = {
  Headline: { about: 'The one sentence a page is about, large.', props: {}, words: true },
  Text: { about: 'A paragraph.', props: { quiet: bool('for what explains'), small: bool() }, words: true },
  Strong: { about: 'A word that matters inside a Text.', props: {}, words: true },
  Tag: { about: 'A word that sorts a thing.', props: { tint: { is: 'tint' } }, words: true },
  Status: { about: 'What is happening right now, in color.', props: { tone: must({ is: { one: ['quiet', 'moving', 'attention', 'trouble', 'someone'] } }) }, words: true },
  Section: { about: 'A part of the page with a short name.', props: { title: text(), quiet: bool() }, holds: true },
  Beside: { about: 'Two or three parts next to each other.', props: {}, holds: true },
  Tabs: { about: 'Different sides of one thing.', props: { label: LABEL, tabs: must(list({ of: { id: must(text()), name: must(text()), count: { is: 'number' } } })), at: must(text('the ID of the open one')), onGo: must(does('id')) } },
  List: {
    about: 'Any number of rows. With `columns` it is a table.',
    props: {
      label: LABEL,
      rows: must(list({ of: { id: must(text()), name: must(text()), note: text('the second line'), end: text('at the right'), icon: { is: 'icon' }, tint: { is: 'tint' }, user: { is: 'user', about: 'shows their face' }, live: { is: { of: { tone: must({ is: { one: ['quiet', 'moving', 'attention', 'trouble', 'someone'] } }), text: must(text()) } } }, group: text('rows with the same one get it as a heading'), cells: list('text', 'one for each column'), gone: bool('crossed out') } })),
      columns: list({ of: { id: must(text()), name: must(text()) } }),
      onOpen: does('id'), acts: ACTS,
    },
  },
  Board: {
    about: 'Cards in lanes, moved from one to the next.',
    props: {
      label: LABEL,
      lanes: must(list({ of: { id: must(text()), name: must(text()), tint: { is: 'tint' }, cards: must(list({ of: { id: must(text()), name: must(text()), note: text(), who: WHO, tags: TAGS } })) } })),
      onMove: does('id, lane'), onOpen: does('id'), acts: ACTS,
    },
  },
  Checklist: { about: 'Things to tick off.', props: { label: LABEL, items: must(list({ of: { id: must(text()), name: must(text()), done: must(bool()) } })), onTick: does('id, done') } },
  Facts: { about: 'What is known about a thing.', props: { facts: must(list({ of: { name: must(text()), value: must(text()) } })) } },
  Figure: { about: 'A number that matters by itself. Up to four, in a Beside.', props: { name: must(text()), value: must(text()), note: text() } },
  Trend: { about: 'How one number went over time.', props: { name: must(text()), points: must(list({ of: { at: must({ is: 'moment' }), value: must({ is: 'number' }) } })) } },
  People: { about: 'Users, by face and name.', props: { who: must(WHO) } },
  Act: { about: 'A button.', props: { label: must(text('one or two words')), does: must(does('')), main: bool('the one thing people came for'), icon: { is: 'icon' }, plain: bool('inside a line'), not: text('why it cannot be done now') } },
  ActRow: { about: 'Buttons beside each other.', props: {}, holds: true },
  Form: {
    about: 'Asks for several things. `onSave` may return what is wrong, by field, to keep it open.',
    props: {
      fields: must(list({ of: { id: must(text()), name: must(text()), holds: must({ is: { one: ['text', 'number', 'bool', 'date', 'time', 'user', 'users', 'choice', 'choices'] }, about: 'a date is 2026-12-24, a time is in milliseconds' }), required: bool(), long: bool('several lines'), help: text(), unit: text(), options: list({ of: { id: must(text()), name: must(text()) } }, 'for choice and choices') } })),
      start: { is: 'values', about: 'what is filled in already, by field' },
      does: must(text('the words on the button')),
      onSave: must(does('values')), onCancel: does(''),
    },
  },
  Switch: { about: 'One thing that is on or off.', props: { name: must(text()), note: text(), on: must(bool()), onSwitch: must(does('on')), not: text() } },
  OneOf: { about: 'One of several.', props: { label: LABEL, options: OPTIONS, value: text(), onPick: must(does('id')) } },
  PickDay: { about: 'A day.', props: { label: LABEL, value: text('2026-12-24'), onPick: must(does('day')) } },
  Find: { about: 'A search field over a list.', props: { label: LABEL, value: must(text()), onFind: must(does('text')) } },
  Dialog: { about: 'Something short over the page: `{open && <Dialog title="Book" onClose={() => setOpen(false)}>…</Dialog>}`.', props: { title: must(text()), onClose: must(does('')) }, holds: true },
  Nothing: { about: 'In place of a list with nothing in it.', props: { title: must(text()) }, holds: true },
  Strip: { about: 'One line about something that is wrong or needed.', props: { title: text(), tone: { is: { one: ['attention', 'trouble', 'quiet'] } } }, words: true },
  Loading: { about: 'While there is nothing to show yet.', props: {} },
};

/** From React. */
export const REACT = ['useState', 'useEffect', 'useMemo', 'useCallback', 'useRef', 'useReducer', 'Fragment'] as const;
/** Ours. The guide says what each does. */
export const OURS = ['useRows', 'useEvents', 'useRecords', 'useText', 'useInside', 'usePeople', 'useMe', 'act', 'say', 'today', 'day', 'clock'] as const;
/** Everything an app finds without importing it. */
export const NAMES: readonly string[] = [...Object.keys(PARTS), ...REACT, ...OURS];

/** Whatever is longer is cut, and nobody could read that much. */
const LONG = 20_000;
const MANY = 5_000;

/** How a function of the app is written on its way out. */
export interface Fn {
  fn: string;
}
const isFn = (value: unknown): value is Fn => typeof value === 'object' && value !== null && Object.keys(value).length === 1 && typeof (value as Fn).fn === 'string';

/** Why a value is not what it has to be, or nothing. With what it is about in
 * front, such as `rows[2].name`. */
export function wrongWith(is: Shape, value: unknown, at: string): string | undefined {
  if (typeof is === 'object') {
    if ('one' in is) return typeof value === 'string' && is.one.includes(value) ? undefined : `${at} has to be one of ${is.one.join(', ')}`;
    if ('list' in is) {
      if (!Array.isArray(value)) return `${at} has to be a list`;
      if (value.length > MANY) return `${at} has more than ${MANY} things in it`;
      for (const [i, one] of value.entries()) {
        const wrong = wrongWith(is.list, one, `${at}[${i}]`);
        if (wrong) return wrong;
      }
      return undefined;
    }
    if (typeof value !== 'object' || value === null || Array.isArray(value)) return `${at} has to be an object with ${Object.keys(is.of).join(', ')}`;
    return wrongProps(is.of, value as Record<string, unknown>, `${at}.`);
  }
  switch (is) {
    case 'text': case 'user': return typeof value === 'string' || typeof value === 'number' ? undefined : `${at} has to be text`;
    case 'number': return typeof value === 'number' && Number.isFinite(value) ? undefined : `${at} has to be a number`;
    case 'bool': return typeof value === 'boolean' ? undefined : `${at} has to be true or false`;
    case 'moment': return typeof value === 'number' && Number.isFinite(value) ? undefined : `${at} has to be a time in milliseconds`;
    case 'icon': return typeof value === 'string' && (ICONS as readonly string[]).includes(value) ? undefined : `${at} has to be one of ${ICONS.join(', ')}`;
    case 'tint': return typeof value === 'string' && (TINTS as readonly string[]).includes(value) ? undefined : `${at} has to be one of ${TINTS.join(', ')}`;
    case 'does': return typeof value === 'function' || isFn(value) ? undefined : `${at} has to be a function`;
    case 'values': return typeof value === 'object' && value !== null && !Array.isArray(value) ? undefined : `${at} has to be an object`;
  }
}

export function wrongProps(props: Props, given: Readonly<Record<string, unknown>>, before = ''): string | undefined {
  for (const [name, value] of Object.entries(given)) {
    if (value === undefined || value === null || name === 'children' || (before && name === 'key')) continue;
    if (!Object.hasOwn(props, name)) {
      const all = Object.keys(props);
      return `${before}${name} means nothing here. ${all.length > 0 ? `There ${all.length === 1 ? 'is' : 'are'} ${all.join(', ')}` : 'It takes nothing'}`;
    }
    const wrong = wrongWith((props[name] as Prop).is, value, `${before}${name}`);
    if (wrong) return wrong;
  }
  const missing = Object.entries(props).find(([name, prop]) => prop.must && (given[name] === undefined || given[name] === null));
  return missing && `${before}${missing[0]} is missing`;
}

/** Only what the table allows, copied piece by piece. This is what the frame
 * draws, whatever the other side sent. A function becomes one of ours, made by
 * `fn`. What does not fit is left out. */
export function cleaned(is: Shape, value: unknown, fn: (id: string) => unknown): unknown {
  if (value === undefined || value === null) return undefined;
  if (typeof is === 'object') {
    if ('one' in is) return wrongWith(is, value, '') ? undefined : value;
    if ('list' in is) return Array.isArray(value) ? value.slice(0, MANY).map((one) => cleaned(is.list, one, fn)).filter((one) => one !== undefined) : undefined;
    return cleanedProps(is.of, value, fn);
  }
  switch (is) {
    case 'text': case 'user': return typeof value === 'string' || typeof value === 'number' ? String(value).slice(0, LONG) : undefined;
    case 'does': return isFn(value) ? fn(value.fn) : undefined;
    case 'values': return typeof value === 'object' && !Array.isArray(value) ? Object.fromEntries(Object.entries(value).filter(([, one]) => simple(one))) : undefined;
    default: return wrongWith(is, value, '') ? undefined : value;
  }
}
const simple = (value: unknown): boolean => ['string', 'number', 'boolean'].includes(typeof value) || (Array.isArray(value) && value.every((one) => typeof one === 'string'));

/** Undefined if something that has to be there is missing. */
export function cleanedProps(props: Props, given: unknown, fn: (id: string) => unknown): Record<string, unknown> | undefined {
  if (typeof given !== 'object' || given === null) return undefined;
  const out: Record<string, unknown> = {};
  for (const [name, prop] of Object.entries(props)) {
    const value = Object.hasOwn(given, name) ? cleaned(prop.is, (given as Record<string, unknown>)[name], fn) : undefined;
    if (value !== undefined) out[name] = value;
    else if (prop.must) return undefined;
  }
  return out;
}
