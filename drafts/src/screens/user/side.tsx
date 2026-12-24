import { ArrowRight, Ellipsis, Laptop, Lock, type LucideIcon, Monitor, Smartphone } from 'lucide-react';
import type { KeyboardEvent, ReactNode } from 'react';
import { user } from '../../data/people.ts';
import { ago, day, NOW, size } from '../../data/time.ts';
import { Face } from '../../shared/marks.tsx';
import { type At, useHold } from '../../shared/menu.tsx';
import { get, inside, pathOf } from '../../shared/store.ts';
import type { Account, Device } from './data.ts';

/** A row with the same menu from right-click, touch and hold, and a button. */
/** The menu key, and the shortcut keyboards without one use. */
export const byKey = (onMenu: ((at: At) => void) | undefined) => (e: KeyboardEvent) => {
  if (!onMenu || !(e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey))) return;
  e.preventDefault();
  const spot = e.currentTarget.getBoundingClientRect();
  onMenu({ x: spot.left + 24, y: spot.top + 40 });
};

export function Held({ label, open, onMenu, children }: { label: string; open: boolean; onMenu: ((at: At) => void) | undefined; children: ReactNode }) {
  const { ended: _, ...hold } = useHold((at) => onMenu?.(at));
  return (
    <div
      className="usr-held"
      data-menu={open || undefined}
      {...hold}
      onKeyDown={byKey(onMenu)}
      onContextMenu={(e) => {
        if (!onMenu) return;
        e.preventDefault();
        e.stopPropagation();
        onMenu({ x: e.clientX, y: e.clientY });
      }}
    >
      {children}
      {onMenu && (
        <button
          type="button"
          className="icon usr-more"
          aria-label={`More for ${label.slice(0, 60)}`}
          onClick={(e) => {
            const spot = e.currentTarget.getBoundingClientRect();
            onMenu({ x: spot.left, y: spot.bottom });
          }}
        >
          <Ellipsis size={16} />
        </button>
      )}
    </div>
  );
}

export function Who({ id, name, made, by }: { id: string; name: string; made: number; by: string | undefined }) {
  const { is } = user(id);
  return (
    <section className="usr-who">
      <Face id={id} size={56} />
      <div>
        <h2>{name}</h2>
        <p className="muted">{is === 'avatar' ? 'Avatar, an account for an AI' : made === NOW ? 'Joined today' : `Here since ${day(made)}`}</p>
        {by && <p className="muted">{is === 'avatar' ? `Made by ${user(by).name}${made === NOW ? ' today' : `, ${day(made)}`}` : `Invited by ${user(by).name}`}</p>}
      </div>
    </section>
  );
}

const GB = 1_000_000_000;

function partsOf(account: Account, isNew: boolean): { id: string; name: string; bytes: number }[] {
  if (isNew) return [];
  const home = get(`u-${account.id}`);
  const folders = inside(home.id).map((one) => ({ id: one.id, name: one.name, bytes: one.bytes + inside(one.id).reduce((sum, file) => sum + file.bytes, 0) }));
  return [
    ...(folders.length > 0 ? folders : [{ id: home.id, name: 'Files', bytes: home.bytes - account.old - account.trash }]).toSorted((a, b) => b.bytes - a.bytes),
    ...(account.old > 0 ? [{ id: 'old', name: 'Old versions', bytes: account.old }] : []),
    ...(account.trash > 0 ? [{ id: 'trash', name: 'Trash', bytes: account.trash }] : []),
  ];
}

export function spaceOf(account: Account, isNew: boolean) {
  const total = partsOf(account, isNew).reduce((sum, one) => sum + one.bytes, 0);
  const most = account.quota === null ? null : account.quota * GB;
  return { total, most, tight: most !== null && total > most * 0.9 };
}

/** What fills their folder. A person's quota is the one on their folder, so
 * this is a list of what is in it. */
export function Space({ account, isNew, sees, href, onQuota, onAsk }: {
  account: Account;
  isNew: boolean;
  /** False for someone who manages the account and cannot see the files. */
  sees: boolean;
  href: (path: string, extra?: string) => string;
  onQuota?: ((at: At) => void) | undefined;
  onAsk: () => void;
}) {
  const home = get(`u-${account.id}`);
  const { name } = user(account.id);
  const parts = partsOf(account, isNew);
  const { total, most, tight } = spaceOf(account, isNew);
  const limit = account.quota === null ? 'no limit' : `${account.quota} GB`;
  return (
    <section className="usr-space">
      <header>
        <h2>
          {total === 0 ? 'Nothing stored yet' : size(total)}{' '}
          <span className="muted" hidden={total === 0}>
            {account.quota === null ? 'with ' : 'of '}
            {onQuota ? (
              <button type="button" className="usr-quota" aria-label={`Quota, ${limit}. Change it`} onClick={(e) => {
                const spot = e.currentTarget.getBoundingClientRect();
                onQuota({ x: spot.left, y: spot.bottom });
              }}>{limit}</button>
            ) : limit}
          </span>
        </h2>
        {sees && <a className="quiet usr-files" href={href(pathOf(home.id), 'files')}>Open folder<ArrowRight size={14} aria-hidden /></a>}
      </header>
      <div className="usr-bar-of" data-tight={tight || undefined} role="img" aria-label={`${size(total)} used, ${limit}`}>
        {(sees ? parts : [{ id: 'all', name: '', bytes: total }]).map((one, i) => (
          <i key={one.id} data-part={sees ? (['old', 'trash'].includes(one.id) ? 'old' : Math.min(i, 2)) : 0} style={{ width: `${(one.bytes / (most ?? Math.max(total, 1))) * 100}%` }} />
        ))}
      </div>
      {tight && most !== null && (
        <div className="usr-tight">
          <p className="live attention"><span>{size(most - total)} left. New files stop coming in when it is full.</span></p>
          <button type="button" className="button" onClick={onAsk}>Ask Dana for more</button>
        </div>
      )}
      {sees ? parts.map((one, i) => {
        const inner = <><i data-part={['old', 'trash'].includes(one.id) ? 'old' : Math.min(i, 2)} /><b>{one.name}</b><small>{size(one.bytes)}</small></>;
        return ['old', 'trash'].includes(one.id)
          ? <a key={one.id} className="usr-part" href={href('/_/soon', `what=${one.name}`)}>{inner}</a>
          : <a key={one.id} className="usr-part" href={one.id === home.id ? href(pathOf(home.id), 'files') : href(pathOf(one.id))}>{inner}</a>;
      }) : <p className="usr-shut"><Lock size={14} aria-hidden />What is in it is for {name} only.</p>}
      {sees && total === 0 && <p className="muted">{account.id === 'sam' ? 'You have' : `${name} has`} {limit} to fill.</p>}
    </section>
  );
}

const ICON: Record<Device['is'], LucideIcon> = { laptop: Laptop, phone: Smartphone, desktop: Monitor };

export function Devices({ devices, mine, menuOn, onMenu }: {
  devices: Device[];
  /** They are the devices of whoever is looking. */
  mine: boolean;
  menuOn: string | null;
  onMenu: ((one: Device, at: At) => void) | undefined;
}) {
  return (
    <section>
      <h2>Devices</h2>
      {devices.map((one) => {
        const Icon = ICON[one.is];
        const when = one.out ? 'Signed out' : one.here && mine ? 'This one' : one.last === NOW ? 'Now' : ago(one.last);
        return (
          <Held key={one.id} label={one.name} open={menuOn === `device-${one.id}`} onMenu={onMenu && !one.out && !(one.here && mine) ? (at) => onMenu(one, at) : undefined}>
            <Icon size={18} strokeWidth={1.6} aria-hidden />
            <span className="usr-two" data-out={one.out}><b>{one.name}</b><small>{when}{!one.out && one.keeps > 0 && `, keeps ${size(one.keeps)}`}</small></span>
          </Held>
        );
      })}
    </section>
  );
}

export function Facts({ title, facts }: { title: string; facts: { icon: LucideIcon; what: string; note: string }[] }) {
  return (
    <section>
      <h2>{title}</h2>
      {facts.map(({ icon: Icon, what, note }) => (
        <div key={what} className="usr-held">
          <Icon size={18} strokeWidth={1.6} aria-hidden />
          <span className="usr-two"><b>{what}</b><small>{note}</small></span>
        </div>
      ))}
    </section>
  );
}
