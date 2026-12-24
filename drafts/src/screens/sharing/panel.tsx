import { ChevronDown, ChevronRight, Clock, Diamond, FolderDot, FolderUp, Lock, Plus, UserRoundPlus, X } from 'lucide-react';
import { type KeyboardEvent, type ReactNode, type RefObject, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { user } from '../../data/people.ts';
import { ago, clock } from '../../data/time.ts';
import type { Item, Level, Share, User } from '../../data/types.ts';
import { Face, Faces } from '../../shared/marks.tsx';
import { usePlace } from '../../shared/router.ts';
import { above, find as node, get, isLimited, RANK, sharesOn } from '../../shared/store.ts';
import { type Access, called, connects, ends, type Entry, first, LEVEL, names, soon } from './access.ts';
import { Command, Connects, Extras, Levels, Why } from './choices.tsx';
import { type Asked, ASKED, everyone, OFF } from './people.ts';
import type { Change } from './sharing.tsx';

/** More than this in one group and the rest waits behind a button, so the end
 * of the list is never far away. */
const FEW = 8;

interface PanelProps {
  item: Item;
  me: string;
  access: Access;
  admin: boolean;
  field: RefObject<HTMLInputElement | null>;
  changes: ReadonlyMap<string, Change>;
  start: { who?: string | null; find?: string | null };
  onChange: (who: string, next: Share | null) => void;
  onLimit: (on: boolean) => void;
  /** Shows the list of a folder above. */
  onGo: (to: string) => void;
  /** Leaves for someone's own page. */
  onPerson: (who: string) => void;
}

export function Panel({ item, me, access, admin, field, changes, start, onChange, onLimit, onGo, onPerson }: PanelProps) {
  const { shows } = usePlace();
  const pretend = shows.get('case') ?? '';
  const offline = pretend === 'offline';
  const edits = admin && !offline;
  const { entries, out } = access;
  const known = new Set(entries.map((one) => one.who));

  const [find, setFind] = useState(start.find ?? '');
  const [open, setOpen] = useState(start.who && known.has(start.who) ? start.who : null);
  const [draft, setDraft] = useState(start.who && !known.has(start.who) ? start.who : null);
  const [whole, setWhole] = useState<ReadonlySet<string>>(new Set());
  const [no, setNo] = useState<ReadonlySet<string>>(new Set());
  const [said, setSaid] = useState('');
  const box = useRef<HTMLDivElement>(null);
  /** What gets focus once it has been drawn. */
  const next = useRef<string | null>(draft ? '[role=radio][aria-checked=true]' : null);

  useEffect(() => {
    if (!next.current) return;
    box.current?.querySelector<HTMLElement>(next.current)?.focus();
    next.current = null;
  });
  const rowOf = (who: string) => `[data-who="${who}"] .sh-row`;

  // Escape takes one step back before it closes the dialog.
  const step = useRef<(() => void) | null>(null);
  step.current = draft ? () => leaveDraft() : find ? () => setFind('') : open ? () => { next.current = rowOf(open); setOpen(null); } : null;
  useEffect(() => {
    const back = (e: globalThis.KeyboardEvent) => {
      if (e.key !== 'Escape' || !step.current) return;
      e.stopPropagation();
      step.current();
    };
    addEventListener('keydown', back, true);
    return () => removeEventListener('keydown', back, true);
  }, []);

  useSettle(box);

  if (pretend === 'loading') return <Loading />;

  const leaveDraft = () => {
    setDraft(null);
    if (asked.some((one) => one.who === draft)) next.current = rowOf(draft ?? '');
    else setTimeout(() => field.current?.focus());
  };
  const pick = (who: string) => {
    if (known.has(who)) {
      setFind('');
      setOpen(who === open && !find ? null : who);
      if (find) next.current = rowOf(who);
    } else {
      setDraft(who);
      next.current = '[role=radio][aria-checked=true]';
    }
  };
  const changeOf = (who: string) => changes.get(`${item.id}|${who}`);
  const undo = (who: string) => {
    const was = changeOf(who);
    if (!was) return;
    onChange(who, was.was);
    setSaid(`Undone for ${user(who).name}`);
    if (was.was) next.current = rowOf(who);
    else setTimeout(() => field.current?.focus());
  };
  const asked = edits ? (ASKED[pretend] ?? []).filter((one) => !known.has(one.who)) : [];
  const inside = new Set(entries.map((one) => one.who));

  if (draft && edits) {
    const kept = out.find((one) => one.who === draft);
    const ask = asked.find((one) => one.who === draft);
    return (
      <div className="sh" ref={box}>
        <Draft
          item={item}
          who={draft}
          open={inside}
          ask={ask}
          note={ask ? <Wants ask={ask} /> : kept ? `Kept out. Has ${LEVEL[kept.level]} on ${get(kept.on).name}.` : `Cannot open ${called(item)} yet`}
          onCancel={leaveDraft}
          onShare={(share) => {
            onChange(draft, { on: item.id, who: draft, ...share });
            setSaid(`${user(draft).name} now has ${LEVEL[share.level]}`);
            next.current = rowOf(draft);
            setFind('');
            setDraft(null);
          }}
        />
      </div>
    );
  }

  // The groups, nearest first.
  const removed: Entry[] = [...changes.values()]
    .filter((one) => one.on === item.id && one.was && !known.has(one.who) && !out.some((other) => other.who === one.who))
    .flatMap(({ who, was }) => (was ? [{ who, here: undefined, above: undefined, best: was, owner: false }] : []));
  const given = [...entries.filter((one) => one.owner || one.best.on === item.id), ...removed];
  const places = above(item.id).slice(0, -1).toReversed()
    .map((place) => ({ place, from: entries.filter((one) => !one.owner && one.best.on === place.id) }))
    .filter(({ from }) => from.length > 0);
  const personal = item.kind === 'person' || item.kind === 'avatar';
  const inherits = item.parent !== null && !personal;
  const limited = isLimited(item.id);
  const parent = get(item.parent ?? 'root');

  /** Whoever was just added comes first, then Admins, then anything unusual,
   * because a long list only shows its first few. Changing a level does not
   * move a row. */
  const weigh = (one: Entry): number => {
    const change = changeOf(one.who);
    if (one.owner || (change && !change.was)) return -10;
    const share = change?.was ?? one.best;
    if (share.level === 'admin') return -4;
    return -RANK[share.level] - (share.until || share.onlyThis || user(one.who).is === 'avatar' ? 2 : 0);
  };
  const sorted = (all: Entry[]) => all.toSorted((a, b) => weigh(a) - weigh(b) || user(a.who).name.localeCompare(user(b.who).name));

  const row = (one: Entry, from = false): ReactNode => {
    const { who, best } = one;
    const change = changeOf(who);
    const gone = !known.has(who);
    const avatar = user(who).is === 'avatar';
    const note = gone ? 'Removed' : change ? wasText(change.was, one) : one.owner ? `This is ${who === me ? 'your' : 'their'} own folder`
      : edits && open === who && !find ? null : avatar ? connectNote(who, inside) : from ? `From ${get(best.on).name}` : null;
    return (
      <Row
        key={who}
        who={who}
        you={who === me}
        note={note}
        marks={gone ? null : <Marks share={best} />}
        level={gone ? '' : LEVEL[best.level]}
        dim={gone}
        opens={edits && !one.owner && !gone}
        link={!edits && node(`u-${who}`) ? () => onPerson(who) : undefined}
        open={edits && open === who && !find}
        onPress={() => pick(who)}
        onUndo={change && edits ? () => undo(who) : undefined}
      >
        {() => (
          <Card
            item={item} entry={one} me={me} entries={entries} open={inside} limited={limited}
            onChange={(share) => {
              onChange(who, share);
              setSaid(share ? `${user(who).name} now has ${LEVEL[share.level]}` : `Removed ${user(who).name}`);
              if (share || one.above) return;
              setOpen(null);
              next.current = `[data-who="${who}"] .sh-undo`;
            }}
            onLimit={() => { onLimit(true); setOpen(null); next.current = '.sh-seam input'; }}
            onGo={onGo}
            onPerson={node(`u-${who}`) ? () => onPerson(who) : undefined}
          />
        )}
      </Row>
    );
  };

  const group = (key: string, head: ReactNode, rows: { who: string; draw: () => ReactNode }[]) => {
    if (rows.length === 0) return [];
    const all = whole.has(key) || rows.length <= FEW + 2;
    const shown = all ? rows : rows.filter((one, i) => i < FEW || one.who === open || changeOf(one.who));
    return [
      head && <h3 key={`head-${key}`} data-who={`head-${key}`} className="sh-head">{head}{rows.length > FEW + 2 && <small>{rows.length}</small>}</h3>,
      ...shown.map((one) => one.draw()),
      shown.length < rows.length && (
        <button key={`more-${key}`} data-who={`more-${key}`} type="button" className="sh-all" onClick={() => setWhole(new Set(whole).add(key))}>
          <ChevronDown size={16} aria-hidden />Show all {rows.length}
        </button>
      ),
    ];
  };
  const drawn = (all: Entry[]) => sorted(all).map((one) => ({ who: one.who, draw: () => row(one) }));
  const sees = (place: string) => sharesOn(place).some((one) => one.who === me);

  const runs = sharesOn('root').filter((one) => one.level === 'admin').map((one) => one.who);

  const lines = find ? results() : [
    ...group('asked', 'Asked for access', asked.map((ask) => ({ who: ask.who, draw: () => request(ask) }))),
    ...group('here', inherits && 'Added here', drawn(given)),
    personal && given.length === 1 && item.kind === 'person' && (
      <p key="alone" className="sh-alone">Nobody else can open this. {names(runs)} {runs.length === 1 ? 'runs' : 'run'} {get('root').name} and cannot open it either.</p>
    ),
    inherits && (edits || limited) && (
      <Seam key="seam" parent={parent} limited={limited} edits={edits} onLimit={onLimit} />
    ),
    ...places.flatMap(({ place, from }) => group(place.id, sees(place.id) ? (
      <button type="button" onClick={() => onGo(place.id)}><span>From {place.name}</span><ChevronRight size={14} aria-hidden /></button>
    ) : 'From a folder above', drawn(from))),
    ...(edits ? group('out', 'Kept out', out.map((share) => ({
      who: share.who,
      draw: () => (
        <Row
          key={share.who} who={share.who} you={false} dim opens={false} open={false}
          note={`${LEVEL[share.level]} on ${get(share.on).name} stops here`} marks={null} level={<Plus size={16} aria-hidden />}
          onPress={() => pick(share.who)}
        />
      ),
    }))) : []),
  ];

  function request(ask: Asked): ReactNode {
    const refused = no.has(ask.who);
    return (
      <Row
        key={ask.who} who={ask.who} you={false} dim={refused} opens={false} open={false} marks={null}
        note={refused ? 'You said no' : <Wants ask={ask} />}
        level={refused ? '' : <span className="button">Let in</span>}
        onPress={refused ? undefined : () => pick(ask.who)}
        onUndo={refused ? () => { setNo(new Set([...no].filter((one) => one !== ask.who))); next.current = rowOf(ask.who); } : undefined}
        beside={refused ? null : (
          <button type="button" className="quiet sh-no" onClick={() => { setNo(new Set(no).add(ask.who)); next.current = `[data-who="${ask.who}"] .sh-undo`; }}>No</button>
        )}
      />
    );
  }

  function results(): ReactNode[] {
    const text = find.trim().toLowerCase();
    const fits = (one: User) => one.name.toLowerCase().split(' ').some((_, i, all) => all.slice(i).join(' ').startsWith(text));
    const here = entries.filter((one) => fits(user(one.who)));
    const others = everyone(pretend === 'many').filter((one) => !known.has(one.id) && fits(one)).toSorted((a, b) => Number(OFF.has(a.id)) - Number(OFF.has(b.id)));
    if (here.length + others.length === 0) {
      return [
        <p key="none" className="sh-alone">
          Nobody in {get('root').name} is called "{find.trim()}". {names(sharesOn('users').filter((one) => one.level === 'admin').map((one) => one.who))} can invite someone new.
        </p>,
      ];
    }
    return [
      ...group('add', 'Not here yet', others.map((one) => ({
        who: one.id,
        draw: () => {
          const kept = out.find((share) => share.who === one.id);
          return (
            <Row
              key={one.id} who={one.id} you={false} opens={false} open={false} dim={OFF.has(one.id)} marks={null}
              note={OFF.has(one.id) ? 'Their account is switched off' : kept ? `Kept out. ${LEVEL[kept.level]} on ${get(kept.on).name} stops here.` : one.is === 'avatar' ? connectNote(one.id, inside) : null}
              level={OFF.has(one.id) ? '' : <Plus size={16} aria-hidden />}
              onPress={OFF.has(one.id) ? undefined : () => pick(one.id)}
            />
          );
        },
      }))),
      ...group('found', `Can open ${called(item)}`, sorted(here).map((one) => ({ who: one.who, draw: () => row(one, one.best.on !== item.id) }))),
    ];
  }

  const keys = (e: KeyboardEvent<HTMLDivElement>) => {
    const at = e.target as HTMLElement;
    if (at !== field.current && !at.matches('.sh-row')) return;
    if (e.key === 'Enter' && at === field.current) {
      e.preventDefault();
      if (find.trim()) box.current?.querySelector<HTMLElement>('button.sh-row:enabled')?.click();
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    const all = [field.current, ...(box.current?.querySelectorAll<HTMLElement>('button.sh-row:enabled') ?? [])];
    e.preventDefault();
    all[all.indexOf(at as HTMLInputElement) + (e.key === 'ArrowDown' ? 1 : -1)]?.focus();
  };

  return (
    <div className="sh" ref={box} data-find={find ? '' : undefined} onKeyDown={keys}>
      {offline ? (
        <p className="strip" role="status">
          <Diamond size={12} aria-hidden />
          <span><b>No connection.</b> This is who had access at 10:14.{admin && ' Changing it has to wait until you are back.'}</span>
        </p>
      ) : edits ? (
        <div className="sh-find">
          <label>
            <UserRoundPlus size={18} strokeWidth={1.7} aria-hidden />
            <input
              ref={field}
              value={find}
              placeholder="Add or find someone"
              aria-label="Add or find someone"
              autoComplete="off"
              spellCheck={false}
              enterKeyHint="go"
              onChange={(e) => { setFind(e.target.value); setOpen(null); }}
            />
            {find && <button type="button" className="icon" aria-label="Clear" onClick={() => { setFind(''); field.current?.focus(); }}><X size={16} /></button>}
          </label>
        </div>
      ) : <Asking item={item} entries={entries} me={me} />}
      <div className="sh-list" aria-label="Who has access" role="group">{lines}</div>
      <p className="sh-said" role="status">{said}</p>
    </div>
  );
}

/** For someone who can look and not change: what they have, and who decides. */
function Asking({ item, entries, me }: { item: Item; entries: Entry[]; me: string }) {
  const admins = entries.filter((one) => one.best.level === 'admin').map((one) => one.who);
  const mine = entries.find((one) => one.who === me)?.best;
  const [asked, setAsked] = useState(false);
  return (
    <div className="sh-connects sh-asking">
      <Faces ids={admins} size={26} />
      <p>
        <b>{names(admins)}</b> {admins.length === 1 ? 'decides' : 'decide'} who can open {called(item)}. You have {mine ? LEVEL[mine.level] : 'no access'}.
      </p>
      {mine?.level === 'read' && (
        <button type="button" className="button" disabled={asked} onClick={() => setAsked(true)}>{asked ? 'Asked' : 'Ask for Write'}</button>
      )}
    </div>
  );
}

/** The line between this thing's own list and the folders above it. */
function Seam({ parent, limited, edits, onLimit }: { parent: Item; limited: boolean; edits: boolean; onLimit: (on: boolean) => void }) {
  const text = limited
    ? <span><b>{edits ? 'People from above' : 'Has its own list'}</b><small>{edits ? 'Kept out, except Admins' : 'Only Admins get in from above'}</small></span>
    : <span><b>People from above</b><small>Everyone with access to {called(parent) === parent.name ? parent.name : 'the folder above'}</small></span>;
  const icon = limited ? <Lock size={18} strokeWidth={1.7} aria-hidden /> : <FolderUp size={18} strokeWidth={1.7} aria-hidden />;
  return edits ? (
    <label className="sh-seam" data-who="seam" data-limited={limited || undefined}>
      <i>{icon}</i>
      {text}
      <input type="checkbox" role="switch" className="switch" checked={!limited} onChange={() => onLimit(!limited)} />
    </label>
  ) : <div className="sh-seam" data-limited>{<i>{icon}</i>}{text}</div>;
}

interface RowProps {
  who: string;
  you: boolean;
  note: ReactNode;
  marks: ReactNode;
  level: ReactNode;
  dim?: boolean;
  /** It unfolds to show what can be changed. */
  opens: boolean;
  open: boolean;
  onPress?: (() => void) | undefined;
  link?: (() => void) | undefined;
  onUndo?: (() => void) | undefined;
  beside?: ReactNode;
  children?: () => ReactNode;
}

function Row({ who, you, note, marks, level, dim = false, opens, open, onPress, link, onUndo, beside, children }: RowProps) {
  const inner = (
    <>
      <Face id={who} size={30} />
      <span className="sh-name">
        <span><b>{user(who).name}</b>{you && <i>You</i>}</span>
        {note && <small>{note}</small>}
      </span>
      {marks}
      <span className="sh-level">{level}{opens && <ChevronDown size={15} aria-hidden />}</span>
    </>
  );
  const press = opens || !link ? onPress : link;
  return (
    <div
      className={`sh-item${dim ? ' dim' : ''}`}
      data-who={who}
      data-open={open || undefined}
      onContextMenu={(e) => {
        if (!opens || (e.target as Element).closest('.sh-fold')) return;
        e.preventDefault();
        if (!open) onPress?.();
      }}
    >
      <div className="sh-top" data-with={onUndo ? 'undo' : beside ? 'beside' : undefined}>
        {press && (opens || link || !dim || onPress) ? (
          <button type="button" className="sh-row" aria-expanded={opens ? open : undefined} onClick={press}>{inner}</button>
        ) : <div className="sh-row">{inner}</div>}
        {beside}
        {onUndo && <button type="button" className="quiet strong sh-undo" aria-label={`Undo for ${user(who).name}`} onClick={onUndo}>Undo</button>}
      </div>
      {children && <Fold open={open}>{children}</Fold>}
    </div>
  );
}

/** Grows out of its row, and shrinks back into it. */
function Fold({ open, children }: { open: boolean; children: () => ReactNode }) {
  const [shown, setShown] = useState(open);
  const box = useRef<HTMLDivElement>(null);
  if (open && !shown) setShown(true);
  useEffect(() => {
    // Not on the end of the transition, which never comes if it is cut short.
    const timer = !open ? setTimeout(() => setShown(false), 340) : setTimeout(() => box.current?.closest('.sh-item')?.scrollIntoView({ block: 'nearest', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth' }), 240);
    return () => clearTimeout(timer);
  }, [open]);
  return (
    <div ref={box} className="sh-fold" data-open={open || undefined}>
      <div inert={!open}>{shown && children()}</div>
    </div>
  );
}

/** Whatever makes this access different from the usual kind. */
function Marks({ share }: { share: Share }) {
  if (!share.until && !share.onlyThis) return null;
  return (
    <span className="sh-marks">
      {share.onlyThis && <span><FolderDot size={14} aria-hidden />Only this folder</span>}
      {share.until && <span className={soon(share.until) ? 'sh-alert' : undefined}><Clock size={14} aria-hidden />{ends(share.until)}</span>}
    </span>
  );
}

/** Who can get in through an avatar. In color if they cannot otherwise. */
const connectNote = (avatar: string, open: ReadonlySet<string>): ReactNode => {
  const all = connects(avatar);
  const fresh = all.filter((one) => !open.has(one));
  if (fresh.length > 0) return <span className="sh-alert"><Diamond size={11} aria-hidden />{names(fresh)} can get in through it</span>;
  return all.length > 0 ? `${names(all)} can connect AIs` : 'Nobody can connect an AI yet';
};

function wasText(was: Share | null, now: Entry): string {
  if (!was) return now.above ? `Was ${LEVEL[now.above.level]}, from ${get(now.above.on).name}` : 'Added just now';
  if (!now.here || was.level !== now.best.level) return `Was ${LEVEL[was.level]}`;
  return 'Changed just now';
}

function Wants({ ask }: { ask: Asked }) {
  return (
    <span className="sh-alert">
      <Diamond size={11} aria-hidden />
      {ask.tries ? `Tried ${ask.tries} times since ${clock(ask.at)}` : `Asked for ${LEVEL[ask.level]} ${ago(ask.at)}`}
    </span>
  );
}

/** Everything that can be changed about someone who already has access. It
 * happens at once. */
function Card({ item, entry, me, entries, open, limited, onChange, onLimit, onGo, onPerson }: {
  item: Item;
  entry: Entry;
  me: string;
  entries: Entry[];
  open: ReadonlySet<string>;
  limited: boolean;
  onChange: (share: Share | null) => void;
  onLimit: () => void;
  onGo: (to: string) => void;
  onPerson: (() => void) | undefined;
}) {
  const { who, here, above: from, best } = entry;
  const place = from && get(from.on);
  const admins = entries.filter((one) => one.best.level === 'admin').map((one) => one.who);
  const last = best.level === 'admin' && admins.length === 1;
  const others = admins.filter((one) => one !== me);
  const { level: _, on: __, who: ___, ...extras } = here ?? { level: 'read', on: '', who: '' };
  const sees = place && sharesOn(place.id).find((one) => one.who === me);

  const not = (level: Level): string | null => {
    if (from && place && RANK[level] < RANK[from.level]) return `Has ${LEVEL[from.level]} from ${called(place)}, and less here changes nothing`;
    return last && level !== 'admin' ? 'Someone has to be Admin' : null;
  };
  const go = place && sees ? [{ label: sees.level === 'admin' ? `Change it in ${called(place)}` : `Go to ${called(place)}`, go: true, run: () => onGo(place.id) }] : [];

  return (
    <div className="sh-card">
      {user(who).is === 'avatar' && <Connects avatar={who} item={item} open={open} />}
      {from && place && (from.level === 'admin' ? (
        <Why does={go}>Admin comes from {called(place)}. Admins from above always keep access, so nothing can be locked away for good.</Why>
      ) : (
        <Why does={[...go, ...(limited ? [] : [{ label: `Limit ${called(item)} to its own list`, run: onLimit }])]}>
          {LEVEL[from.level]} comes from {called(place)} and cannot be removed here.
        </Why>
      ))}
      {who === me && here && best.level === 'admin' && !last && (
        <Why does={[]}>This is you. If you give up Admin, only {names(others)} can give it back.</Why>
      )}
      {from?.level !== 'admin' && (
        <Levels
          item={item}
          value={best.level}
          not={not}
          chooses={false}
          onPick={(level) => level !== best.level && onChange(from && level === from.level ? null : { on: item.id, who, level, ...extras })}
        />
      )}
      {here && best === here && (
        <Extras
          item={item}
          value={here}
          chooses={false}
          then={from && place ? `${LEVEL[from.level]} from ${called(place)}` : null}
          onChange={(value) => onChange({ on: item.id, who, level: here.level, ...value })}
        />
      )}
      <div className="sh-foot">
        {onPerson && <button type="button" className="quiet" onClick={onPerson}>See what {first(who)} can reach<ChevronRight size={14} aria-hidden /></button>}
        {here && !from && !last && <button type="button" className="button" onClick={() => onChange(null)}>Remove</button>}
      </div>
      {here && best === here && <Command item={item} share={here} />}
    </div>
  );
}

/** Someone who is about to get access. Nothing happens until Share. */
function Draft({ item, who, open, ask, note, onCancel, onShare }: {
  item: Item;
  who: string;
  open: ReadonlySet<string>;
  ask: Asked | undefined;
  note: ReactNode;
  onCancel: () => void;
  onShare: (share: Pick<Share, 'level' | 'onlyThis' | 'until'>) => void;
}) {
  const [share, setShare] = useState<Pick<Share, 'level' | 'onlyThis' | 'until'>>({ level: ask?.level ?? 'read' });
  return (
    <form
      className="sh-draft"
      onSubmit={(e) => { e.preventDefault(); onShare(share); }}
      onKeyDown={(e) => {
        if (e.key !== 'Enter' || !(e.target as Element).matches('[role=radio], [role=switch]')) return;
        e.preventDefault();
        onShare(share);
      }}
    >
      <div className="sh-row">
        <Face id={who} size={30} />
        <span className="sh-name"><span><b>{user(who).name}</b></span><small>{note}</small></span>
      </div>
      {user(who).is === 'avatar' && <Connects avatar={who} item={item} open={open} />}
      <Levels item={item} value={share.level} chooses onPick={(level) => setShare({ ...share, level })} />
      <Extras item={item} value={share} chooses then={null} onChange={(value) => setShare({ level: share.level, ...value })} />
      <Command item={item} share={{ who, ...share }} />
      <footer>
        <button type="button" className="button" onClick={onCancel}>Cancel</button>
        <button type="submit" className="button main">Share</button>
      </footer>
    </form>
  );
}

function Loading() {
  return (
    <div className="sh sh-loading" role="status" aria-label="Loading">
      {[34, 22, 28, 40].map((width) => <p key={width}><i /><span style={{ width: `${width}%` }} /></p>)}
    </div>
  );
}

/** When rows change places, each one slides from where it was. */
function useSettle(box: RefObject<HTMLDivElement | null>) {
  const last = useRef<{ order: string; tops: Map<string, number> }>({ order: '', tops: new Map() });
  useLayoutEffect(() => {
    const all = [...(box.current?.querySelectorAll<HTMLElement>('.sh-list > [data-who]') ?? [])];
    const order = all.map((el) => el.dataset.who).join();
    const tops = new Map(all.map((el) => [el.dataset.who ?? '', el.offsetTop]));
    const { order: before, tops: from } = last.current;
    last.current = { order, tops };
    if (before === '' || before === order || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    for (const el of all) {
      const moved = (from.get(el.dataset.who ?? '') ?? NaN) - el.offsetTop;
      if (Number.isNaN(moved)) el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 260, easing: 'ease-out' });
      else if (moved !== 0) el.animate([{ translate: `0 ${moved}px` }, { translate: '0 0' }], { duration: 340, easing: 'cubic-bezier(0.16, 1, 0.3, 1)' });
    }
  });
}
