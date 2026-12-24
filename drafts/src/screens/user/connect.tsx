import { Check, Copy, Diamond, KeyRound, Terminal } from 'lucide-react';
import { Fragment, useEffect, useRef, useState } from 'react';
import { user } from '../../data/people.ts';
import { minutesAgo, NOW } from '../../data/time.ts';
import type { Level } from '../../data/types.ts';
import { Face } from '../../shared/marks.tsx';
import { Overlay } from '../../shared/overlay.tsx';
import { atPath, inside } from '../../shared/store.ts';
import { ADDRESS, type Connection } from './data.ts';
import { Reach } from './map.tsx';
import { covers, listed, said, type Spot, through, without, withIt } from './reach.ts';

export type Step = 'address' | 'choose' | 'key' | 'made';
export const isStep = (text: string): text is Step => ['address', 'choose', 'key', 'made'].includes(text);

export const addressOf = (who: string) => (user(who).is === 'avatar' ? `${ADDRESS}/${who}` : ADDRESS);

function useCopy(): [boolean, (text: string) => void] {
  const [copied, setCopied] = useState(false);
  return [copied, (text) => {
    navigator.clipboard?.writeText(text).catch(() => {});
    setCopied(true);
  }];
}

/** An address or a key, ready to be taken somewhere else. */
export function Copied({ text, onCopy, narrow = false }: {
  text: string;
  onCopy?: () => void;
  /** Only an icon, to leave room for the address. */
  narrow?: boolean;
}) {
  const [copied, copy] = useCopy();
  return (
    <div className="usr-copy">
      <code>{text.split(/(?<=\w\/)/).map((part) => <Fragment key={part}>{part}<wbr /></Fragment>)}</code>
      <button type="button" className={narrow ? 'icon' : 'button'} aria-label={copied ? 'Copied' : 'Copy'} onClick={() => { copy(text); onCopy?.(); }}>
        {copied ? <Check size={15} /> : <Copy size={15} />}{!narrow && (copied ? 'Copied' : 'Copy')}
      </button>
    </div>
  );
}

/** Connecting an AI or a script, and later changing what one can reach. */
export function Connect({ who, viewer, map, start, pick, changing, onClose, onDone }: {
  who: string;
  viewer: string;
  map: Spot;
  start: Step;
  /** A path that is already chosen, for a picture. */
  pick?: string | null;
  changing?: Connection | undefined;
  onClose: () => void;
  onDone: (one: Pick<Connection, 'name' | 'kind' | 'reach' | 'level'>) => void;
}) {
  const avatar = user(who).is === 'avatar';
  const [step, setStep] = useState(start);
  const [kind, setKind] = useState<Connection['kind']>(changing?.kind ?? (start === 'key' || start === 'made' ? 'key' : 'app'));
  const [name, setName] = useState(changing?.name ?? (start === 'made' ? 'backup script' : start === 'choose' ? 'Claude' : ''));
  const [reach, setReach] = useState<string[]>(() => {
    const item = pick ? atPath(pick) : undefined;
    return changing?.reach ?? (item ? [item.id] : start === 'made' ? ['photos'] : []);
  });
  const [level, setLevel] = useState<Exclude<Level, 'admin'>>(changing?.level ?? 'read');
  const [waiting, setWaiting] = useState(false);

  // Pretends an app shows up once its address has been copied.
  useEffect(() => {
    if (!waiting) return;
    const timer = setTimeout(() => {
      setKind('app');
      setName('Claude');
      if (!avatar) return setStep('choose');
      onDone({ name: `${user(viewer).name}'s laptop`, kind: 'app', reach: ['root'], level: 'write' });
      onClose();
    }, 1800);
    return () => clearTimeout(timer);
  }, [waiting]);

  // A keyboard should start in the name. On a phone that would cover the rest.
  const field = useRef<HTMLInputElement>(null);
  const top = useRef<HTMLDivElement>(null);
  const [first] = useState(step);
  useEffect(() => {
    if (step !== first) (matchMedia('(hover: hover)').matches ? (field.current ?? top.current) : top.current)?.focus();
  }, [step]);

  const key = kind === 'key';
  const makeKey = () => {
    setKind('key');
    setName('');
    setStep('choose');
  };
  const own = `u-${who}`;
  const holds = inside(own).map((one) => one.name);
  const title = changing ? 'What it can reach' : step === 'made' ? 'Your key' : step === 'address' ? 'Connect an AI' : key ? 'A key for a script' : 'Claude wants to connect';

  return (
    <Overlay title={title} lead={step === 'address' ? undefined : key ? <KeyRound size={18} /> : undefined} open onClose={onClose} wide focus={matchMedia('(hover: hover)').matches && !changing ? field : undefined}>
      <div ref={top} tabIndex={-1} className="usr-steps">
      {step === 'address' && (
        <div className="usr-step">
          <p>{avatar ? `Paste this address into an AI app. Whatever connects here becomes ${user(who).name} and can use everything shared with it.` : 'Paste this address into your AI app. It brings you back here, and you choose which folders it may use.'}</p>
          <Copied text={addressOf(who)} onCopy={() => setWaiting(true)} />
          <p className="live moving usr-wait"><i className="usr-dot" /><span>{waiting ? 'Waiting for the app' : 'Copy it, then connect from the app'}</span></p>
          <button type="button" className="usr-way" onClick={makeKey}>
            <Terminal size={18} strokeWidth={1.7} aria-hidden />
            <b>Make a key instead</b>
            <small>For a script that cannot open a browser</small>
          </button>
          {!avatar && (
            <p className="usr-way as-text">
              <Face id="claude" size={20} />
              <b>For an AI the whole team works with</b>
              <small>Ask Dana for an account of its own. It starts with nothing, and people share folders with it.</small>
            </p>
          )}
        </div>
      )}

      {(step === 'choose' || step === 'key') && (
        <form
          className="usr-step"
          onSubmit={(e) => {
            e.preventDefault();
            if (!name.trim() || (!avatar && reach.length === 0)) return;
            onDone({ name: name.trim(), kind, reach: avatar ? ['root'] : reach, level: avatar ? 'write' : level });
            if (key && !changing) setStep('made');
            else onClose();
          }}
        >
          <label className="usr-field">
            <span>Name</span>
            <input ref={field} value={name} placeholder={key ? 'backup script' : 'Claude'} spellCheck={false} onChange={(e) => setName(e.target.value)} />
            <small>History will say "{user(who).name}{avatar ? '"' : `, through ${name.trim().slice(0, 60) || '…'}"`}</small>
          </label>
          {!avatar && (
            <>
              <div className="usr-field">
                <span>What may it do?</span>
                <div className="usr-either" role="radiogroup" aria-label="What may it do?">
                  {(['read', 'write'] as const).map((one) => (
                    <button key={one} type="button" role="radio" aria-checked={level === one} onClick={() => setLevel(one)}>
                      {one === 'read' ? 'Only open things' : 'Open and change things'}
                    </button>
                  ))}
                </div>
                <small>Either way it can never decide who has access.</small>
              </div>
              <div className="usr-field">
                <span>Which folders may it use?</span>
                <small>Press a folder to add it, with everything in it. Press again to leave it out.</small>
                <Reach
                  map={map}
                  label="Folders it may use"
                  picks
                  look={(id) => ({ level: through(who, reach, level, id) })}
                  onPress={({ id, closed }) => !closed && setReach((now) => (covers(now, id) ? without(now, id, map) : withIt(now, id)))}
                />
              </div>
            </>
          )}
          <footer>
            <span className="muted">
              {avatar ? `It can use everything shared with ${user(who).name}.` : reach.length === 0 ? 'Nothing chosen yet' : `It can ${level === 'read' ? 'open' : 'open and change'} ${said(reach, map, who, who)}.`}
              {!avatar && covers(reach, own) && holds.length > 0 && <span className="live attention"><Diamond size={12} aria-hidden /><span>Your own folder holds {listed(holds)}.</span></span>}
            </span>
            <button type="button" className="button" onClick={onClose}>Cancel</button>
            <button type="submit" className="button main" disabled={!name.trim() || (!avatar && reach.length === 0)}>{changing ? 'Save' : key ? 'Make the key' : 'Connect'}</button>
          </footer>
        </form>
      )}

      {step === 'made' && (
        <div className="usr-step">
          <p>This is the only time it is shown. Put it where {name || 'the script'} can read it.</p>
          <Copied text="nbk_4mT9wQzL7vXc2RkEo8JhYs5BnAf3UdPg" />
          <p className="muted">It can {avatar ? `use everything shared with ${user(who).name}` : `${level === 'read' ? 'open' : 'open and change'} ${said(reach, map, who, who)}`}. If you lose it, cut it off and make another.</p>
          <footer><button type="button" className="button main" onClick={onClose}>Done</button></footer>
        </div>
      )}
      </div>
    </Overlay>
  );
}

let made = 0;
export const connected = (one: Pick<Connection, 'name' | 'kind' | 'reach' | 'level'>, by?: string): Connection => ({
  ...one, id: `new-${made++}`, made: NOW, last: minutesAgo(0), opened: {}, changes: [], ...(by ? { by } : {}),
});
