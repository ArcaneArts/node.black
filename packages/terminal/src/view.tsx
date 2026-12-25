// A terminal on the screen, on a computer and on a phone.

import { Act, Dialog, Printed, say, show, Text } from '@node-black/ui';
import { FitAddon } from '@xterm/addon-fit';
import { SearchAddon } from '@xterm/addon-search';
import { Unicode11Addon } from '@xterm/addon-unicode11';
import { WebLinksAddon } from '@xterm/addon-web-links';
import { Terminal } from '@xterm/xterm';
import '@xterm/xterm/css/xterm.css';
import { ArrowDown, ArrowUp, X } from 'lucide-react';
import { type RefObject, useEffect, useImperativeHandle, useRef, useState, useSyncExternalStore } from 'react';
import { themeOf } from './colors.ts';
import { KeyRow } from './keyrow.tsx';
import { after, type Holding, NOTHING_HELD, special, type Special, typed } from './keys.ts';
import { pasteOf } from './paste.ts';
import type { Session } from './session.ts';
import { touches } from './touch.ts';
import './terminal.css';

/** How large letters can be. */
const [SMALLEST, LARGEST] = [8, 28];
const KEPT = 'nbk-terminal-letters';
/** How much can be scrolled back to. */
const LINES = 10_000;
/** The connection may be gone for this long before anybody hears of it. */
const QUIET = 1_500;

const coarse = () => matchMedia('(pointer: coarse)').matches;
const isMac = () => /Mac|iPhone|iPad/.test(navigator.platform);
function letters(): number {
  const kept = Number(localStorage.getItem(KEPT));
  return kept >= SMALLEST && kept <= LARGEST ? kept : coarse() ? 12 : 13;
}

export interface TerminalHandle {
  focus(): void;
  find(): void;
  /** Shows the text, for choosing some of it with a finger. */
  text(): void;
  paste(): void;
}

export interface TerminalViewProps {
  session: Session;
  /** What it is, for somebody who cannot see it. */
  label: string;
  /** Whether it is the one in sight. The others go on behind it. */
  shown: boolean;
  handle?: RefObject<TerminalHandle | null>;
}

/** Everything that is in it, as text. */
function textOf(term: Terminal): string {
  const { active } = term.buffer;
  let out = '';
  for (let at = 0; at < active.length; at += 1) {
    const line = active.getLine(at);
    if (!line) continue;
    const next = active.getLine(at + 1);
    out += line.translateToString(!next?.isWrapped) + (next?.isWrapped ? '' : '\n');
  }
  return out.trimEnd();
}

function open(address: string) {
  if (/^https?:\/\//i.test(address)) window.open(address, '_blank', 'noopener,noreferrer');
}

/** A link whose words are not its address. Somebody sees where it leads first. */
function ask(address: string) {
  show((close) => (
    <Dialog title="Open this link?" onClose={close} foot={<><Act do={{ label: 'Cancel', does: close }} /><Act main do={{ label: 'Open', does: () => { close(); open(address); } }} /></>}>
      <Text>It leads to {address}</Text>
    </Dialog>
  ));
}

export function TerminalView({ session, label, shown, handle }: TerminalViewProps) {
  const box = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | null>(null);
  const seek = useRef<SearchAddon | null>(null);
  const held = useRef<Holding>(NOTHING_HELD);
  const [holding, setHolding] = useState(NOTHING_HELD);
  const [finding, setFinding] = useState(false);
  const [away, setAway] = useState(false);
  const phase = useSyncExternalStore(session.subscribe, session.now);
  const [touch] = useState(coarse);

  const hold = (to: Holding) => { held.current = to; setHolding(to); };
  const press = (key: Special) => {
    session.type(special(key, held.current, term.current?.modes.applicationCursorKeysMode ?? false));
    hold(after(held.current));
    term.current?.scrollToBottom();
  };
  const paste = (text: string) => {
    const it = term.current;
    if (!it || text === '') return;
    const { bytes, runs } = pasteOf(text, it.modes.bracketedPasteMode);
    if (!runs) return void session.type(bytes);
    show((close) => (
      <Dialog title="Each line will run" onClose={close} foot={<><Act do={{ label: 'Cancel', does: close }} /><Act main do={{ label: 'Paste', does: () => { close(); session.type(bytes); it.focus(); } }} /></>}>
        <Text>What runs in this terminal does not know that you paste, and takes each new line for Enter.</Text>
        <Printed label="What you paste" text={bytes.replace(/\r/g, '\n')} />
      </Dialog>
    ));
  };
  const fromClipboard = () => {
    navigator.clipboard.readText().then(paste, () => say('This browser does not let us read the clipboard'));
  };
  const asText = () => {
    const it = term.current;
    if (!it) return;
    const text = it.getSelection() || textOf(it);
    show((close) => (
      <Dialog title="Text" wide onClose={close} foot={<Act main do={{ label: 'Copy all', does: () => { void navigator.clipboard.writeText(text); say('Copied'); close(); } }} />}>
        <Printed label="Everything in this terminal" text={text} none="Nothing is in it yet" />
      </Dialog>
    ));
  };
  const act = useRef({ paste, asText });
  act.current = { paste, asText };

  useImperativeHandle(handle, () => ({
    focus: () => term.current?.focus(),
    find: () => setFinding(true),
    text: () => act.current.asText(),
    paste: fromClipboard,
  }));

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const it = new Terminal({
      allowProposedApi: true,
      cursorBlink: true,
      fontFamily: getComputedStyle(el).getPropertyValue('--mono') || 'monospace',
      fontSize: letters(),
      lineHeight: 1.15,
      macOptionIsMeta: false,
      minimumContrastRatio: 4.5,
      rightClickSelectsWord: true,
      scrollback: LINES,
      theme: themeOf(el),
      linkHandler: {
        activate: (_, address, range) => {
          const line = it.buffer.active.getLine(range.start.y - 1)?.translateToString() ?? '';
          const words = range.start.y === range.end.y ? line.slice(range.start.x - 1, range.end.x) : '';
          if (words.trim() === address) open(address);
          else ask(address);
        },
      },
    });
    term.current = it;
    const fit = new FitAddon();
    it.loadAddon(fit);
    it.loadAddon(new Unicode11Addon());
    it.unicode.activeVersion = '11';
    it.loadAddon(new WebLinksAddon((_, address) => open(address)));
    seek.current = new SearchAddon();
    it.loadAddon(seek.current);
    it.open(el);
    const stop = new AbortController();
    const { signal } = stop;
    // Faster where many lines go by. Phones draw few, and lose it in the background.
    if (!coarse() && !/^((?!chrome|android).)*safari/i.test(navigator.userAgent)) {
      void import('@xterm/addon-webgl').then(({ WebglAddon }) => {
        if (signal.aborted) return;
        try {
          const gl = new WebglAddon();
          gl.onContextLoss(() => gl.dispose());
          it.loadAddon(gl);
        } catch {
          // It draws without that as well.
        }
      });
    }
    it.textarea?.setAttribute('aria-label', label);
    it.textarea?.setAttribute('autocomplete', 'off');

    const type = (text: string) => {
      const out = typed(text, held.current);
      if (held.current !== NOTHING_HELD) hold(after(held.current));
      session.type(out);
    };
    it.onData(type);
    // Mouse reports in the old way have bytes that are no text.
    it.onBinary((data) => void session.type(data));
    it.onScroll(() => setAway(it.buffer.active.viewportY < it.buffer.active.baseY));
    it.attachCustomKeyEventHandler((e) => {
      if (e.type !== 'keydown') return true;
      const key = e.key.toLowerCase();
      if (isMac()) {
        if (e.metaKey && key === 'f') { e.preventDefault(); setFinding(true); return false; }
        return true;
      }
      if (e.ctrlKey && !e.altKey && key === 'c' && (e.shiftKey || it.hasSelection())) {
        if (it.hasSelection()) void navigator.clipboard.writeText(it.getSelection());
        it.clearSelection();
        e.preventDefault();
        return false;
      }
      // The browser pastes, and we hear of it below.
      if (e.ctrlKey && !e.altKey && key === 'v') return false;
      if (e.ctrlKey && e.shiftKey && key === 'f') { e.preventDefault(); setFinding(true); return false; }
      return true;
    });
    // Keys that the app has uses for belong to the terminal in here.
    el.addEventListener('keydown', (e) => { if (!e.metaKey) e.stopPropagation(); }, { signal });
    el.addEventListener('paste', (e) => {
      e.preventDefault();
      e.stopPropagation();
      act.current.paste(e.clipboardData?.getData('text/plain') ?? '');
    }, { signal, capture: true });
    el.addEventListener('drop', (e) => {
      e.preventDefault();
      act.current.paste(e.dataTransfer?.getData('text/plain') ?? '');
    }, { signal, capture: true });

    let begun = false;
    const size = () => {
      if (el.offsetWidth === 0 || el.offsetHeight === 0) return;
      fit.fit();
      if (begun) return;
      begun = true;
      session.show({
        print: (bytes, done) => it.write(bytes, done),
        clear: (first) => { it.reset(); it.write(first); },
        size: () => ({ rows: it.rows, cols: it.cols }),
      });
    };
    it.onResize(() => session.resize());
    let frame = 0;
    const watch = new ResizeObserver(() => { cancelAnimationFrame(frame); frame = requestAnimationFrame(size); });
    watch.observe(el);
    size();

    const lineHeight = () => (it.element?.querySelector('.xterm-screen')?.clientHeight ?? 0) / it.rows || 16;
    let before = it.options.fontSize ?? 13;
    const letGo = touches(el, {
      line: lineHeight,
      scroll: (lines, { x, y }) => {
        if (it.modes.mouseTrackingMode === 'none' && it.buffer.active.type === 'normal') return it.scrollLines(lines);
        // The program scrolls. It hears of a wheel, or of arrows if it knows none.
        const at = it.element?.querySelector('.xterm-screen');
        for (let left = Math.min(Math.abs(lines), 10); left > 0; left -= 1) {
          at?.dispatchEvent(new WheelEvent('wheel', { deltaY: Math.sign(lines), deltaMode: 1, clientX: x, clientY: y, bubbles: true, cancelable: true }));
        }
      },
      zoom: (by, done) => {
        if (done) {
          before = it.options.fontSize ?? 13;
          localStorage.setItem(KEPT, String(before));
          return;
        }
        const now = Math.round(Math.min(LARGEST, Math.max(SMALLEST, before * by)) * 2) / 2;
        if (now === it.options.fontSize) return;
        it.options.fontSize = now;
        fit.fit();
      },
      hold: () => act.current.asText(),
    });
    const dark = matchMedia('(prefers-color-scheme: dark)');
    const paint = () => { it.options.theme = themeOf(el); };
    dark.addEventListener('change', paint, { signal });
    const themed = new MutationObserver(paint);
    themed.observe(document.documentElement, { attributes: true });

    const wake = () => { if (!document.hidden) session.wake(); };
    addEventListener('online', wake, { signal });
    addEventListener('focus', wake, { signal });
    document.addEventListener('visibilitychange', wake, { signal });
    return () => {
      stop.abort();
      letGo();
      watch.disconnect();
      themed.disconnect();
      cancelAnimationFrame(frame);
      it.dispose();
      term.current = null;
    };
  }, [session, label]);

  useEffect(() => {
    if (shown && !touch) term.current?.focus();
  }, [shown, touch]);

  return (
    <div className="tm" hidden={!shown}>
      <div ref={box} className="tm-screen" data-phase={phase.at} />
      <Notice session={session} />
      {away && !finding && <button type="button" className="tm-end" onClick={() => term.current?.scrollToBottom()}><ArrowDown aria-hidden size={16} />To the end</button>}
      {finding && <Finding seek={seek} onClose={() => { setFinding(false); seek.current?.clearDecorations(); term.current?.focus(); }} />}
      {touch && (
        <KeyRow
          holding={holding} onHold={hold} onKey={press}
          onType={(text) => { session.type(typed(text, held.current)); hold(after(held.current)); }}
          onPaste={fromClipboard}
          onKeyboard={() => (document.activeElement === term.current?.textarea ? term.current?.blur() : term.current?.focus())}
        />
      )}
    </div>
  );
}

/** What somebody has to know about the connection. */
function Notice({ session }: { session: Session }) {
  const phase = useSyncExternalStore(session.subscribe, session.now);
  const [late, setLate] = useState(false);
  const since = phase.at === 'lost' ? phase.since : undefined;
  // Most of the time it is back before anybody noticed.
  useEffect(() => {
    setLate(false);
    if (since === undefined) return;
    const timer = setTimeout(() => setLate(true), Math.max(0, since + QUIET - Date.now()));
    return () => clearTimeout(timer);
  }, [since]);
  if (phase.at === 'lost' && late) return <p className="tm-notice" role="status">The connection is gone. Trying again. What you type now is not sent.</p>;
  if (phase.at === 'taken') return <p className="tm-notice" role="status">It is open on another device now. <button type="button" onClick={() => session.take()}>Go on here</button></p>;
  if (phase.at === 'ended') return <p className="tm-notice" role="status">It is over: {phase.why}</p>;
  if (phase.at === 'over') return <p className="tm-notice" role="status">{phase.why ?? (phase.code === 0 ? 'It is over' : `It ended with ${phase.code}`)}</p>;
  return null;
}

function Finding({ seek, onClose }: { seek: RefObject<SearchAddon | null>; onClose: () => void }) {
  const [text, setText] = useState('');
  const [none, setNone] = useState(false);
  const go = (back: boolean, what = text, typing = false) => {
    const found = what === '' || (back ? seek.current?.findPrevious(what) : seek.current?.findNext(what, { incremental: typing }));
    setNone(found === false);
  };
  return (
    <div className="tm-find" role="search">
      <input
        autoFocus type="text" value={text} aria-label="Find in this terminal" placeholder="Find" autoCapitalize="off" autoCorrect="off" spellCheck={false} data-none={none || undefined}
        onChange={(e) => { setText(e.target.value); go(true, e.target.value, true); }}
        onKeyDown={(e) => { if (e.key === 'Enter') go(!e.shiftKey); if (e.key === 'Escape') onClose(); }}
      />
      <button type="button" aria-label="The one before" onClick={() => go(true)}><ArrowUp size={16} /></button>
      <button type="button" aria-label="The next one" onClick={() => go(false)}><ArrowDown size={16} /></button>
      <button type="button" aria-label="Close" onClick={onClose}><X size={16} /></button>
    </div>
  );
}
