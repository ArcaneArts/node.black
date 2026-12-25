import { ArrowUp, Clock, Paperclip, X } from 'lucide-react';
import { type ReactNode, type Ref, useEffect, useId, useImperativeHandle, useLayoutEffect, useRef, useState } from 'react';
import './compose.css';
import { type Offer, useHost, type WritingHandle } from './host.tsx';
import { LeadMark } from './marks.tsx';
import { size } from './words.ts';

export type { Offer } from './host.tsx';

export interface ComposeHandle {
  focus: () => void;
  /** Puts something where the cursor is, such as an emoji. */
  put: (text: string) => void;
  /** Puts something else in the place of words that are there, such as a link in
   * the place of a path. */
  swap: (words: string, by: string) => void;
  /** Adds files, such as those dropped on the page around it. */
  add: (files: Iterable<File>) => void;
}

/** A bar for writing: a comment, a reply, a chat message. For a whole document
 * use the editor. */
export function Compose({ label, onSend, onLater, start = '', onText, onTyping, onUp, enter = 'sends', files = false, suggest, about, onNotAbout, tools, busy = false, not, ref }: {
  /** Shown while it is empty: `Write a comment`, `Message #harbor`. */
  label: string;
  /** Return false to keep what was written. */
  onSend: (text: string, files: readonly File[]) => void | boolean;
  /** Beside Send, once something is written: asks when. Call `sent` after they
   * said it, and the bar is empty again. */
  onLater?: ((text: string, files: readonly File[], sent: () => void) => void) | undefined;
  /** An unfinished text from before. Only read when the bar appears. */
  start?: string;
  /** Called for every change, to keep it or to say that someone is typing. */
  onText?: (text: string) => void;
  /** Somebody is writing. Called at most every three seconds, so it can be sent
   * to others as it is. */
  onTyping?: () => void;
  /** Up, while nothing is written: usually to edit the last message. Show its
   * text by giving the bar another `key` and `start`. */
  onUp?: () => void;
  /** `breaks` for longer texts: Enter makes a new line, and Command+Enter
   * sends. */
  enter?: 'sends' | 'breaks';
  /** Files can be added, dropped and pasted. */
  files?: boolean;
  /** What to offer after a sign: `{ '@': people, '/': commands }`. */
  suggest?: Readonly<Record<string, (typed: string) => readonly Offer[]>>;
  /** What it answers or points at, such as a quote. */
  about?: ReactNode;
  onNotAbout?: () => void;
  /** `<Act quiet …/>`, shown while nothing is written. */
  tools?: ReactNode;
  busy?: boolean;
  /** Why this person cannot write here. Takes the place of the bar. */
  not?: ReactNode;
  ref?: Ref<ComposeHandle>;
}) {
  const [text, setText] = useState(start);
  // The editor can finish replacing a pasted link and receive Enter before
  // React has drawn the change. Send exactly what the editor just wrote.
  const draft = useRef(start);
  const [added, setAdded] = useState<readonly File[]>([]);
  const [at, setAt] = useState(0);
  const [cut, setCut] = useState<{ sign: string; from: number; typed: string } | null>(null);
  /** The list of a file input, a drop or the clipboard is empty again right after
   * the event, and React may ask for it later than that. */
  const add = (all: Iterable<File>) => {
    const files = [...all];
    setAdded((now) => [...now, ...files]);
  };
  const { Writing } = useHost();
  const writing = useRef<WritingHandle>(null);
  const box = useRef<HTMLTextAreaElement>(null);
  const pick = useRef<HTMLInputElement>(null);
  const list = useId();
  const typed = useRef(Number.NEGATIVE_INFINITY);
  /** Where the cursor goes once the chosen word has been drawn. */
  const caret = useRef<number | null>(null);
  useLayoutEffect(() => {
    if (caret.current === null) return;
    box.current?.setSelectionRange(caret.current, caret.current);
    caret.current = null;
  }, [text]);
  useImperativeHandle(ref, () => ({
    focus: () => (writing.current ?? box.current)?.focus(),
    put: (some) => {
      if (writing.current) return writing.current.put(some);
      const el = box.current;
      if (!el) return;
      const [from, to] = [el.selectionStart, el.selectionEnd];
      caret.current = from + some.length;
      write(el.value.slice(0, from) + some + el.value.slice(to));
      el.focus();
    },
    swap: (words, by) => {
      if (writing.current) return writing.current.swap(words, by);
      const from = text.lastIndexOf(words);
      if (from >= 0 && words !== '') write(text.slice(0, from) + by + text.slice(from + words.length));
    },
    add: (all) => add(all),
  }));
  const offers = (cut && suggest?.[cut.sign]?.(cut.typed).slice(0, 7)) || [];
  const chosen = offers[Math.min(at, offers.length - 1)];
  useEffect(() => setAt(0), [cut?.typed]);

  if (not !== undefined) return <div className="nb-compose-not">{not}</div>;

  const write = (to: string) => {
    draft.current = to;
    setText(to);
    onText?.(to);
    if (onTyping && to.trim() !== '' && performance.now() - typed.current > 3000) {
      typed.current = performance.now();
      onTyping();
    }
  };
  /** Looks back from the cursor for a sign that starts a word. */
  const look = (el: HTMLTextAreaElement) => {
    const before = el.value.slice(0, el.selectionStart);
    const from = before.search(/(?:^|\s)\S*$/);
    const word = before.slice(from).trimStart();
    const sign = word[0] ?? '';
    const start = before.length - word.length;
    // A command only counts at the very beginning.
    setCut(suggest?.[sign] && !(sign === '/' && start > 0) ? { sign, from: start, typed: word.slice(1) } : null);
  };
  const take = (one: Offer) => {
    if (!cut) return;
    const word = `${cut.sign}${one.text ?? one.name} `;
    write(text.slice(0, cut.from) + word + text.slice(cut.from + cut.typed.length + 1));
    setCut(null);
    caret.current = cut.from + word.length;
    box.current?.focus();
  };
  const canSend = (words: string) => !busy && (words.trim() !== '' || added.length > 0);
  const can = canSend(text);
  const send = () => {
    if (!canSend(draft.current) || onSend(draft.current.trim(), added) === false) return;
    sent();
  };
  const sent = () => {
    write('');
    writing.current?.clear();
    // The next message says so again at once.
    typed.current = Number.NEGATIVE_INFINITY;
    setAdded([]);
    setCut(null);
  };
  return (
    <form
      className="nb-compose"
      onSubmit={(e) => { e.preventDefault(); send(); }}
      // A button here leaves the cursor where it is. On a phone the keyboard stays
      // open, and Send does not move away from under the finger.
      onMouseDown={(e) => { if ((e.target as Element).closest('button')) e.preventDefault(); }}
      onDragOver={(e) => files && e.dataTransfer.types.includes('Files') && (e.preventDefault(), e.stopPropagation())}
      onDrop={(e) => {
        if (!files || e.dataTransfer.files.length === 0) return;
        e.preventDefault();
        e.stopPropagation();
        add(e.dataTransfer.files);
      }}
    >
      {about && (
        <div className="nb-compose-about">
          <span>{about}</span>
          {onNotAbout && <button type="button" className="nb-act" data-kind="icon" aria-label="Not about this" onClick={onNotAbout}><X size={13} /></button>}
        </div>
      )}
      {added.length > 0 && (
        <ul className="nb-compose-files">
          {added.map((one, i) => <li key={`${one.name}${i}`}><Paperclip size={13} aria-hidden /><b>{one.name}</b><small>{size(one.size)}</small><button type="button" aria-label={`Leave out ${one.name}`} onClick={() => setAdded(added.filter((other) => other !== one))}><X size={13} /></button></li>)}
        </ul>
      )}
      {files && (
        <>
          <button type="button" className="nb-act" data-kind="icon" aria-label="Add files" title="Add files" onClick={() => pick.current?.click()}><Paperclip size={17} /></button>
          <input ref={pick} type="file" multiple hidden onChange={(e) => { add(e.target.files ?? []); e.target.value = ''; }} />
        </>
      )}
      {Writing ? (
        <div className="nb-compose-writing">
          <Writing ref={writing} label={label} start={start} enter={enter} suggest={suggest} onText={write} onSend={send} onUp={onUp} onFiles={files ? add : undefined} />
        </div>
      ) : <div className="nb-compose-text" data-value={text}>
        <textarea
          ref={box}
          rows={1}
          value={text}
          placeholder={label}
          aria-label={label}
          aria-autocomplete={suggest ? 'list' : undefined}
          aria-controls={offers.length > 0 ? list : undefined}
          aria-activedescendant={chosen && offers.length > 0 ? `${list}-${chosen.id}` : undefined}
          onChange={(e) => { write(e.target.value); look(e.target); }}
          onSelect={(e) => look(e.currentTarget)}
          onBlur={() => setCut(null)}
          onPaste={(e) => {
            if (!files || e.clipboardData.files.length === 0) return;
            e.preventDefault();
            add(e.clipboardData.files);
          }}
          onKeyDown={(e) => {
            // Someone is still putting a character together.
            if (e.nativeEvent.isComposing) return;
            if (chosen && offers.length > 0) {
              if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
                e.preventDefault();
                return setAt((now) => (now + (e.key === 'ArrowDown' ? 1 : -1) + offers.length) % offers.length);
              }
              if (e.key === 'Enter' || e.key === 'Tab') {
                e.preventDefault();
                return take(chosen);
              }
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                return setCut(null);
              }
            }
            if (e.key === 'ArrowUp' && onUp && text === '' && !e.shiftKey && !e.metaKey && !e.altKey) {
              e.preventDefault();
              return onUp();
            }
            if (e.key !== 'Enter' || e.shiftKey || (enter === 'breaks' && !e.metaKey && !e.ctrlKey)) return;
            e.preventDefault();
            send();
          }}
        />
      </div>}
      {!can && tools}
      {can && onLater && <button type="button" className="nb-act" data-kind="icon" aria-label="Send later" title="Send later" onClick={() => onLater(draft.current.trim(), added, sent)}><Clock size={16} /></button>}
      {can && <button type="submit" className="nb-act nb-send" data-kind="icon" data-main aria-label="Send"><ArrowUp size={16} /></button>}
      {offers.length > 0 && (
        <div className="nb-menu nb-glass nb-offers" id={list} role="listbox" aria-label="Suggestions">
          {offers.map((one) => (
            <div key={one.id} id={`${list}-${one.id}`} role="option" aria-selected={one === chosen} data-highlighted={one === chosen ? '' : undefined} onPointerDown={(e) => { e.preventDefault(); take(one); }}>
              <LeadMark lead={one} size={16} /><span>{one.name}</span>{one.note && <small>{one.note}</small>}
            </div>
          ))}
        </div>
      )}
    </form>
  );
}
