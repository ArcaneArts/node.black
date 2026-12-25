import { Check } from 'lucide-react';
import type { ReactNode } from 'react';
import './poll.css';
import { useHost } from './host.tsx';
import { Faces } from './marks.tsx';
import { count } from './words.ts';

export interface PollOption {
  id: string;
  name: string;
  /** The IDs of everyone who picked it. */
  who: readonly string[];
}

/** A question to everybody, with what they said so far. A press picks an answer,
 * and one more takes it back. */
export function Poll({ label, options, many = false, note, onPick }: {
  /** The question. */
  label: string;
  options: readonly PollOption[];
  /** More than one answer. */
  many?: boolean;
  /** Under it, after how many have answered: `until Friday`. */
  note?: ReactNode;
  /** Left out when it is over. */
  onPick?: ((ids: readonly string[]) => void) | undefined;
}) {
  const { me, person } = useHost();
  const mine = options.filter((one) => one.who.includes(me)).map((one) => one.id);
  const people = new Set(options.flatMap((one) => one.who)).size;
  const most = Math.max(...options.map((one) => one.who.length));
  const pick = (id: string) => {
    const on = mine.includes(id);
    onPick?.(on ? mine.filter((one) => one !== id) : many ? [...mine, id] : [id]);
  };
  return (
    <div className="nb-poll" data-over={!onPick || undefined}>
      <div role={many ? 'group' : 'radiogroup'} aria-label={label}>
        {options.map(({ id, name, who }) => (
          <button
            key={id} type="button" role={many ? 'checkbox' : 'radio'} aria-checked={mine.includes(id)} disabled={!onPick} data-first={(!onPick && who.length > 0 && who.length === most) || undefined}
            title={who.length > 0 ? who.map((one) => person(one).name).join(', ') : undefined} style={{ '--share': people === 0 ? 0 : who.length / people }} onClick={() => pick(id)}
          >
            <i aria-hidden>{mine.includes(id) && <Check size={12} strokeWidth={3} />}</i>
            <span>{name}</span>
            {who.length > 0 && <Faces who={who.slice(0, 3)} size="small" />}
            <b>{who.length}</b>
          </button>
        ))}
      </div>
      <small>{people === 0 ? 'Nobody has answered' : `${count(people, 'person', 'people')} answered`}{note && <>, {note}</>}</small>
    </div>
  );
}
