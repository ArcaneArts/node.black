import { ArrowUp, Check, Crosshair, X } from 'lucide-react';
import { type RefObject, useEffect, useRef, useState } from 'react';
import { user } from '../../data/people.ts';
import { ago, size } from '../../data/time.ts';
import type { Item } from '../../data/types.ts';
import { Keep, Who } from '../../shared/about.tsx';
import { Face, KIND, LiveText, offlineLive } from '../../shared/marks.tsx';
import { pathOf } from '../../shared/store.ts';
import { say } from '../../shared/toast.tsx';
import type { Line, Place, Thread } from './data.ts';

export interface SideProps {
  item: Item;
  offline: boolean;
  threads: Thread[];
  chosen: string | null;
  /** Where the comment being written will go. */
  place: Place | null;
  /** False with only Read. */
  can: boolean;
  admins: string;
  happened: Line[];
  here: string[];
  /** The version being looked at, if it is not the newest. */
  past: number | null;
  composer: RefObject<HTMLTextAreaElement | null>;
  /** What an older comment points at, when that is no longer the newest version. */
  olderThan: (thread: Thread) => string | null;
  onChoose: (id: string | null) => void;
  onComment: (text: string) => void;
  onReply: (id: string, text: string) => void;
  onDone: (id: string) => void;
  /** Missing where there is nothing to point at. */
  onPoint?: (() => void) | undefined;
  onUnplace: () => void;
  onVersion: (at: number) => void;
  onShare: (item: Item) => void;
}

/** What people said about a file, what happened to it, and who has it. */
export function Side(props: SideProps) {
  const { item, offline, threads, chosen, place, can, admins, happened, here, past, composer } = props;
  const [all, setAll] = useState(false);
  const open = threads.filter((one) => !one.done);
  const live = item.live && item.live.tone !== 'quiet' && offlineLive(item.live, offline);
  const lines = all ? happened : happened.slice(0, 4);

  return (
    <>
      {live && live.tone !== 'attention' && <LiveText live={live} />}
      {open.length > 0 && (
        <section className="file-threads" aria-label="Comments">
          {open.map((one) => <Talk key={one.id} thread={one} on={chosen === one.id} {...props} />)}
        </section>
      )}
      {can ? (
        <section>
          <Compose
            box={composer}
            label={open.length === 0 ? 'Write the first comment' : 'Write a comment'}
            onSend={props.onComment}
            onPoint={place ? undefined : props.onPoint}
            about={place && (
              <span className="file-about">
                <span>{'quote' in place ? place.quote : 'On the spot you picked'}</span>
                <button type="button" className="icon" aria-label="Comment on the whole file instead" onClick={props.onUnplace}><X size={13} /></button>
              </span>
            )}
          />
        </section>
      ) : (
        <section className="file-not">
          <p>You can read this. Commenting and editing need Write.</p>
          <button type="button" className="quiet strong" onClick={() => say(`Asked. ${admins} gets one notice about ${item.name}.`)}>Ask {admins}</button>
        </section>
      )}

      <section className="lately">
        <h3>Lately</h3>
        {lines.map((one) => {
          const inner = (
            <>
              <Face id={one.who} size={20} here={one.now ?? false} />
              <span>{user(one.who).name} {one.did}</span>
              {!one.now && <small>{ago(one.at)}</small>}
            </>
          );
          const { version } = one;
          const key = `${one.who}${one.at}${one.did}`;
          return version === undefined || happened.filter((line) => line.version !== undefined).length < 2 || offline
            ? <p key={key}>{inner}</p>
            : <button key={key} type="button" aria-label={`Show it as it was when ${user(one.who).name} ${one.did}`} data-on={past === version || undefined} onClick={() => props.onVersion(version)}>{inner}</button>;
        })}
        {happened.length > 4 && !all && <button type="button" className="quiet file-all" onClick={() => setAll(true)}>Show all {happened.length}</button>}
      </section>

      <section><Keep item={item} /></section>
      <section><Who item={item} onShare={props.onShare} here={here} /></section>
      <p className="muted mono">{KIND[item.kind]}, {size(item.bytes)}<br />{pathOf(item.id)}</p>
    </>
  );
}

function Talk({ thread, on, can, olderThan, onChoose, onReply, onDone }: { thread: Thread; on: boolean } & SideProps) {
  const first = thread.remarks[0];
  const older = olderThan(thread);
  const quote = thread.place && 'quote' in thread.place ? thread.place.quote : null;
  const box = useRef<HTMLElement>(null);
  useEffect(() => {
    if (on) box.current?.scrollIntoView({ block: 'nearest' });
  }, [on]);
  return (
    <article ref={box} className="file-talk" data-on={on || undefined}>
      <button
        type="button"
        className="file-cover"
        aria-pressed={on}
        aria-label={`${user(first?.who ?? '').name}: ${first?.text}`}
        onClick={() => onChoose(on ? null : thread.id)}
      />
      {thread.remarks.map((one) => (
        <div key={`${one.who}${one.at}${one.text}`} className="file-remark">
          <Face id={one.who} size={24} />
          <p className="file-head"><b>{user(one.who).name}</b><small>{ago(one.at)}</small></p>
          {one === first && quote && <q>{quote}</q>}
          <p>{one.text}</p>
          {one.waiting && <LiveText live={{ tone: 'attention', text: 'Waiting to send' }} />}
          {one === first && older && <small className="file-older">{older}</small>}
        </div>
      ))}
      {can && (
        <button type="button" className="icon file-done" aria-label="Done with this comment" title="Done" onClick={() => onDone(thread.id)}><Check size={16} /></button>
      )}
      {on && can && <Compose label="Reply" onSend={(text) => onReply(thread.id, text)} />}
    </article>
  );
}

function Compose({ label, box, about, onSend, onPoint }: {
  label: string;
  box?: RefObject<HTMLTextAreaElement | null>;
  about?: React.ReactNode;
  onSend: (text: string) => void;
  onPoint?: (() => void) | undefined;
}) {
  const [text, setText] = useState('');
  const send = () => {
    if (!text.trim()) return;
    onSend(text.trim());
    setText('');
  };
  return (
    <form className="file-compose" onSubmit={(e) => { e.preventDefault(); send(); }}>
      {about}
      <div data-value={text}>
        <textarea
          ref={box}
          rows={1}
          value={text}
          placeholder={label}
          aria-label={label}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key !== 'Enter' || e.shiftKey) return;
            e.preventDefault();
            send();
          }}
        />
      </div>
      {onPoint && !text && <button type="button" className="icon" aria-label="Point at a spot in the picture" title="Point at a spot" onClick={onPoint}><Crosshair size={16} /></button>}
      {text.trim() && <button type="submit" className="icon file-send" aria-label="Send"><ArrowUp size={16} /></button>}
    </form>
  );
}
