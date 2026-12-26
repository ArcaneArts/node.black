// Writing a letter: who it goes to, what it is about, and the text.

import { ChevronDown, Maximize2, Minimize2, Paperclip, X } from 'lucide-react';
import { type ReactNode, type Ref, useId, useImperativeHandle, useLayoutEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import './letter.css';
import { type Acts, Act, ActMenu } from './acts.tsx';
import { type Address, Addresses, type Reachable, wrongAddress } from './addresses.tsx';
import { useHost, type WritingHandle } from './host.tsx';
import { PickOne } from './pick.tsx';
import { Status } from './marks.tsx';
import type { Live } from './types.ts';
import { PHONE, useMedia } from './width.ts';
import { size } from './words.ts';

/** What somebody is writing. */
export interface LetterText {
  to: readonly Address[];
  cc: readonly Address[];
  bcc: readonly Address[];
  /** The ID of the address it is from. */
  from?: string | undefined;
  subject: string;
  /** Markdown. */
  text: string;
}

/** Where a letter is written. `under` is below what it answers, `corner` leaves
 * room to go on reading, and `page` has all the room. */
export type LetterSize = 'under' | 'corner' | 'page';

export interface LetterFile {
  id: string;
  name: string;
  bytes?: number | undefined;
  /** From 0 to 1, while it is on its way. */
  progress?: number | undefined;
}

export interface LetterHandle {
  /** Puts the cursor where the next thing has to be filled in. */
  focus: () => void;
}

/** Writes one letter. Give another one another `key`. What is written belongs to whoever draws this: keep it on
 * every `onChange`, so closing it loses nothing. */
export function Letter({ value, onChange, as, onSize, onSend, onClose, answers = false, senders = [], suggest, files = [], onFiles, onNoFile, more = [], quoted, state, busy = false, ref }: {
  value: LetterText;
  onChange: (value: LetterText) => void;
  /** On a phone it is always the page. */
  as: LetterSize;
  /** Another size was asked for. */
  onSize: (as: LetterSize) => void;
  onSend: () => void;
  /** It was put away. The text stays with whoever keeps it. */
  onClose: () => void;
  /** It answers something, so its subject is known. The field stays away until
   * somebody wants to change it. */
  answers?: boolean;
  /** Whom it can be from, if there is a choice. */
  senders?: readonly { id: string; name: string }[];
  /** People to offer, by what was typed. */
  suggest?: (typed: string) => readonly Reachable[];
  files?: readonly LetterFile[];
  /** Files were added, dropped or pasted. Left out, there are none. */
  onFiles?: (files: readonly File[]) => void;
  onNoFile?: (id: string) => void;
  /** Beside Send: send later, throw away. */
  more?: Acts;
  /** What it answers, folded. */
  quoted?: ReactNode;
  /** `Saved`, or what went wrong. */
  state?: Live | undefined;
  busy?: boolean;
  ref?: Ref<LetterHandle>;
}) {
  const phone = useMedia(PHONE);
  const now: LetterSize = phone ? 'page' : as;
  const [others, setOthers] = useState(value.cc.length > 0 || value.bcc.length > 0);
  const [named, setNamed] = useState(!answers || value.subject === '');
  const [unfolded, setUnfolded] = useState(false);
  const box = useRef<HTMLFormElement>(null);
  const to = useRef<{ focus: () => void }>(null);
  const subject = useRef<HTMLInputElement>(null);
  const { Writing } = useHost();
  const text = useRef<HTMLTextAreaElement>(null);
  const writing = useRef<WritingHandle>(null);
  const pick = useRef<HTMLInputElement>(null);
  const id = useId();
  const set = (change: Partial<LetterText>) => onChange({ ...value, ...change });
  const everybody = [...value.to, ...value.cc, ...value.bcc];
  const wrong = everybody.find((one) => wrongAddress(one.address));
  const loading = files.some((one) => one.progress !== undefined);
  const why = everybody.length === 0 ? 'Say who it goes to' : wrong ? `${wrong.address} is not an address` : loading ? 'A file is still on its way' : undefined;

  const body = () => {
    if (writing.current) writing.current.focus();
    else text.current?.focus({ preventScroll: as === 'corner' });
  };
  const focus = () => {
    if (value.to.length === 0) to.current?.focus();
    else if (value.subject === '' && named) subject.current?.focus();
    else body();
  };
  useImperativeHandle(ref, () => ({ focus }));
  // Open at the start of the message, before any signature. Writing carries
  // focus over from its plain field only if the writer is still there.
  useLayoutEffect(() => { body(); }, []);

  const send = () => {
    if (why || busy) return focus();
    onSend();
  };
  // The editor may hold on to the functions it got first.
  const setNow = useRef(set);
  const sendNow = useRef(send);
  setNow.current = set;
  sendNow.current = send;
  const add = (all: FileList | null) => { if (all && all.length > 0) onFiles?.([...all]); };
  return (
    <form
      ref={box} className="nb-write" data-as={now} aria-label={value.subject || 'New letter'}
      onSubmit={(e) => { e.preventDefault(); send(); }}
      onKeyDown={(e) => {
        if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) { e.preventDefault(); e.stopPropagation(); send(); }
        if (e.key === 'Escape' && !e.defaultPrevented) { e.preventDefault(); e.stopPropagation(); onClose(); }
      }}
      onDragOver={(e) => { if (onFiles && e.dataTransfer.types.includes('Files')) { e.preventDefault(); e.stopPropagation(); } }}
      onDrop={(e) => { if (onFiles && e.dataTransfer.files.length > 0) { e.preventDefault(); e.stopPropagation(); add(e.dataTransfer.files); } }}
    >
      <header>
        <h2>{value.subject || 'New letter'}</h2>
        {!phone && <Act quiet do={now === 'page' ? { label: 'Smaller', icon: Minimize2, does: () => onSize('corner') } : { label: 'Whole page', icon: Maximize2, does: () => onSize('page') }} />}
        <Act quiet do={{ label: 'Close', icon: X, does: onClose }} />
      </header>
      <div className="nb-write-in">
        <div className="nb-write-line">
          <Addresses ref={to} lead label="To" value={value.to} suggest={suggest} onChange={(all) => set({ to: all })} tools={(!others || !named) && (
            <>
              {!others && <Act plain do={{ label: 'Cc, Bcc', does: () => setOthers(true) }} />}
              {!named && <Act plain do={{ label: 'Subject', does: () => { flushSync(() => setNamed(true)); subject.current?.focus(); } }} />}
            </>
          )} />
        </div>
        {others && <div className="nb-write-line"><Addresses lead label="Cc" value={value.cc} suggest={suggest} onChange={(all) => set({ cc: all })} /></div>}
        {others && <div className="nb-write-line"><Addresses lead label="Bcc" value={value.bcc} suggest={suggest} onChange={(all) => set({ bcc: all })} /></div>}
        {senders.length > 1 && (
          <div className="nb-write-line nb-write-from">
            <span>From</span><PickOne label="From" options={senders} value={value.from ?? senders[0]?.id ?? null} onPick={(one) => set({ from: one ?? undefined })} />
          </div>
        )}
        {named && (
          <div className="nb-write-line">
            <label htmlFor={`${id}-subject`}>Subject</label>
            <input ref={subject} id={`${id}-subject`} type="text" autoComplete="off" value={value.subject} onChange={(e) => set({ subject: e.target.value })} />
          </div>
        )}
        {Writing ? (
          // It reads the text only when it appears. Another letter needs a `key`.
          <div className="nb-write-rich"><Writing ref={writing} label="Message" start={value.text} enter="breaks" above onText={(to) => setNow.current({ text: to })} onSend={() => sendNow.current()} onFiles={onFiles} /></div>
        ) : (
          <div className="nb-write-text" data-value={value.text}>
            <textarea
              ref={text} aria-label="Message" placeholder="Message" rows={6} value={value.text} onChange={(e) => set({ text: e.target.value })}
              onPaste={(e) => { if (onFiles && e.clipboardData.files.length > 0) { e.preventDefault(); add(e.clipboardData.files); } }}
            />
          </div>
        )}
        {quoted && (
          <div className="nb-write-quoted">
            <button type="button" aria-expanded={unfolded} onClick={() => setUnfolded(!unfolded)}><ChevronDown size={14} aria-hidden />{unfolded ? 'Hide original message' : 'Show original message'}</button>
            {unfolded && <div>{quoted}</div>}
          </div>
        )}
        {files.length > 0 && (
          <ul className="nb-write-files">
            {files.map((one) => (
              <li key={one.id} data-moving={one.progress !== undefined || undefined}>
                <Paperclip size={13} aria-hidden /><b>{one.name}</b>
                <small>{one.progress !== undefined ? `${Math.round(one.progress * 100)}%` : one.bytes !== undefined && size(one.bytes)}</small>
                <button type="button" aria-label={`Leave out ${one.name}`} onClick={() => onNoFile?.(one.id)}><X size={13} /></button>
              </li>
            ))}
          </ul>
        )}
      </div>
      <footer>
        <Act main do={{ label: 'Send', keys: 'Mod+Enter', not: () => (busy ? 'It is on its way' : why), does: send }} />
        {more.length > 0 && <ActMenu acts={more} on={undefined} about="Send" />}
        {onFiles && <Act quiet do={{ label: 'Add files', icon: Paperclip, does: () => pick.current?.click() }} />}
        {onFiles && <input ref={pick} type="file" multiple hidden onChange={(e) => { add(e.target.files); e.target.value = ''; }} />}
        <span className="nb-write-state" aria-live="polite">{state && <Status live={state} />}</span>
      </footer>
    </form>
  );
}
