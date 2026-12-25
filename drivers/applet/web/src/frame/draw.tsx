// Draws what an app sent, with our components. The app is on the other side of a
// message and may have sent anything at all. So nothing it sent is used as it
// is: `cleanedProps` copies what the table in `parts.ts` allows, and everything
// here is made from that copy.

import { Act, ActRow, type Acts, Beside, Board, Browse, Checklist, Dialog, Facts, type Field, Figure, Find, Form, Headline, List, Loading, Nothing, OneOf, People, PickOne, PickTime, Section, Status, Strip, Strong, Switch, Tabs, Tag, Text, type Tint, type Tone, Trend, type Values } from '@node-black/ui';
import { Fragment, type ReactNode } from 'react';
import { cleanedProps, type ICONS, PARTS } from '../kit/parts.ts';
import { SHAPES } from './icons.ts';

/** Calls a function of the app. What comes back is what a form may need. */
export type Press = (fn: string, given: readonly unknown[]) => Promise<Readonly<Record<string, string>> | undefined>;

type Does = (...given: unknown[]) => Promise<Readonly<Record<string, string>> | undefined>;
type IconName = (typeof ICONS)[number];
interface ActOut { label: string; icon?: IconName; does: Does; main?: boolean; only?: string[]; not?: string }
interface RowOut { id: string; name: string; note?: string; end?: string; icon?: IconName; tint?: Tint; user?: string; live?: { tone: Tone; text: string }; group?: string; cells?: string[]; gone?: boolean }
interface CardOut { id: string; name: string; note?: string; who?: string[]; tags?: { name: string; tint?: Tint }[] }
interface FieldOut { id: string; name: string; holds: 'text' | 'number' | 'bool' | 'date' | 'time' | 'user' | 'users' | 'choice' | 'choices'; required?: boolean; long?: boolean; help?: string; unit?: string; options?: { id: string; name: string }[] }
interface OptionOut { id: string; name: string; note?: string; tint?: Tint }

/** How deep parts may be in each other. */
const DEEPEST = 40;
/** From here on a list is drawn piece by piece. */
const MANY = 30;

const iconOf = (name: IconName | undefined) => (name ? { icon: SHAPES[name] } : {});
const run = (does: Does | undefined, ...given: unknown[]): void => { void does?.(...given); };

const isFor = (act: ActOut, id: string): boolean => act.only === undefined || act.only.includes(id);
/** The one that is a button in the row. */
const mainOf = (all: readonly ActOut[] | undefined, id: string): ActOut | undefined => all?.find((one) => one.main && isFor(one, id));

/** `inRow` is whether there are buttons in the rows, which are not in the menu again. */
function actsOf(all: readonly ActOut[] | undefined, inRow = false): Acts<{ id: string }> {
  return (all ?? []).map((one, i) => ({ id: `app.${i}`, fits: (on: { id: string }) => isFor(one, on.id) && !(inRow && mainOf(all, on.id) === one), label: one.label, ...iconOf(one.icon), ...(one.not && { not: () => one.not }), does: (on: { id: string }) => run(one.does, on.id) }));
}

function rowOf(row: RowOut) {
  return { id: row.id, name: row.name, note: row.note, live: row.live, gone: row.gone, ...(row.user ? { face: row.user } : row.icon ? { icon: SHAPES[row.icon], ...(row.tint && { tint: row.tint }) } : {}) };
}

/** What stands at the end of a row, with the one thing that takes one press. */
function End({ row, act }: { row: RowOut; act: ActOut | undefined }) {
  if (!act) return row.end;
  return <>{row.end !== undefined && <Text quiet small>{row.end}</Text>}<Act do={{ label: act.label, ...iconOf(act.icon), ...(act.not && { not: () => act.not as string }), does: () => run(act.does, row.id) }} /></>;
}

function Rows({ label, rows, columns, onOpen, acts }: { label: string; rows: RowOut[]; columns?: { id: string; name: string }[]; onOpen?: Does; acts?: ActOut[] }) {
  const main = acts?.some((one) => one.main) ?? false;
  if (rows.length === 0) return null;
  if (!columns && rows.length <= MANY && rows.every((one) => one.group === undefined)) {
    return <List label={label} rows={rows.map((one) => ({ ...rowOf(one), ...((mainOf(acts, one.id) || one.end !== undefined) && { end: <End row={one} act={mainOf(acts, one.id)} /> }) }))} acts={actsOf(acts, true)} few={MANY} {...(onOpen && { onOpen: (row: { id: string }) => run(onOpen, row.id) })} />;
  }
  const shown = columns ?? (rows.some((one) => one.end !== undefined) ? [{ id: 'end', name: '' }] : []);
  return (
    <Browse
      label={label} things={rows} acts={actsOf(acts)} onOpen={(row) => run(onOpen, row.id)}
      // Where there is no room for columns, what is in them is the second line.
      draw={(row) => ({ ...rowOf(row), note: row.note ?? (columns ? row.cells?.filter(Boolean).join(', ') : row.end) })}
      columns={[
        ...shown.map((one, i) => ({ id: one.id, name: one.name, of: (row: RowOut) => (columns ? row.cells?.[i] : row.end) ?? '', matters: shown.length - i })),
        // Where there is no room for it, it is behind the three dots like the others.
        ...(main ? [{ id: 'app.main', name: '', of: (row: RowOut) => <End row={{ id: row.id, name: row.name }} act={mainOf(acts, row.id)} />, matters: shown.length + 1 }] : []),
      ]}
      {...(rows.some((one) => one.group !== undefined) && { group: (row: RowOut) => row.group ?? '' })}
    />
  );
}

const HOLDS = { text: 'text', number: 'number', bool: 'bool', date: 'date', time: 'time', user: 'user', users: { many: 'user' } } as const;
function fieldOf(one: FieldOut, people: readonly string[]): Field {
  const { id, name, required, long, help, unit, options = [] } = one;
  const ids = options.map((each) => each.id);
  const holds = one.holds === 'choice' ? { one_of: ids } : one.holds === 'choices' ? { many: { one_of: ids } } : HOLDS[one.holds];
  return { id, name, holds, required, long, help, unit, people, options: Object.fromEntries(options.map((each) => [each.id, { name: each.name }])) };
}

/** Midday, so that no change of the clocks moves it to another day. */
const momentOf = (day: string | undefined): number | null => {
  const [year, month, date] = /^\d{4}-\d\d-\d\d$/.test(day ?? '') ? (day as string).split('-').map(Number) : [];
  return year === undefined ? null : new Date(year, (month as number) - 1, date, 12).getTime();
};
const dayOf = (at: number): string => {
  const date = new Date(at);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
};

export function Drawn({ tree, press, people, deep = 0 }: { tree: unknown; press: Press; people: readonly string[]; deep?: number }): ReactNode {
  if (!Array.isArray(tree) || deep > DEEPEST) return null;
  return tree.map((one: unknown, i) => {
    if (typeof one === 'string') return one;
    if (typeof one !== 'object' || one === null) return null;
    const { id, part, props, inside } = one as Record<string, unknown>;
    if (typeof part !== 'string' || !Object.hasOwn(PARTS, part)) return null;
    const known = PARTS[part]!;
    const clean = cleanedProps(known.props, props, (fn) => (...given: unknown[]) => press(fn, given));
    if (!clean) return null;
    const children = known.holds || known.words ? <Drawn tree={inside} press={press} people={people} deep={deep + 1} /> : null;
    return <Fragment key={typeof id === 'number' ? id : `at ${i}`}>{one_(part, clean, children, people)}</Fragment>;
  });
}

function one_(part: string, clean: Record<string, unknown>, children: ReactNode, people: readonly string[]): ReactNode {
  // The table says what is in it, and `cleanedProps` kept to the table.
  const p = clean as any;
  switch (part) {
    case 'Headline': return <Headline>{children}</Headline>;
    case 'Text': return <Text quiet={p.quiet === true} small={p.small === true}>{children}</Text>;
    case 'Strong': return <Strong>{children}</Strong>;
    case 'Tag': return <Tag {...(p.tint && { tint: p.tint as Tint })}>{children}</Tag>;
    case 'Status': return <Words of={children}>{(text) => <Status live={{ tone: p.tone as Tone, text }} />}</Words>;
    case 'Section': return <Section quiet={p.quiet === true} {...(p.title !== undefined && { title: p.title as string })}>{children}</Section>;
    case 'Beside': return <Beside>{children}</Beside>;
    case 'Tabs': return <Tabs label={p.label} tabs={p.tabs} at={p.at} onGo={(to) => run(p.onGo, to)} />;
    case 'List': return <Rows label={p.label} rows={p.rows} columns={p.columns} onOpen={p.onOpen} acts={p.acts} />;
    case 'Board': return (
      <Board
        label={p.label} lanes={p.lanes} acts={actsOf(p.acts)} draw={(card: CardOut) => ({ id: card.id, name: card.name, note: card.note, who: card.who, ...(card.tags && { tags: card.tags }) })}
        onOpen={(card) => run(p.onOpen, card.id)} {...(p.onMove && { onMove: (card: CardOut, lane: string) => run(p.onMove, card.id, lane) })}
      />
    );
    case 'Checklist': return <Checklist label={p.label} items={p.items as { id: string; name: string; done: boolean }[]} {...(p.onTick && { onTick: (item: { id: string }, done: boolean) => run(p.onTick, item.id, done) })} />;
    case 'Facts': return <Facts facts={p.facts} />;
    case 'Figure': return <Figure name={p.name} value={p.value} {...(p.note !== undefined && { note: p.note as string })} />;
    case 'Trend': return <Trend name={p.name} points={p.points} />;
    case 'People': return <People who={p.who} none="Nobody" />;
    case 'Act': return <Act main={p.main === true} plain={p.plain === true} do={{ label: p.label, ...iconOf(p.icon), ...(p.not && { not: () => p.not as string }), does: () => run(p.does as Does) }} />;
    case 'ActRow': return <ActRow>{children}</ActRow>;
    case 'Form': return (
      <Form
        fields={(p.fields as FieldOut[]).map((one) => fieldOf(one, people))} start={(p.start ?? {}) as Values} does={p.does}
        onSave={(values: Values) => (p.onSave as Does)(Object.fromEntries(Object.entries(values).filter(([, one]) => one !== undefined && !(one instanceof File))))}
        {...(p.onCancel && { onCancel: () => run(p.onCancel) })}
      />
    );
    case 'Switch': return <Switch name={p.name} on={p.on} onSwitch={(on: boolean) => run(p.onSwitch, on)} {...(p.note !== undefined && { note: p.note as string })} {...(p.not !== undefined && { not: p.not as string })} />;
    case 'OneOf': {
      const [options, value] = [p.options as OptionOut[], (p.value ?? null) as string | null];
      if (options.length > 5) return <PickOne label={p.label} options={options} value={value} onPick={(id) => id !== null && run(p.onPick, id)} />;
      return <OneOf label={p.label} options={options.map(({ id, name, note }) => ({ id, name, ...(note !== undefined && { note }) }))} value={value} onPick={(id) => run(p.onPick, id)} />;
    }
    case 'PickDay': return <PickTime label={p.label} value={momentOf(p.value)} onPick={(at) => at !== null && run(p.onPick, dayOf(at))} />;
    case 'Find': return <Find label={p.label} value={p.value} onFind={(text) => run(p.onFind, text)} />;
    case 'Dialog': return <Dialog title={p.title} stays onClose={() => run(p.onClose)}>{children}</Dialog>;
    case 'Nothing': return <Nothing title={p.title}>{children}</Nothing>;
    case 'Strip': return <Strip tone={p.tone ?? 'attention'} {...(p.title !== undefined && { title: p.title as string })}>{children}</Strip>;
    case 'Loading': return <Loading />;
    default: return null;
  }
}

/** For a component that takes its words as text. */
function Words({ of, children }: { of: ReactNode; children: (text: string) => ReactNode }) {
  const tree = (of as { props?: { tree?: unknown } } | null)?.props?.tree;
  return children(Array.isArray(tree) ? tree.filter((one) => typeof one === 'string').join('') : '');
}
