import {
  ArrowLeft, Diamond, Ellipsis, Fingerprint, KeyRound, Lock, Plug, Plus, Power, SlidersHorizontal, Unplug, UserRoundX, VenetianMask,
} from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useState } from 'react';
import { eyes, user } from '../../data/people.ts';
import { ago, count, day, NOW, size } from '../../data/time.ts';
import type { Item, Level } from '../../data/types.ts';
import { PathBar } from '../../shared/path-bar.tsx';
import { Faces } from '../../shared/marks.tsx';
import { type At, type Choice, Menu } from '../../shared/menu.tsx';
import { go, href as link, replace, usePlace } from '../../shared/router.ts';
import { find, get, pathOf, sharesOn, useStore } from '../../shared/store.ts';
import { say } from '../../shared/toast.tsx';
import { cutOff, keepers, standing, undoing, useAccount, waysIn } from './account.ts';
import { accountChoices, connectionChoices, deviceChoices, spotChoices } from './choices.ts';
import { addressOf, Connect, connected, Copied, isStep } from './connect.tsx';
import { type Account, AS_CLAUDE, asSeen, type Connection, LONG_NAME, openedBy, SEEN } from './data.ts';
import { type Look, Reach } from './map.tsx';
import { Member } from './member.tsx';
import { AllOpened, Line } from './opened.tsx';
import { covers, flat, leaves, levelOf, listed, mapOf, named, said, type Spot, through, used, within, without, withIt } from './reach.ts';
import { Devices, Facts, Held, Space, spaceOf, Who } from './side.tsx';
import { idle, type Tile, Tiles } from './tiles.tsx';
import { Undo } from './undo.tsx';

const WORD: Record<Level, string> = { read: 'Read', write: 'Write', admin: 'Admin' };

/** One account, for a person or an AI. The largest part shows what an AI can
 * reach and what it has opened, because that is what goes wrong quietly. */
export function User({ item }: { item: Item }) {
  const version = useStore();
  const { shows } = usePlace();
  const pretend = shows.get('case');
  const who = item.id.replace(/^u-/, '');
  const viewer = eyes(shows);
  const stands = standing(who, viewer);
  const { is } = user(who);
  const name = pretend === 'long' ? LONG_NAME : user(who).name;
  const offline = pretend === 'offline';
  const doing = useAccount(who, pretend);
  const real = doing.account;
  const account = useMemo((): Account => {
    const seen = offline ? real.connections.map(asSeen) : real.connections;
    return { ...real, connections: real.off ? seen.map((one) => ({ ...one, cut: true as const })) : seen };
  }, [real, offline]);
  const map = useMemo(() => mapOf(who, viewer, pretend === 'new'), [who, viewer, pretend, version]);
  const [menu, setMenu] = useState<{ at: At; choices: Choice[]; label: string; on: string | null; path?: string } | null>(null);
  const [changing, setChanging] = useState<string | null>(null);

  const kept = { as: shows.get('as'), case: offline || pretend === 'many' ? pretend : null };
  /** A link that keeps looking through the same eyes. */
  const href = (path: string, extra = '') => {
    const all = new URLSearchParams(extra);
    for (const [key, value] of Object.entries(kept)) if (value && !all.has(key)) all.set(key, value);
    return link(path, all.toString().replace(/=(?=&|$)/g, ''));
  };
  /** The same page with something else open on it. */
  const here = (change: Record<string, string | null>) => {
    const all = new URLSearchParams(shows);
    for (const [key, value] of Object.entries(change)) {
      if (value === null) all.delete(key);
      else all.set(key, value);
    }
    return link(pathOf(item.id), all.toString().replace(/=(?=&|$)/g, ''));
  };

  const avatar = is === 'avatar';
  const keeper = stands === 'keeper';
  const watcher = stands === 'watcher';
  const manager = levelOf(viewer, 'users') === 'admin' && who !== viewer;
  /** A folder's Admins can read its log, and everyone can read their own. */
  const reads = (id: string) => keeper || levelOf(viewer, id) === 'admin';
  const gaps = avatar && pretend !== 'new' ? waysIn(who).filter(({ on }) => levelOf(viewer, on)) : [];
  const nameOf = (id: string) => (id === viewer ? 'You' : user(id).name);
  /** The account's own access, not that of something connected to it. */
  const self: Tile = {
    id: 'self', name: user(who).name, may: account.off ? 'Turned off' : 'Their own access',
    look: (id) => {
      const level = account.off || (pretend === 'new' && avatar && !within(id, `u-${who}`)) ? null : levelOf(who, id);
      const share = sharesOn(id).find((one) => one.who === who);
      const given = level && share?.on === id;
      const until = share?.until ? ` until ${day(share.until)}` : '';
      const asked = pretend !== 'new' && account.asked?.on === id && levelOf(viewer, id) === 'admin' ? { asked: account.asked.times } : {};
      const into = account.off ? [] : gaps.filter(({ on }) => on === id).map((one) => nameOf(one.who));
      return {
        level, ...asked,
        ...(into.length > 0 ? { warn: `${listed(into)} can get in` } : {}),
        ...(given ? { note: `${WORD[share.level]}${until}` } : {}),
        ...(avatar && pretend !== 'new' ? { opened: reads(id) ? (AS_CLAUDE.opened[id] ?? 0) : 0, live: AS_CLAUDE.nowOn === id && !offline && !account.off } : {}),
      };
    },
  };
  const tileOf = (one: Connection): Tile => ({
    id: one.id, name: one.name, may: '', of: one,
    look: (id) => ({
      level: one.cut || account.off ? null : through(who, one.reach, one.level, id),
      opened: reads(id) ? (one.opened[id] ?? 0) : 0,
      live: one.nowOn === id && !one.cut && !offline,
      ...(one.reach.includes(id) && !one.cut ? { note: WORD[one.level] } : {}),
    }),
  });
  const tiles = avatar ? [self] : [...(keeper ? [] : [self]), ...account.connections.map(tileOf)];
  const tile = tiles.find((one) => one.id === shows.get('through')) ?? tiles[0];
  const one = tile?.of;
  const record = avatar ? (offline ? asSeen : (all: typeof AS_CLAUDE & { last: number }) => all)({ ...AS_CLAUDE, last: NOW }) : one;
  const undone = avatar ? account.undone : one?.undone;
  const opened = useMemo(() => (record && pretend !== 'new' ? openedBy(record, undone).filter((line) => reads(line.on)) : []), [one?.id, one?.opened, pretend, stands, undone, version]);
  /** Undo needs Write, like any other change. */
  const mine = record?.changes.filter((each) => keeper || (watcher && levelOf(viewer, each.on) !== null && levelOf(viewer, each.on) !== 'read')) ?? [];

  const openMenu = (at: At, choices: Choice[], label: string, on: string | null, path?: string) => setMenu({ at, choices, label, on, ...(path ? { path } : {}) });
  const undo = (from?: number) => {
    if (!record) return;
    const set = (to: number | undefined) => (avatar ? doing.edit({ undone: to }) : one && doing.connection(one.id, { undone: to }));
    set(from);
    if (from === undefined) return say('Everything is back as it was');
    const { back, left } = undoing(mine, from);
    say(`${count(back.length, 'change')} undone${left.length > 0 ? `, ${left.length} left alone` : ''}`, () => set(undefined));
  };

  const menuFor = (of: Connection): Choice[] => connectionChoices(of, who, {
    off: account.off === true,
    change: keeper && !avatar && !offline ? () => setChanging(of.id) : undefined,
    opened: avatar ? undefined : () => go(here({ through: of.id, opened: '' })),
    undo: keeper && !avatar && !offline ? () => {
      replace(here({ through: of.id }));
      const first = of.changes[0]?.at;
      if (first) doing.connection(of.id, { undone: first });
    } : undefined,
    cut: () => (offline ? say('Cutting it off needs a connection') : cutOff(doing, of)),
  });

  const pressSpot = (spot: Spot, at: At) => {
    if (!tile) return;
    const { level } = tile.look(spot.id);
    const times = flat(spot).reduce((sum, inner) => sum + (tile.look(inner.id).opened ?? 0), 0);
    const own = within(spot.id, `u-${who}`);
    const choices = spotChoices(spot, {
      times, lit: level !== null,
      opened: () => go(here({ opened: '', in: spot.id === 'root' ? null : pathOf(spot.id), through: one?.id ?? null })),
      open: spot.shut ? undefined : () => go(spot.id === item.id ? href(pathOf(spot.id), 'files') : href(pathOf(spot.id))),
      share: levelOf(viewer, spot.id) === 'admin' && !own ? () => go(here({ share: pathOf(spot.id) })) : undefined,
      toggle: one && keeper && !offline && !one.cut && !spot.closed ? () => {
        const before = one.reach;
        const lit = covers(before, spot.id);
        doing.connection(one.id, { reach: lit ? without(before, spot.id, map) : withIt(before, spot.id) });
        say(lit ? `${spot.label} is closed to ${one.name}` : `${one.name} can use ${spot.label}`, () => doing.connection(one.id, { reach: before }));
      } : undefined,
    });
    if (choices.length === 0) return say(`${spot.label} is closed to you`);
    openMenu(at, choices, spot.label, spot.id, spot.shut ? undefined : pathOf(spot.id));
  };

  const soon = (what: string) => () => go(href('/_/soon', `what=${what}`));
  const power = () => {
    doing.edit({ off: !account.off });
    say(account.off ? `${name} is on again` : `${name} is signed out everywhere, and nothing is deleted`, () => doing.edit({ off: account.off ?? false }));
  };
  const canStop = (manager || (avatar && keeper)) && !offline;
  const placeChoices = accountChoices(who, account.off === true, {
    link: link(pathOf(item.id)),
    files: keeper ? () => go(href(pathOf(item.id), 'files')) : undefined,
    key: keeper && !offline ? () => replace(here({ connect: 'key' })) : undefined,
    share: avatar && keeper ? () => go(here({ share: pathOf(item.id) })) : undefined,
    actAs: manager && !avatar ? soon(`Acting as ${user(who).name}`) : undefined,
    power: canStop ? power : undefined,
    remove: manager ? soon(`Removing ${user(who).name}`) : undefined,
  });

  // Some cases are about a part further down.
  useEffect(() => {
    const part = pretend === 'undone' ? document.querySelector('.usr-undo') : null;
    if (part && part.getBoundingClientRect().bottom > innerHeight - 90) part.scrollIntoView({ block: 'center' });
  }, []);
  useEffect(() => {
    if (pretend !== 'menu') return;
    const spot = document.querySelector('.usr-tile')?.getBoundingClientRect();
    const first = account.connections[0];
    if (spot && first) openMenu({ x: spot.left + 90, y: spot.top + 70 }, menuFor(first), first.name, first.id);
  }, []);

  const bar = (
    <header className="usr-bar">
      <div className="feather" aria-hidden><i /><i /><i /></div>
      <a className="icon back" href={href('/users')} aria-label="Back to users" onClick={(e) => { e.preventDefault(); go(href('/users'), item.id); }}><ArrowLeft size={18} /></a>
      <PathBar item={pretend === 'long' ? { ...item, name } : item} />
      {pretend !== 'no-access' && (
        <div className="bar-does">
          <button
            type="button"
            className="icon"
            aria-label={`More for ${name.slice(0, 60)}`}
            onClick={(e) => {
              const spot = e.currentTarget.getBoundingClientRect();
              openMenu({ x: spot.left, y: spot.bottom }, placeChoices, name, null, pathOf(item.id));
            }}
          >
            <Ellipsis size={18} />
          </button>
          {keeper && (
            <button type="button" className="button main" aria-label="Connect an AI" disabled={offline} onClick={() => replace(here({ connect: '' }))}>
              <Plus size={16} /><span>Connect an AI</span>
            </button>
          )}
        </div>
      )}
    </header>
  );
  const strip = offline && (
    <p className="strip" role="status">
      <Diamond size={12} aria-hidden />
      <span><b>No connection.</b> This is how it looked at 10:14. Cutting something off has to wait until you are back.</span>
    </p>
  );
  const over = <Menu at={menu?.at ?? null} choices={menu?.choices ?? []} label={menu?.label ?? ''} path={menu?.path} onClose={() => setMenu(null)} />;
  const page = (inside: ReactNode, side?: ReactNode) => (
    <div
      className={`usr${side ? '' : ' alone'}`}
      onScroll={(e) => e.currentTarget.toggleAttribute('data-over', e.currentTarget.scrollTop > 1)}
      onContextMenu={(e) => {
        e.preventDefault();
        openMenu({ x: e.clientX, y: e.clientY }, placeChoices, name, null, pathOf(item.id));
      }}
    >
      <div className="usr-main" onScroll={(e) => e.currentTarget.parentElement?.toggleAttribute('data-over', e.currentTarget.scrollTop > 1)}>
        {bar}
        {strip}
        {inside}
      </div>
      {side && <aside className="usr-side" aria-label="Account">{side}</aside>}
      {over}
    </div>
  );

  if (pretend === 'no-access') {
    return page(
      <div className="message">
        <p className="lead">You cannot open {user(who).name}'s account</p>
        <p>You share nothing with {user(who).name}. Dana manages users, and asking sends one notice.</p>
        <button type="button" className="button main" onClick={() => say(`Asked. Dana gets one notice about ${user(who).name}.`)}><KeyRound size={16} />Ask for access</button>
      </div>,
    );
  }
  if (pretend === 'loading') return page(<Loading />, <div className="usr-wait-side"><i /><span /><span /><span /></div>);
  if (stands === 'other') return page(<Member id={who} viewer={viewer} name={name} made={account.made} offline={offline} href={href} onShare={soon('Sharing something')} />);

  if (shows.has('opened') && record) {
    const on = shows.get('in');
    const spot = on ? flat(map).find((each) => pathOf(each.id) === on) : undefined;
    return (
      <AllOpened
        name={one?.name ?? name}
        all={opened}
        map={map}
        look={tile?.look ?? (() => ({ level: null }))}
        on={spot?.id ?? null}
        href={href}
        onBack={() => go(here({ opened: null, in: null }))}
        onNarrow={(id) => replace(here({ in: id ? pathOf(id) : null }))}
      />
    );
  }

  const start = shows.get('connect');
  const changed = account.connections.find((each) => each.id === changing);
  const folder = (id: string) => named(id, who, viewer);
  const lit = flat(map).filter((spot) => tile?.look(spot.id).level);
  /** Where it has been, even if that has been closed to it since. */
  const hit = new Set(opened.map((line) => line.on)).size;
  const least = one ? used(one.opened).filter((id) => find(id)) : [];
  const leafOf = (ids: string[]) => ids.reduce((sum, id) => sum + leaves(flat(map).find((spot) => spot.id === id) ?? map), 0);
  const litLeaves = lit.filter((spot) => spot.children.length === 0).length;
  const loose = one && keeper && !one.cut && least.length > 0 && leafOf(least) <= litLeaves * 0.7 && !(least.length === one.reach.length && least.every((id) => one.reach.includes(id)));
  const times = opened.length;
  const nothing = avatar && pretend === 'new';
  const space = spaceOf(account, pretend === 'new');
  const askForRoom = () => say('Asked. Dana gets one notice about your quota.');
  const empty = tiles.length === 0;
  const warnings = account.off ? [] : gaps.map((each) => (
    <button key={each.who + each.on} type="button" className="usr-gap" onClick={() => go(here({ share: pathOf(each.on), who }))}>
      <Diamond size={12} aria-hidden />
      <span>{nameOf(each.who)} {each.who === viewer ? 'are' : 'is'} kept out of {get(each.on).name}, and can get in through {user(who).name}.</span>
    </button>
  ));
  /** The first folder it was given that whoever is looking decides about. */
  const first = flat(map).find(({ id }) => sharesOn(id).some((each) => each.who === who && each.on === id) && levelOf(viewer, id) === 'admin')?.id;

  return (
    <>
      {page(
        <>
          {stands === 'manager' && (
            <p className="usr-note"><Lock size={15} aria-hidden /><span>You see this because you manage users. What {user(who).name} keeps in their own folder stays closed to you.</span></p>
          )}
          {keeper && space.tight && space.most !== null && (
            <p className="usr-full"><Diamond size={12} aria-hidden /><span>{size(space.most - space.total)} left of {account.quota} GB</span><button type="button" className="button" disabled={offline} onClick={askForRoom}>Ask Dana for more</button></p>
          )}
          {empty && (
            <section className="usr-first">
              <h2>No AI can use your account</h2>
              <p>Connect one and you choose which of these folders it may use. This page then shows what it can reach and everything it opens.</p>
              <button type="button" className="button main" disabled={offline} onClick={() => replace(here({ connect: '' }))}><Plug size={16} />Connect an AI</button>
              <Reach map={map} look={() => ({ level: null })} label="Your folders" menuOn={menu?.on ?? null} onPress={pressSpot} />
            </section>
          )}
          {!avatar && !empty && (
            <>
              <h2 className="usr-over">{keeper ? 'What can act as you' : `${user(who).name}, and what can act as ${user(who).name}`}</h2>
              <Tiles tiles={tiles} map={map} chosen={tile?.id ?? ''} menuOn={menu?.on ?? null} offline={offline} onChoose={(id) => replace(here({ through: id }))} onMenu={(of, at) => openMenu(at, menuFor(of), of.name, of.id)} />
            </>
          )}
          {tile && (
            <section className="usr-heart" data-cut={one?.cut || account.off || undefined}>
              <p className="usr-say">
                {account.off ? <><b>{name}</b> is turned off, and can reach nothing until someone turns it back on.</>
                  : nothing ? <><b>{name}</b> can reach <mark className="short">nothing but its own folder</mark>. It starts that way.</>
                    : one ? <Says one={one} reach={said(one.reach, map, who, viewer)} times={times} folders={hit} hidden={!keeper && within(`u-${who}`, one.reach.includes('root') ? 'root' : `u-${who}`)} />
                      : <Grants who={who} name={name} avatar={avatar} map={map} look={tile.look} folder={folder} times={times} folders={hit} hidden={watcher} />}
              </p>
              {nothing && <p className="muted usr-how">Open a folder you decide about, press Share, and add {name} the way you would add a person.</p>}
              <div className="usr-does">
                {nothing && <a className="button main" href={href(pathOf('projects'), `share&who=${who}`)}>Share projects with {name}</a>}
                {loose && (
                  <button type="button" className="button usr-keep" disabled={offline} onClick={() => {
                    const before = one.reach;
                    doing.connection(one.id, { reach: least });
                    say(`${one.name} keeps only what it used`, () => doing.connection(one.id, { reach: before }));
                  }}>
                    Keep only {least.length < 3 ? listed(least.map((id) => get(id).name)) : `the ${least.length} folders it used`}
                  </button>
                )}
                {one && keeper && !one.cut && <button type="button" className="button" disabled={offline} onClick={() => setChanging(one.id)}><SlidersHorizontal size={16} />Change</button>}
                {one && !account.off && (
                  <button type="button" className={`button${one.cut || idle(one) ? ' main' : ''}`} disabled={offline} onClick={() => cutOff(doing, one)}>
                    {one.cut ? <Plug size={16} /> : <Unplug size={16} />}{one.cut ? 'Let it back in' : 'Cut off'}
                  </button>
                )}
                {avatar && !nothing && first && (
                  <button type="button" className="button" disabled={offline} onClick={() => go(here({ share: pathOf(first), who }))}><SlidersHorizontal size={16} />Change access to {get(first).name}</button>
                )}
                {avatar && !nothing && keeper && (
                  <button type="button" className={`button${account.off ? ' main' : ''}`} disabled={offline} onClick={power}><Power size={16} />{account.off ? 'Turn on' : `Turn ${user(who).name} off`}</button>
                )}
              </div>
              {warnings.length > 0 && <div className="usr-near">{warnings}</div>}
              <Reach map={map} look={tile.look} label={`What ${tile.name.slice(0, 60)} can reach`} menuOn={menu?.on ?? null} onPress={pressSpot} />
            </section>
          )}
          {record && !nothing && mine.length > 0 && (
            <Undo key={one?.id ?? who} changes={mine} end={offline ? SEEN : NOW} undone={undone} offline={offline} href={(path) => href(path)} onUndo={undo} />
          )}
          {opened.length > 0 && (
            <section className="usr-lately">
              <header>
                <h2>Lately</h2>
                <a className="quiet" href={here({ opened: '', through: one?.id ?? null })}>All {opened.length.toLocaleString('en')}</a>
              </header>
              {opened.slice(0, 6).map((each) => <Line key={each.id} one={each} href={(path) => href(path)} />)}
            </section>
          )}
        </>,
        <>
          <Who id={who} name={name} made={account.made} by={account.by} />
          {avatar && (
            <section className="usr-apps">
              <h2>{!keeper ? 'Who can connect AIs to it' : account.connections.length === 0 ? 'No AI connects here yet' : count(account.connections.length, 'connection')}</h2>
              {keeper && account.connections.map((each) => (
                <Held key={each.id} label={each.name} open={menu?.on === each.id} onMenu={(at) => openMenu(at, menuFor(each), each.name, each.id)}>
                  {each.kind === 'key' ? <KeyRound size={18} strokeWidth={1.6} aria-hidden /> : <Plug size={18} strokeWidth={1.6} aria-hidden />}
                  <span className="usr-two" data-out={each.cut}>
                    <b>{each.name}</b>
                    <small>{each.cut ? 'Cut off' : each.now && !offline ? <><i className="usr-dot" />{each.now}</> : `Made by ${user(each.by ?? 'dana').name}, used ${ago(each.last)}`}</small>
                  </span>
                </Held>
              ))}
              {keeper && <Copied narrow text={addressOf(who)} />}
              <button type="button" className="usr-keepers" onClick={() => go(here({ share: pathOf(item.id) }))}>
                <Faces ids={keepers(who)} size={26} />
                <span>{listed(keepers(who).toSorted((a, b) => Number(b === viewer) - Number(a === viewer)).map(nameOf))} can connect AIs to it, and see what it sees.</span>
              </button>
              <div className="usr-beside">{warnings}</div>
            </section>
          )}
          {!watcher && <Space
            account={account}
            isNew={pretend === 'new'}
            sees={keeper}
            href={href}
            onAsk={askForRoom}
            onQuota={manager && !offline ? (at) => openMenu(at, [20, 50, 100, 200, null].map((quota): Choice => ({
              id: `q${quota}`, label: quota === null ? 'No limit' : `${quota} GB`, icon: SlidersHorizontal, checked: account.quota === quota,
              command: `nbk quota ${pathOf(item.id)} ${quota === null ? 'none' : `${quota}GB`}`, does: () => doing.edit({ quota }),
            })), 'Quota', 'quota') : undefined}
          />}
          {account.devices.length > 0 && (
            <Devices
              devices={account.off ? account.devices.map((each) => ({ ...each, out: true as const })) : account.devices}
              mine={who === viewer}
              menuOn={menu?.on ?? null}
              onMenu={offline ? undefined : (each, at) => openMenu(at, deviceChoices(each, () => {
                doing.device(each.id, { out: true });
                say(`${each.name} is signed out`, () => doing.edit({ devices: account.devices }));
              }), each.name, `device-${each.id}`)}
            />
          )}
          {account.signIn.length > 0 && <Facts title="Signing in" facts={account.signIn.map((each) => ({ ...each, icon: each.what.startsWith('Passkey') ? Fingerprint : KeyRound }))} />}
          {manager && (
            <section className="usr-manage">
              <h2>Managing {user(who).name}</h2>
              {!avatar && <Way icon={<VenetianMask size={18} strokeWidth={1.6} aria-hidden />} what={`Act as ${user(who).name}`} note={`History says "${user(viewer).name}, as ${user(who).name}", and ${user(who).name} can see it`} onPress={soon(`Acting as ${user(who).name}`)} />}
              {!avatar && <Way icon={<Power size={18} strokeWidth={1.6} aria-hidden />} what={account.off ? 'Turn the account back on' : 'Turn the account off'} note={account.off ? 'Everything is where it was' : 'Signs out every device and AI. Nothing is deleted'} onPress={power} off={offline} />}
              <Way icon={<UserRoundX size={18} strokeWidth={1.6} aria-hidden />} what={`Remove ${user(who).name}`} note={`You choose who gets ${avatar ? 'its' : 'their'} things`} onPress={soon(`Removing ${user(who).name}`)} />
            </section>
          )}
        </>,
      )}
      {(start !== null || changed) && (
        <Connect
          key={changed?.id ?? start}
          who={who}
          viewer={viewer}
          map={map}
          start={changed ? 'choose' : start && isStep(start) ? start : 'address'}
          pick={shows.get('pick')}
          changing={changed}
          onClose={() => { setChanging(null); if (start !== null) replace(here({ connect: null, pick: null })); }}
          onDone={(made) => {
            if (changed) {
              doing.connection(changed.id, made);
              return say(`${made.name} can use ${said(made.reach, map, who, viewer)}`, () => doing.edit({ connections: real.connections }));
            }
            const fresh = connected(made, avatar ? viewer : undefined);
            doing.add(fresh);
            if (!avatar && made.kind === 'app') setTimeout(() => replace(here({ connect: null, pick: null, through: fresh.id })));
            if (made.kind === 'app') say(`${made.name} is connected`);
          }}
        />
      )}
    </>
  );
}

/** Drawn like the lit part of the map. Kept on one line when it is short. */
const Mark = ({ children }: { children: string }) => <mark className={children.length < 27 ? 'short' : undefined}>{children}</mark>;

/** What one connection may do and has done, in a sentence. The marked words
 * are drawn like the map, so the sentence is also its legend. */
function Says({ one, reach, times, folders, hidden }: { one: Connection; reach: string; times: number; folders: number; hidden: boolean }) {
  if (one.cut) return <><b>{one.name}</b> is cut off and can reach nothing.{times > 0 && ` Before that it opened things ${count(times, 'time')}.`}</>;
  return (
    <>
      <b>{one.name}</b> can {one.level === 'read' ? 'open' : 'open and change'} <Mark>{reach}</Mark>{one.level === 'read' && ', and change nothing'}.{' '}
      {times === 0 ? (one.made === NOW ? 'It has not opened anything yet.' : <>It has opened nothing since {day(one.last)}.</>)
        : <>In 30 days it <mark className="full short">opened things {count(times, 'time')}</mark>{folders > 0 && <>, in {count(folders, 'folder')}</>}.</>}
      {hidden && ' What it does in their own folder is not shown.'}
    </>
  );
}

/** What was shared with an account, in a sentence. */
function Grants({ who, name, avatar, map, look, folder, times, folders, hidden }: {
  who: string;
  name: string;
  avatar: boolean;
  map: Spot;
  look: (id: string) => Look;
  folder: (id: string) => string;
  times: number;
  folders: number;
  hidden: boolean;
}) {
  const given = flat(map).flatMap((spot) => {
    const share = sharesOn(spot.id).find((one) => one.who === who);
    return share?.on === spot.id && look(spot.id).level ? [share] : [];
  });
  /** What it does not reach inside a folder it was given. Said once, for the
   * outermost folder. */
  const except = (on: string) => {
    if (given.some((one) => one.on !== on && within(on, one.on))) return '';
    const start = flat(map).find((spot) => spot.id === on);
    const out = start ? flat(start).flatMap((spot) => (look(spot.id).level ? spot.children.filter((one) => !look(one.id).level) : [])) : [];
    return out.length > 0 ? ` except ${listed(out.map((one) => folder(one.id)))}` : '';
  };
  const names = (writes: boolean) => listed(given.filter((one) => (one.level !== 'read') === writes)
    .map((one) => (one.on === 'root' ? `everything in ${get('root').name}` : folder(one.on)) + except(one.on) + (one.until ? ` until ${day(one.until)}` : '')));
  const [read, write] = [names(false), names(true)];
  const wide = given.some((one) => one.on === 'root' && one.level === 'read');
  return (
    <>
      <b>{name}</b> can {wide
        ? <>open <Mark>{read}</Mark>{write && <>, and change <Mark>{write}</Mark></>}</>
        : <>{write && <>open and change <Mark>{write}</Mark></>}{read && write && ', and '}{read && <>open <Mark>{read}</Mark></>}</>}.{' '}
      {!avatar ? `What ${user(who).name} opens is in each folder's own log.`
        : times === 0 ? 'What it opens is in each folder\'s own log.'
          : <>In 30 days it <mark className="full short">opened things {count(times, 'time')}</mark>, in {count(folders, 'folder')}.</>}
      {hidden && times > 0 && ' What it does in its own folder is not shown.'}
    </>
  );
}

function Way({ icon, what, note, onPress, off = false }: { icon: ReactNode; what: string; note: string; onPress: () => void; off?: boolean }) {
  return (
    <button type="button" className="usr-held usr-press" disabled={off} onClick={onPress}>
      {icon}
      <span className="usr-two"><b>{what}</b><small>{note}</small></span>
    </button>
  );
}

function Loading() {
  return (
    <div className="usr-loading" role="status" aria-label="Loading">
      <div>{[0, 1, 2, 3].map((i) => <i key={i} />)}</div>
      <span /><span />
      <div className="shape">{Array.from({ length: 15 }, (_, i) => <i key={i} />)}</div>
    </div>
  );
}
