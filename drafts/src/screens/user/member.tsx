import { Lock, UserRoundPlus } from 'lucide-react';
import { ACTIVITY, SHARES } from '../../data/access.ts';
import { user } from '../../data/people.ts';
import { ago, day } from '../../data/time.ts';
import type { Level } from '../../data/types.ts';
import { Face, KindIcon } from '../../shared/marks.tsx';
import { get, pathOf, sharesOn } from '../../shared/store.ts';
import { levelOf } from './reach.ts';

const MAY: Record<Level, string> = { read: 'can open it', write: 'can change it', admin: 'decides who gets in' };

/** Someone else, seen by an ordinary member: who they are, and what you both
 * have. */
export function Member({ id, viewer, name, made, offline, href, onShare }: {
  id: string;
  viewer: string;
  name: string;
  made: number;
  offline: boolean;
  href: (path: string, extra?: string) => string;
  onShare: () => void;
}) {
  const live = get(`u-${id}`).live;
  const both = SHARES.filter((one) => one.who === id && get(one.on).parent !== 'users' && levelOf(viewer, one.on) && sharesOn(one.on).find((best) => best.who === id)?.on === one.on)
    .toSorted((a, b) => Number(a.on === 'root') - Number(b.on === 'root'));
  const lately = (on: string) => ACTIVITY.filter((one) => one.on === on && one.who === id && !one.did.includes('now')).toSorted((a, b) => b.at - a.at)[0];
  return (
    <div className="usr-member">
      <Face id={id} size={96} ring={live !== undefined && !offline} />
      <h2 title={name}>{name}</h2>
      <p className="muted">Here since {day(made)}{live && live.tone !== 'moving' && live.person && !offline ? `. ${live.text} now` : ''}</p>
      <button type="button" className="button main" disabled={offline} onClick={onShare}><UserRoundPlus size={16} />Share something with {user(id).name}</button>

      <h3>What you both have</h3>
      {both.map((one) => {
        const last = lately(one.on);
        const path = pathOf(one.on);
        return (
          <a key={one.on} className="usr-both" href={href(path)}>
            <KindIcon item={get(one.on)} size={20} />
            <span className="usr-two">
              <b>{one.on === 'root' ? get('root').name : path.slice(1)}</b>
              <small>{last ? `${user(id).name} ${last.did}, ${ago(last.at)}` : 'Nothing lately'}</small>
            </span>
            <span className="muted">{user(id).name} {MAY[one.level]}</span>
          </a>
        );
      })}
      <p className="usr-shut"><Lock size={14} aria-hidden />{user(id).name}'s own folder is for {user(id).name} only.</p>
    </div>
  );
}
