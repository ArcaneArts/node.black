import { useState } from 'react';
import { user } from '../../data/people.ts';
import { clock, day } from '../../data/time.ts';
import { device, Face } from '../../shared/marks.tsx';
import { Page } from './words.tsx';
import type { Fork, Version } from './data.ts';

type Which = 'mine' | 'theirs';

/** Two people changed one file while apart. Both copies, side by side, with
 * what is different marked in each. */
export function Pick({ fork, me, phone, not, onPick }: {
  fork: Fork;
  me: string;
  phone: boolean;
  not?: string | undefined;
  onPick: (which: Which) => void;
}) {
  const [shown, setShown] = useState<Which>('mine');
  const whose = (one: Version, start = false) => (one.by === me ? (start ? 'Yours' : 'yours') : `${user(one.by).name}'s`);
  const copy = (which: Which) => {
    const one = fork[which];
    const other = fork[which === 'mine' ? 'theirs' : 'mine'];
    return (
      <article key={which} className="file-copy" aria-label={whose(one, true)}>
        <header>
          {!phone && <Face id={one.by} size={26} />}
          <p>
            {!phone && <b>{whose(one, true)}</b>}
            <small>{day(one.at)}, {clock(one.at)}{which === 'mine' && one.by === me ? `, on ${device()}` : ''}</small>
          </p>
          <button type="button" className={`button${phone ? ' main' : ''}`} disabled={not !== undefined} title={not} onClick={() => onPick(which)}>Keep {whose(one)}</button>
        </header>
        <Page text={one.text?.() ?? ''} before={other.text?.() ?? ''} />
      </article>
    );
  };
  return (
    <div className="file-pick">
      {phone && (
        <div className="themes" role="radiogroup" aria-label="Which copy to look at">
          {(['mine', 'theirs'] as const).map((which) => (
            <button key={which} type="button" role="radio" aria-checked={shown === which} onClick={() => setShown(which)}>{whose(fork[which], true)}</button>
          ))}
        </div>
      )}
      <div className="file-copies">{phone ? copy(shown) : <>{copy('mine')}{copy('theirs')}</>}</div>
    </div>
  );
}
