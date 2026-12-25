// What a search can be narrowed by, as choices. Each one is also something that
// can be typed, and the two are always the same.

import { useAsk, useClient, useList } from '@node-black/client';
import { Dialog, type Filter, type FilterOption, Month, PickPerson, show, useWords } from '@node-black/ui';
import { FolderSearch } from 'lucide-react';
import { useMemo } from 'react';
import { pickFolder } from '../places.tsx';
import { useKinds, useMe, useSetup } from '../setup.tsx';
import { type Choice, partFor, partsOf, type Typed } from './typed.ts';

const DAY = 86_400_000;
const HAS: Readonly<Record<string, string>> = { file: 'A file', link: 'A link', picture: 'A picture' };
/** So many people fit in a menu. */
const FEW = 12;

const capital = (text: string) => text.slice(0, 1).toUpperCase() + text.slice(1);

export interface Narrowed {
  on: Typed['on'];
  /** The folder that was chosen, by its ref, so that it can be renamed. */
  under: { ref: string; name: string } | null;
}

/** The filters for `Find`, and what is on, by the ID of each. A page of one kind
 * of thing takes the ones it needs by their `id`. */
export function useChoices({ on, under }: Narrowed, change: (to: { on?: Typed['on']; under?: string | null }) => void, { kinds: hasKinds = true }: { kinds?: boolean } = {}): { filters: readonly Filter[]; chosen: Readonly<Record<string, string>> } {
  const client = useClient();
  const { drivers } = useSetup();
  const { leadOf, nameOf } = useKinds();
  const me = useMe();
  const { data: manifests } = useAsk('kinds', {});
  const { items: users } = useList('avatars', {});
  const words = useWords();
  return useMemo(() => {
    const set = (choice: Choice, part: string) => change({ on: { ...on, [choice]: part }, ...(choice === 'in' && { under: null }) });
    const value = (choice: Choice) => partsOf(on[choice] ?? '')?.[1] ?? '';
    /** What was typed is one of the options as well, whatever it is. */
    const withTyped = (choice: Choice, options: readonly FilterOption[], name: () => string): readonly FilterOption[] => {
      const part = on[choice];
      return part === undefined || options.some((one) => one.id === part) ? options : [{ id: part, name: name() }, ...options];
    };

    const icons = new Map(drivers.flatMap((one) => Object.entries(one.kinds).map(([id, kind]) => [id, kind.icon] as const)));
    const kinds = (manifests ?? []).flatMap((one) => one.kinds).filter((one) => !one.tucked && icons.has(one.id));
    const kindName = (id: string) => (id === 'user' ? 'Person' : nameOf({ kind: id, name: '', link: null }));
    const kind = withTyped('kind', [...kinds.map((one) => ({ id: partFor('kind', one.id), name: kindName(one.id), icon: icons.get(one.id) })), { id: 'is:comment', name: 'Comment' }], () => {
      const typed = value('kind').toLowerCase();
      const known = kinds.find((one) => one.id.startsWith(typed));
      return on.kind?.toLowerCase().startsWith('is:') ? 'Comment' : known ? kindName(known.id) : capital(typed);
    });

    const sorted = [...users].sort((a, b) => Number(b.id === client.me) - Number(a.id === client.me) || a.name.localeCompare(b.name));
    const person = (one: { id: string; name: string; handle: string }): FilterOption => ({ id: partFor('from', one.handle), name: one.id === client.me ? `${one.name}, you` : one.name });
    const others: FilterOption = { id: 'somebody', name: 'Somebody else', does: () => { show((close) => (
      <Dialog title="From" onClose={close}>
        <PickPerson label="Person" people={sorted.map((one) => one.id)} value={[]} onPick={([id]) => { const one = users.find((each) => each.id === id); if (one) set('from', partFor('from', one.handle)); close(); }} />
      </Dialog>
    )); } };
    const from = withTyped('from', sorted.length > FEW ? [...sorted.slice(0, FEW - 2).map(person), others] : sorted.map(person), () => users.find((one) => one.handle.toLowerCase() === value('from').toLowerCase())?.name ?? value('from'));

    const elsewhere: FilterOption = { id: 'elsewhere', name: under || on.in ? 'Another folder' : 'Pick a folder', icon: FolderSearch, does: () => pickFolder({ client, node: null, leadOf, top: under?.ref ?? me?.top.ref, title: 'Search in a folder', does: 'Search here', reads: true, onPick: (to) => change({ under: to.ref }) }) };
    const places = under ? [{ id: under.ref, name: under.name }, elsewhere] : withTyped('in', [elsewhere], () => value('in'));

    const today = words.midnight(client.now());
    const since = (days: number) => `after:${words.date(today - days * DAY + DAY / 2)}`;
    const pick = (key: 'after' | 'before', title: string) => () => { show((close) => (
      <Dialog title={title} onClose={close}>
        <Month value={null} onPick={(day) => { set('when', `${key}:${words.date(day + DAY / 2)}`); close(); }} />
      </Dialog>
    )); };
    const when = withTyped('when', [
      { id: 'on:today', name: 'Today' }, { id: 'on:yesterday', name: 'Yesterday' }, { id: since(7), name: 'The last 7 days' }, { id: since(30), name: 'The last 30 days' }, { id: `after:${words.date(today + DAY / 2).slice(0, 4)}`, name: 'This year' },
      { id: 'since', name: 'Since a day', does: pick('after', 'Since') }, { id: 'before', name: 'Before a day', does: pick('before', 'Before') },
    ], () => {
      const [key = '', day = ''] = partsOf(on.when ?? '') ?? [];
      const at = words.fromDate(day);
      const said = at === null ? day : words.day(at);
      return key === 'on' ? capital(said) : `${key === 'before' ? 'Before' : 'Since'} ${said}`;
    });
    const has = withTyped('has', Object.entries(HAS).map(([id, name]) => ({ id: partFor('has', id), name })), () => HAS[value('has').toLowerCase().replace(/s$/, '')] ?? value('has'));

    return {
      filters: [...(hasKinds || on.kind ? [{ id: 'kind', name: 'Kind', options: kind }] : []), { id: 'from', name: 'From', options: from }, { id: 'in', name: 'In', options: places }, { id: 'when', name: 'When', options: when }, { id: 'has', name: 'Has', options: has }],
      chosen: { ...on, ...(under && { in: under.ref }) } as Readonly<Record<string, string>>,
    };
  }, [client, drivers, leadOf, nameOf, me?.top.ref, manifests, users, words, on, under?.ref, under?.name, change, hasKinds]);
}
