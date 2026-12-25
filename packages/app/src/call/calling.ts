// The call this window is in, from joining to leaving. There is at most one, and
// it goes on while somebody looks at other pages. It draws nothing.
//
// The server says who is in the call, and it is asked every few seconds. Whoever
// it does not name any more is cut off here at once. That is how losing access
// ends a call in everybody's browser, whatever the one who lost it does.

import { type CallNow, type Client, type Event, type InCall, newId, nodeOf, Problem, refOf } from '@node-black/client';
import { say } from '@node-black/ui';
import { choose, chosen, type Device, devices, openCamera, openMicrophone, openScreen, whyNot, works } from './media.ts';
import { type Line, type Link, Mesh, type Say } from './mesh.ts';

/** How often to say that we are still in it. The server waits 20 seconds. */
const BEAT = 5000;
const SOON = 1000;
/** Without the server nobody hears who may not be in it any more. So it cannot
 * go on for long. */
const ALONE = 2 * 60_000;
/** If nothing ran here for this long, the lid was closed. Nobody should find
 * themselves in a call when they open it again, with the microphone on. */
const ASLEEP = 90_000;
/** How long the server may take to answer. */
const PATIENCE = 8000;
/** After a break the others come back one by one. */
const COMING_BACK = 10_000;
/** From which level on somebody speaks, and how long it shows after a word. */
const LOUD = 0.015;
const HOLDS = 700;

export interface Guest {
  /** The name of their screen in the call. */
  id: string;
  user: string;
  you: boolean;
  /** Whether they can be heard at all, camera and screen the same. */
  sound: boolean;
  camera: MediaStream | undefined;
  screen: MediaStream | undefined;
  speaking: boolean;
  link: Link;
}

export interface Going {
  ref: string;
  id: string;
  started: number;
  guests: readonly Guest[];
  sound: boolean;
  camera: boolean;
  sharing: boolean;
  /** What does not work on this side, in a sentence. */
  trouble: string | undefined;
  /** The server can pass the call on. */
  relayed: boolean;
  /** The browser waits for somebody to press something before it plays sound. */
  mute: boolean;
  /** While nobody else is there yet: it rings at theirs, somebody said no, or it
   * rang for nothing. Nothing if this call does not ring. */
  alone: 'ringing' | 'declined' | 'unanswered' | undefined;
}

export type State = { is: 'none' } | { is: 'joining'; ref: string } | ({ is: 'in' } & Going);

/** One screen in a call. Its name alone is not enough: others can read it, and
 * could call their own the same. Who somebody is, only the server says. */
const idOf = (user: string, screen: string): string => `${user} ${screen}`;
const idIn = (one: InCall): string => idOf(one.user.id, one.screen);

interface Talk {
  ref: string;
  screen: string;
  /** This window, as the others know it. */
  id: string;
  mesh: Mesh;
  call: CallNow;
  relay: RTCIceServer | undefined;
  /** What is heard of each of them. */
  players: Map<string, HTMLAudioElement>;
  mine: { camera: MediaStream | undefined; screen: MediaStream | undefined };
  /** When the server last answered, and when it was last asked. */
  answered: number;
  asked: number;
  broke: boolean;
  /** It rings, or did, and nobody else has been there. */
  rang: boolean;
  /** Until when somebody who is missing may still come back, and who that is.
   * Whoever has come back and is missing again was sent away, or left. */
  grace: number;
  awaited: Set<string>;
  spoke: Map<string, number>;
  meter: { level: () => number; close: () => void } | undefined;
  stops: (() => void)[];
  beat: ReturnType<typeof setTimeout> | undefined;
}

const NONE: State = { is: 'none' };

export class Calling {
  private readonly client: Client;
  private state: State = NONE;
  private talk: Talk | undefined;
  private trouble: string | undefined;
  private mute = false;
  private readonly listeners = new Set<() => void>();
  /** Goes up when somebody joins or leaves, so that what comes late from before
   * is dropped. */
  private turn = 0;

  constructor(client: Client) {
    this.client = client;
  }

  subscribe = (tell: () => void): (() => void) => {
    this.listeners.add(tell);
    return () => this.listeners.delete(tell);
  };
  get = (): State => this.state;

  private set(state: State): void {
    this.state = state;
    for (const tell of this.listeners) tell();
  }

  /** Joins the call at a node, or starts one. */
  async join(node: string): Promise<void> {
    const ref = refOf(nodeOf(node));
    if (this.state.is !== 'none') {
      if (this.state.is === 'joining' ? this.state.ref === ref : this.talk?.ref === ref) return;
      this.leave();
    }
    const turn = ++this.turn;
    this.trouble = undefined;
    this.mute = false;
    this.set({ is: 'joining', ref });
    // The browser may ask first. Nobody should hear that somebody is there before
    // they can talk.
    const track = await openMicrophone().catch((e: unknown) => {
      if (turn === this.turn) this.trouble = `${whyNot(e, 'microphone')}. You hear the others, and they do not hear you.`;
      return null;
    });
    if (turn !== this.turn) return track?.stop();
    const screen = newId();
    const early: Extract<Event, { type: 'live' }>[] = [];
    let hear = (event: Extract<Event, { type: 'live' }>) => { early.push(event); };
    // Before joining, or the first words of the others are lost.
    const stop = this.client.listen(ref, (event) => hear(event));
    try {
      const { call, relay } = await this.client.wire.run('join_call', { ref, screen, sound: track !== null });
      if (turn !== this.turn) {
        stop();
        track?.stop();
        void this.client.wire.run('leave_call', { ref, screen }).catch(() => {});
        return;
      }
      const talk: Talk = {
        ref, screen, id: idOf(this.client.me, screen), call, relay: relay ?? undefined, players: new Map(), mine: { camera: undefined, screen: undefined }, answered: Date.now(), asked: Date.now(), broke: false, rang: false, grace: 0, awaited: new Set(), spoke: new Map(), meter: undefined, stops: [stop], beat: undefined,
        mesh: new Mesh({
          me: idOf(this.client.me, screen),
          tell: (to, values) => void this.client.wire.run('signal_call', { ref, screen, to: to.slice(to.indexOf(' ') + 1), values: { ...values } }).catch(() => {}),
          changed: () => this.draw(),
          // Nobody else's server is ever asked, also not for our own address.
          config: () => ({ iceServers: talk.relay ? [talk.relay] : [], iceTransportPolicy: talk.relay && chosen().hidden ? 'relay' : 'all' }),
        }),
      };
      this.talk = talk;
      hear = ({ who, message, values }) => {
        if (message === 'call' && values.to === screen && typeof values.from === 'string' && who.user) talk.mesh.hear(idOf(who.user.id, values.from), values as unknown as Say);
      };
      this.put('sound', track);
      this.watch(talk);
      this.heard(talk, call);
      early.forEach(hear);
    } catch (e) {
      stop();
      track?.stop();
      if (turn !== this.turn) return;
      this.turn += 1;
      this.set(NONE);
      say(e instanceof Problem ? e.message : 'The server cannot be reached');
    }
  }

  private watch(talk: Talk): void {
    const on = (target: EventTarget, name: string, does: () => void) => {
      target.addEventListener(name, does);
      talk.stops.push(() => target.removeEventListener(name, does));
    };
    // Whoever closes the window is out of it, and not 20 seconds later.
    on(window, 'pagehide', () => this.leave());
    // From Wi-Fi to cable, or awake again.
    const moved = () => { talk.mesh.wake(); this.soon(talk, 0); };
    on(window, 'online', moved);
    // From Wi-Fi to a phone network, without ever being offline. Not every browser says so.
    const { connection } = navigator as Navigator & { connection?: EventTarget };
    if (connection) on(connection, 'change', moved);
    on(navigator.mediaDevices, 'devicechange', () => void this.plugged(talk));
    // A phone stops what plays while somebody is in another app.
    on(document, 'visibilitychange', () => {
      if (document.visibilityState !== 'visible') return;
      this.soon(talk, 0);
      for (const player of talk.players.values()) if (player.paused) this.start(talk, player);
    });
    talk.stops.push(this.client.subscribe('calls', {}, () => {
      const now = this.client.state('calls', {}).data?.find((one) => one.ref === talk.ref);
      if (now?.id === talk.call.id) this.heard(talk, now);
      // Over, or the server has forgotten. It knows better when it is asked.
      else if (this.client.state('calls', {}).data) this.soon(talk, 0);
    }));
    const ears = setInterval(() => this.listen(talk), 150);
    talk.stops.push(() => clearInterval(ears));
    this.soon(talk, BEAT);
  }

  private soon(talk: Talk, after: number): void {
    clearTimeout(talk.beat);
    talk.beat = setTimeout(() => void this.stay(talk), after);
  }

  /** Says that we are still here, and hears who else is. */
  private async stay(talk: Talk): Promise<void> {
    const { ref, screen, call } = talk;
    const { sound, camera, screen: shown } = talk.mesh.tracks;
    const since = Date.now() - talk.asked;
    talk.asked = Date.now();
    if (since > ASLEEP) {
      void this.client.wire.run('leave_call', { ref, screen }).catch(() => {});
      return this.end('This device was asleep, so you are out of the call');
    }
    try {
      const joined = await this.client.wire.run('join_call', { ref, screen, id: call.id, since: call.started, by: call.by, sound: works(sound), camera: works(camera), sharing: shown !== null }, { signal: AbortSignal.timeout(PATIENCE) });
      if (this.talk !== talk) return;
      talk.relay = joined.relay ?? undefined;
      if (talk.broke) [talk.grace, talk.awaited] = [Date.now() + COMING_BACK, new Set(talk.call.who.map(idIn))];
      [talk.broke, talk.answered] = [false, Date.now()];
      this.heard(talk, joined.call);
      this.soon(talk, BEAT);
    } catch (e) {
      if (this.talk !== talk) return;
      const why = e instanceof Problem ? e.wrong : undefined;
      // Somebody was faster after a restart and has our name. Another one will do.
      if (why?.error === 'taken') {
        this.end();
        return void this.join(ref);
      }
      if (why && why.error !== 'unavailable' && why.error !== 'broken') {
        const said = { not_found: 'The call is over', refused: 'The call goes on in another window of yours', no_access: 'You cannot open this any more, so you are out of the call', full: 'The call is full by now' } as const;
        return this.end(why.error in said ? said[why.error as keyof typeof said] : 'You are out of the call');
      }
      talk.broke = true;
      if (Date.now() - talk.answered > ALONE) return this.end('The server cannot be reached, so the call ended');
      this.soon(talk, SOON);
    }
  }

  /** The server said who is in it. */
  private heard(talk: Talk, call: CallNow): void {
    // An answer can be slower than the news that came after it.
    if (call.id === talk.call.id && call.turn < talk.call.turn) return;
    const now = Date.now();
    const others = call.who.map(idIn).filter((one) => one !== talk.id);
    for (const one of others) talk.awaited.delete(one);
    // The server was started again, and not everybody has said so yet.
    const missing = now < talk.grace ? talk.call.who.filter((one) => idIn(one) !== talk.id && talk.awaited.has(idIn(one))) : [];
    if (missing.length > 0) {
      call = { ...call, who: [...call.who, ...missing] };
      others.push(...missing.map(idIn));
      this.soon(talk, SOON);
    }
    talk.call = call;
    talk.rang = others.length === 0 && (talk.rang || call.rings !== null);
    talk.mesh.sync(others);
    // We are missing ourselves. It may only have taken too long.
    if (!call.who.some((one) => idIn(one) === talk.id)) this.soon(talk, 0);
    this.draw();
  }

  /** Who speaks right now. */
  private listen(talk: Talk): void {
    const now = Date.now();
    let news = false;
    const hears = (id: string, level: number) => {
      const was = talk.spoke.has(id);
      if (level > LOUD) talk.spoke.set(id, now);
      else if (now - (talk.spoke.get(id) ?? 0) > HOLDS) talk.spoke.delete(id);
      news ||= was !== talk.spoke.has(id);
    };
    for (const id of talk.call.who.map(idIn)) {
      hears(id, id !== talk.id ? (talk.mesh.get(id)?.level() ?? 0) : talk.mesh.tracks.sound?.enabled ? (talk.meter?.level() ?? 0) : 0);
    }
    if (news) this.draw();
  }

  private draw(): void {
    const { talk } = this;
    if (!talk) return;
    const { sound, camera, screen } = talk.mesh.tracks;
    this.play(talk);
    this.set({
      is: 'in', ref: talk.ref, id: talk.call.id, started: talk.call.started, sound: sound?.enabled ?? false, camera: camera !== null, sharing: screen !== null, trouble: this.trouble ?? (sound?.muted ? 'Something else has the microphone, such as a phone call. The others do not hear you until it is free.' : undefined), relayed: talk.relay !== undefined, mute: this.mute,
      alone: !talk.rang ? undefined : talk.call.away.length > 0 ? 'declined' : talk.call.rings !== null ? 'ringing' : 'unanswered',
      guests: talk.call.who.map((one): Guest => {
        const id = idIn(one);
        const you = id === talk.id;
        const peer = you ? undefined : talk.mesh.get(id);
        const gets = you ? talk.mine : peer?.gets;
        const [seen, shown] = you ? [works(camera), screen !== null] : [one.camera, one.sharing];
        return {
          id, user: one.user.id, you, sound: you ? works(sound) : one.sound, camera: seen ? gets?.camera : undefined, screen: shown ? gets?.screen : undefined,
          speaking: talk.spoke.has(id), link: you ? 'there' : (peer?.link ?? 'coming'),
        };
      }),
    });
  }

  /** Lets everybody be heard, through the speaker somebody chose. */
  private play(talk: Talk): void {
    const speaker = chosen().speaker;
    for (const [id, player] of talk.players) {
      if (talk.mesh.get(id)) continue;
      player.srcObject = null;
      player.remove();
      talk.players.delete(id);
    }
    for (const id of talk.call.who.map(idIn)) {
      const sound = talk.mesh.get(id)?.gets.sound;
      if (!sound) continue;
      let player = talk.players.get(id);
      if (!player) {
        player = new Audio();
        player.autoplay = true;
        player.hidden = true;
        // Safari only plays what is in the page.
        document.body.append(player);
        talk.players.set(id, player);
      }
      if (player.srcObject === sound) continue;
      player.srcObject = sound;
      if (speaker) void player.setSinkId?.(speaker).catch(() => {});
      this.start(talk, player);
    }
  }

  private start(talk: Talk, player: HTMLAudioElement): void {
    player.play().catch((e: unknown) => {
      if (!(e instanceof DOMException) || e.name !== 'NotAllowedError' || this.talk !== talk) return;
      this.mute = true;
      this.draw();
    });
  }

  /** For a browser that wanted a press before it plays anything. */
  hearThem(): void {
    this.mute = false;
    for (const player of this.talk?.players.values() ?? []) void player.play().catch(() => {});
    this.draw();
  }

  /** Puts a track in a line, and lets go of the one before. */
  private put(line: Line, track: MediaStreamTrack | null): void {
    const { talk } = this;
    if (!talk) return track?.stop();
    const old = talk.mesh.tracks[line];
    if (old) old.onended = old.onmute = old.onunmute = null;
    old?.stop();
    talk.mesh.put(line, track);
    if (track) track.onmute = track.onunmute = () => { this.soon(talk, 0); this.draw(); };
    if (line === 'sound') {
      talk.meter?.close();
      talk.meter = track ? meterOf(track) : undefined;
      if (track) track.onended = () => { if (this.talk?.mesh.tracks.sound === track) void this.unplugged(talk); };
    } else {
      talk.mine[line] = track ? new MediaStream([track]) : undefined;
      // Stopped in the bar of the browser, or taken by another program.
      if (track) track.onended = () => { if (this.talk?.mesh.tracks[line] === track) this.put(line, null); };
    }
    this.soon(talk, 0);
    this.draw();
  }

  /** Something was plugged in or pulled out. If it is the microphone somebody chose
   * once, such as that of their headphones, they mean that one. */
  private async plugged(talk: Talk): Promise<void> {
    this.draw();
    const { microphone, speaker } = chosen();
    const all = await devices();
    if (this.talk !== talk) return;
    const there = (kind: Device, id: string | undefined): id is string => all[kind].some((one) => one.id === id);
    if (there('speaker', speaker)) for (const player of talk.players.values()) void player.setSinkId?.(speaker).catch(() => {});
    const now = talk.mesh.tracks.sound?.getSettings().deviceId;
    if (now && now !== microphone && there('microphone', microphone)) await this.pick('microphone', microphone);
  }

  /** The microphone was pulled out. There may be another. */
  private async unplugged(talk: Talk): Promise<void> {
    const on = talk.mesh.tracks.sound?.enabled ?? false;
    const track = await openMicrophone().catch(() => null);
    if (this.talk !== talk) return track?.stop();
    if (track) track.enabled = on;
    else this.trouble = 'The microphone is gone. The others do not hear you.';
    this.put('sound', track);
  }

  async sound(on: boolean): Promise<void> {
    const { talk } = this;
    const track = talk?.mesh.tracks.sound;
    if (!talk) return;
    // One that something else has is asked for again.
    if (track && !(on && track.muted)) {
      track.enabled = on;
      this.soon(talk, 0);
      return this.draw();
    }
    if (on) await this.open('sound');
  }

  camera = (on: boolean): Promise<void> => this.turnOn('camera', on);
  share = (on: boolean): Promise<void> => this.turnOn('screen', on);
  private async turnOn(line: 'camera' | 'screen', on: boolean): Promise<void> {
    if (on) await this.open(line);
    else this.put(line, null);
  }

  private async open(line: Line): Promise<void> {
    const { talk } = this;
    // A phone ends the one before as soon as another opens. That is not somebody
    // pulling it out.
    const old = talk?.mesh.tracks[line];
    const ended = old?.onended ?? null;
    if (old) old.onended = null;
    const [name, opens] = ({ sound: ['microphone', openMicrophone], camera: ['camera', openCamera], screen: ['screen', openScreen] } as const)[line];
    try {
      const track = await opens();
      if (this.talk !== talk) return track.stop();
      if (line === 'sound') this.trouble = undefined;
      this.put(line, track);
    } catch (e) {
      if (old) old.onended = ended;
      const why = whyNot(e, name);
      if (why && this.talk === talk) say(why);
    }
  }

  /** Another microphone, camera or speaker, from now on. */
  async pick(device: Device, id: string): Promise<void> {
    choose({ [device]: id });
    const { talk } = this;
    if (!talk) return;
    if (device === 'speaker') {
      for (const player of talk.players.values()) await player.setSinkId?.(id).catch(() => {});
    } else if (device === 'camera') {
      if (talk.mesh.tracks.camera) await this.open('camera');
    } else {
      const on = talk.mesh.tracks.sound?.enabled ?? true;
      await this.open('sound');
      if (!on) await this.sound(false);
    }
  }

  /** Whether to go through the server also where there is a shorter way. */
  hide(on: boolean): void {
    choose({ hidden: on });
    this.talk?.mesh.wake();
  }

  leave(): void {
    const { talk } = this;
    if (talk) void this.client.wire.run('leave_call', { ref: talk.ref, screen: talk.screen }).catch(() => {});
    this.end();
  }

  private end(why?: string): void {
    this.turn += 1;
    const { talk } = this;
    this.talk = undefined;
    if (talk) {
      clearTimeout(talk.beat);
      for (const stop of talk.stops) stop();
      for (const player of talk.players.values()) {
        player.srcObject = null;
        player.remove();
      }
      for (const track of Object.values(talk.mesh.tracks)) {
        if (!track) continue;
        track.onended = track.onmute = track.onunmute = null;
        track.stop();
      }
      talk.meter?.close();
      talk.mesh.close();
    }
    this.set(NONE);
    if (why) say(why);
  }
}

/** How loud this side is. */
function meterOf(track: MediaStreamTrack): { level: () => number; close: () => void } | undefined {
  try {
    const context = new AudioContext();
    const ear = context.createAnalyser();
    ear.fftSize = 512;
    context.createMediaStreamSource(new MediaStream([track])).connect(ear);
    const wave = new Float32Array(ear.fftSize);
    return {
      level: () => {
        ear.getFloatTimeDomainData(wave);
        return Math.sqrt(wave.reduce((sum, one) => sum + one * one, 0) / wave.length);
      },
      close: () => void context.close().catch(() => {}),
    };
  } catch {
    // Then nobody sees that they speak, and everybody hears it.
    return undefined;
  }
}

const all = new WeakMap<Client, Calling>();
/** The one of this window. */
export function callingOf(client: Client): Calling {
  const had = all.get(client);
  if (had) return had;
  const made = new Calling(client);
  all.set(client, made);
  return made;
}
