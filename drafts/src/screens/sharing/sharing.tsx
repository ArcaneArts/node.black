import { ArrowLeft, KeyRound } from 'lucide-react';
import { useLayoutEffect, useRef, useState } from 'react';
import { user } from '../../data/people.ts';
import type { Item, Share } from '../../data/types.ts';
import { KindIcon } from '../../shared/marks.tsx';
import { useMe } from '../../shared/me.ts';
import { Overlay } from '../../shared/overlay.tsx';
import { go, href, replace, usePlace } from '../../shared/router.ts';
import { get, isLimited, pathOf, setLimited, setShares, sharesAt, sharesOn, useStore } from '../../shared/store.ts';
import { say } from '../../shared/toast.tsx';
import { ask } from '../../shared/choices.ts';
import { accessTo, alike, called, first, LEVEL, names } from './access.ts';
import { Panel } from './panel.tsx';
import { PRETEND } from './people.ts';

/** What someone had before this dialog changed it, or null for nothing. */
export interface Change {
  on: string;
  who: string;
  was: Share | null;
}

function put(on: string, who: string, next: Share | null) {
  setShares((now) => {
    const at = now.findIndex((one) => one.on === on && one.who === who);
    if (at < 0) return next ? [...now, next] : now;
    return next ? now.with(at, next) : now.toSpliced(at, 1);
  });
}

/** Opens over whatever is being shared, from `?share` in the address. */
export function Sharing({ item, onClose }: { item: Item; onClose: () => void }) {
  useStore();
  const { path, shows } = usePlace();
  const field = useRef<HTMLInputElement>(null);
  const [trail, setTrail] = useState<string[]>([]);
  const [changes, setChanges] = useState<ReadonlyMap<string, Change>>(new Map());
  const [walls, setWalls] = useState<ReadonlySet<string>>(new Set());
  const pretend = shows.get('case') ?? '';
  const me = useMe();

  useLayoutEffect(() => {
    const more = PRETEND[pretend];
    if (!more) return;
    setShares((now) => [...now, ...more]);
    return () => setShares((now) => now.filter((one) => !more.some((other) => other.on === one.on && other.who === one.who)));
  }, [pretend]);

  // Three changes that just happened, for the picture of how that looks.
  useLayoutEffect(() => {
    if (pretend !== 'changed') return;
    const before = sharesAt(item.id);
    change('mika', { on: item.id, who: 'mika', level: 'read' });
    change('lee', { on: item.id, who: 'lee', level: 'admin' });
    change('claude', null);
    return () => setShares((now) => [...now.filter((one) => one.on !== item.id), ...before]);
  }, [pretend]);

  const access = accessTo(item);
  const mine = access.entries.find((one) => one.who === me);
  const admin = mine?.best.level === 'admin';

  const change = (who: string, next: Share | null) => {
    const was = sharesAt(item.id).find((one) => one.who === who) ?? null;
    put(item.id, who, next);
    setChanges((now) => {
      const key = `${item.id}|${who}`;
      const from = now.get(key)?.was ?? (now.has(key) ? null : was);
      const after = new Map(now);
      if (alike(from, next)) after.delete(key);
      else after.set(key, { on: item.id, who, was: from });
      return after;
    });
  };
  const limit = (on: boolean) => {
    setLimited(item.id, on);
    setWalls((now) => new Set(now.has(item.id) ? [...now].filter((one) => one !== item.id) : [...now, item.id]));
  };

  /** Once this is closed, the last way back is the same notice as anywhere. */
  const tell = () => {
    const back = [...changes.values()].filter(({ on }) => sharesOn(on).some((one) => one.who === me && one.level === 'admin'));
    const all = back.length + walls.size;
    if (all === 0) return;
    say(all > 1 ? `${all} changes to who has access` : back[0] ? spoken(back[0]) : wallSpoken([...walls][0] ?? item.id), () => {
      for (const { on, who, was } of back) put(on, who, was);
      for (const on of walls) setLimited(on, !isLimited(on));
    });
  };

  const show = (to: string) => {
    const next = new URLSearchParams(shows);
    next.set('share', pathOf(to));
    for (const once of ['who', 'find']) next.delete(once);
    replace(href(path, next.toString()));
  };
  const back = trail.at(-1);

  return (
    <Overlay
      title={admin ? `Share ${item.name}` : `Who can open ${item.name}`}
      lead={back ? (
        <button
          type="button"
          className="icon sh-back"
          aria-label={`Back to ${get(back).name}`}
          onClick={() => { setTrail(trail.slice(0, -1)); show(back); }}
        >
          <ArrowLeft size={18} />
        </button>
      ) : <KindIcon item={item} />}
      open
      focus={matchMedia('(hover: hover)').matches ? field : undefined}
      onClose={() => { tell(); onClose(); }}
    >
      {!mine && pretend !== 'loading' ? <Closed item={item} onAsk={() => { ask(item); onClose(); }} /> : (
        <Panel
          key={item.id}
          item={item}
          me={me}
          access={access}
          admin={admin}
          field={field}
          changes={changes}
          start={trail.length > 0 ? {} : { who: shows.get('who'), find: shows.get('find') }}
          onChange={change}
          onLimit={limit}
          onGo={(to) => { setTrail([...trail, item.id]); show(to); }}
          onPerson={(who) => { tell(); go(href(pathOf(`u-${who}`))); }}
        />
      )}
    </Overlay>
  );
}

function spoken({ on, who }: Change): string {
  const has = sharesOn(on).find((one) => one.who === who);
  const name = user(who).name;
  return has ? `${name} now has ${LEVEL[has.level]} on ${called(get(on))}` : `${name} can no longer open ${called(get(on))}`;
}

const wallSpoken = (on: string) =>
  isLimited(on) ? `Only Admins get into ${called(get(on))} from above now` : `People from above can open ${called(get(on))} again`;

function Closed({ item, onAsk }: { item: Item; onAsk: () => void }) {
  const admins = sharesOn(item.id).filter((one) => one.level === 'admin').map((one) => one.who);
  return (
    <div className="sh sh-closed">
      <p className="muted">
        You cannot open {called(item)}, so you cannot see who can. {names(admins)} {admins.length === 1 ? 'decides' : 'decide'}, and
        asking sends {admins.length === 1 ? first(admins[0] ?? '') : 'them'} one notice.
      </p>
      <footer><button type="button" className="button main" onClick={onAsk}><KeyRound size={16} />Ask for access</button></footer>
    </div>
  );
}
