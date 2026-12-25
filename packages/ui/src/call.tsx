// A call: the small bar that stays while somebody looks at other pages, the page
// with everybody in it, and what stands there while it rings.

import { MicOff, Phone, PhoneOff, X } from 'lucide-react';
import { type ReactNode, useEffect, useLayoutEffect, useReducer, useRef, useState } from 'react';
import './call.css';
import { Act, type Action, type Acts, type Once } from './acts.tsx';
import { useHost, useLink } from './host.tsx';
import { FaceAt, Status } from './marks.tsx';
import type { Live } from './types.ts';
import { listed } from './words.ts';

/** Somebody in a call. */
export interface Caller {
  /** One for each screen, because the same person can be in it twice. */
  id: string;
  /** The ID of a user. */
  who: string;
  you?: boolean | undefined;
  speaking?: boolean | undefined;
  /** Nobody hears them, because they turned their microphone off. */
  silent?: boolean | undefined;
  /** What is wrong, or still on its way. Nothing while all is well. */
  live?: Live | undefined;
  /** What their camera sees. Their face without it. */
  camera?: MediaStream | undefined;
  /** The screen they show. */
  screen?: MediaStream | undefined;
}

/** How long it has been going on, in minutes. */
function Since({ at }: { at: number }) {
  const { now } = useHost();
  const [, again] = useReducer((n: number) => n + 1, 0);
  useEffect(() => {
    const timer = setInterval(again, 10_000);
    return () => clearInterval(timer);
  }, []);
  const minutes = Math.max(0, Math.floor((now() - at) / 60_000));
  return <>{minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`}</>;
}

function CallerFace({ caller, px }: { caller: Caller; px: number }) {
  return (
    <span className="nb-caller" data-speaking={caller.speaking || undefined} data-away={caller.live !== undefined || undefined}>
      <FaceAt who={caller.who} px={px} />
      {caller.silent && <MicOff className="nb-caller-silent" size={11} aria-hidden />}
    </span>
  );
}

/** What somebody does all the time in a call, and leaving it. */
function Does({ acts, leave }: { acts: Acts; leave: Once }) {
  return (
    <div className="nb-call-does">
      {acts.map((one) => one !== '-' && <Act key={one.id} quiet do={one as Action} on={undefined} />)}
      <span className="nb-call-leave"><Act quiet do={{ icon: PhoneOff, ...leave }} /></span>
    </div>
  );
}

/** The call somebody is in, for the `during` of a `Shell`. On a phone it is one
 * line above the tabs, and the rest is on the page of the call. */
export function CallBar({ name, to, started, callers, live, acts, leave }: {
  /** Where the call is, such as the name of a channel. */
  name: string;
  /** The page with everybody in it. */
  to: string;
  started: number;
  callers: readonly Caller[];
  /** Takes the place of the time: a connection that broke, a screen that
   * somebody shows. */
  live?: Live | undefined;
  /** The first one is the microphone. On a phone the others are left out. */
  acts: Acts;
  leave: Once;
}) {
  const link = useLink();
  const { person } = useHost();
  return (
    <section className="nb-call" aria-label={`Call in ${name}`}>
      <a className="nb-call-where" {...link(to)} title={`${listed(callers.map((one) => person(one.who).name))}. Open the call.`}>
        <span className="nb-call-faces">
          {callers.slice(0, 4).map((one) => <CallerFace key={one.id} caller={one} px={24} />)}
          {callers.length > 4 && <small>+{callers.length - 4}</small>}
        </span>
        <span className="nb-call-name">
          <b>{name}</b>
          <small>{live ? <Status live={live} /> : <Since at={started} />}</small>
        </span>
      </a>
      <Does acts={acts} leave={leave} />
    </section>
  );
}

/** Moving pictures, as they come. */
function Moving({ of, mirrored = false }: { of: MediaStream; mirrored?: boolean | undefined }) {
  const at = useRef<HTMLVideoElement>(null);
  useLayoutEffect(() => {
    const video = at.current;
    if (!video) return;
    video.srcObject = of;
    void video.play().catch(() => {});
    return () => { video.srcObject = null; };
  }, [of]);
  // Only what looks at them is a mirror, and not the one on the back of a phone.
  const back = of.getVideoTracks()[0]?.getSettings().facingMode === 'environment';
  // The sound comes another way, so that it goes on without this page.
  return <video ref={at} autoPlay playsInline muted data-mirrored={(mirrored && !back) || undefined} />;
}

interface Tile {
  id: string;
  caller: Caller;
  shows?: MediaStream | undefined;
  screen: boolean;
}

/** Everybody in a call. A shared screen is large, with the people beside it.
 * Pressing a tile makes it large, and pressing it again puts it back. Goes
 * straight into a `Screen` with `room="full"`. */
export function CallStage({ callers }: { callers: readonly Caller[] }) {
  const { person } = useHost();
  const [chosen, setChosen] = useState<string | null>(null);
  const tiles: Tile[] = callers.flatMap((caller) => [
    ...(caller.screen ? [{ id: `${caller.id}-screen`, caller, shows: caller.screen, screen: true }] : []),
    { id: caller.id, caller, shows: caller.camera, screen: false },
  ]);
  // Their own screen is not large by itself, or they would see it in itself.
  const large = tiles.find((one) => one.id === chosen) ?? (chosen === null ? tiles.find((one) => one.screen && !one.caller.you) : undefined);
  const draw = (one: Tile) => {
    const { name } = person(one.caller.who);
    const called = one.screen ? (one.caller.you ? 'Your screen' : `The screen of ${name}`) : one.caller.you ? 'You' : name;
    return (
      <button
        key={one.id} type="button" className="nb-call-tile" data-screen={one.screen || undefined} data-large={one === large || undefined}
        data-speaking={(!one.screen && one.caller.speaking) || undefined} aria-pressed={one === large} onClick={() => setChosen(one === large ? '' : one.id)}
        aria-label={[called, !one.screen && one.caller.speaking && 'speaking', !one.screen && one.caller.silent && 'microphone off', one.caller.live?.text].filter(Boolean).join(', ')}
      >
        {!one.screen && <FaceAt who={one.caller.who} px={72} />}
        {one.shows && <Moving of={one.shows} mirrored={one.caller.you && !one.screen} />}
        <span className="nb-call-called nb-glass">
          {!one.screen && one.caller.silent && <MicOff size={13} aria-hidden />}
          <span>{called}</span>
          {one.caller.live && !one.screen && <Status live={one.caller.live} />}
        </span>
      </button>
    );
  };
  const rest = tiles.filter((one) => one !== large);
  return (
    <div className="nb-call-stage" data-large={large !== undefined || undefined} style={{ '--n': rest.length }}>
      {large && draw(large)}
      <div className="nb-call-tiles" data-n={rest.length}>{rest.map(draw)}</div>
    </div>
  );
}

/** What somebody does in a call, large. In the `foot` of its page. */
export function CallControls({ acts, leave, children }: { acts: Acts; leave: Once; children?: ReactNode }) {
  return (
    <div className="nb-call-controls">
      <Does acts={acts} leave={leave} />
      {children}
    </div>
  );
}

/** Somebody calls. It stands above everything until it is answered, declined or
 * stops by itself. */
export function Ringing({ who, name, note, onAnswer, onDecline }: {
  who: string;
  /** Where, if that is not only them. */
  name?: string | undefined;
  /** What answering does besides, such as leaving another call. */
  note?: string | undefined;
  onAnswer: () => void;
  onDecline: () => void;
}) {
  const { person } = useHost();
  const said = `${person(who).name} is calling`;
  // Somebody who looks at another tab sees only this.
  useEffect(() => {
    const before = document.title;
    document.title = said;
    return () => { if (document.title === said) document.title = before; };
  }, [said]);
  return (
    <div className="nb-ringing nb-glass" role="alertdialog" aria-label={said}>
      <span className="nb-ringing-face"><FaceAt who={who} px={40} /></span>
      <span className="nb-ringing-who"><b>{said}</b>{name && <small>{name}</small>}{note && <small>{note}</small>}</span>
      <Act do={{ label: 'Decline', icon: X, does: onDecline }} />
      <Act main do={{ label: 'Answer', icon: Phone, does: onAnswer }} />
    </div>
  );
}
