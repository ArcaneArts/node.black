// Sound and pictures between the browsers in a call. Everybody is connected to
// everybody else, and nothing of it passes through the server, unless its relay
// is on and there is no other way.
//
// Two browsers can only talk once each knows where the other is. They tell each
// other through the server, with what is called `Say` here. Any of those may get
// lost, so everything is said again until there is an answer.
//
// Of two, the one with the smaller name leads: it makes every offer. So they
// never both start at once. The same three lines are there from the beginning:
// sound, camera and screen. Turning one on puts a track in it, and nothing has to
// be agreed on again.

export type Say =
  /** I am here, and we are not connected. */
  | { is: 'hello' }
  | { is: 'offer' | 'answer'; round: number; n: number; sdp: string }
  | { is: 'ice'; round: number; all: readonly RTCIceCandidateInit[] }
  /** For the one that leads: it broke for me, start again. */
  | { is: 'again' };

/** On its way, there, there with much of it lost on the way, or tried for a while
 * without luck. It goes on trying. */
export type Link = 'coming' | 'there' | 'weak' | 'lost';

export const LINES = ['sound', 'camera', 'screen'] as const;
export type Line = (typeof LINES)[number];
export type Tracks = Readonly<Record<Line, MediaStreamTrack | null>>;
export const NOTHING: Tracks = { sound: null, camera: null, screen: null };

/** How long one try may take. */
const PATIENCE = 6000;
/** A connection that hiccups often mends by itself. */
const HICCUP = 2500;
/** An offer that nobody answered is said again after this. */
const UNHEARD = 3000;
/** After this somebody should know that it does not work. */
const LOST = 15_000;
/** How often to look at how good a connection is, in seconds. */
const LOOKS = 3;
/** From here on words go missing: this much of the sound is lost, or it takes this
 * many seconds there and back. */
const LOSSY = 0.1;
const SLOW = 1;
/** Candidates that are found in this time go together. */
const GATHER = 60;

export interface MeshOptions {
  /** This screen in the call. */
  me: string;
  tell: (to: string, say: Say) => void;
  /** Something about a connection is different. */
  changed: () => void;
  /** Asked for each connection, because the password of a relay runs out. */
  config: () => RTCConfiguration;
}

class Peer {
  readonly id: string;
  /** What comes from them, line by line. */
  readonly gets: Record<Line, MediaStream | undefined> = { sound: undefined, camera: undefined, screen: undefined };
  link: Link = 'coming';
  pc: RTCPeerConnection | undefined;
  private readonly leads: boolean;
  private readonly mesh: Mesh;
  /** Goes up with every new connection. It starts at the time, so it is higher
   * than that of anybody who was here before. */
  private round = 0;
  /** Counts the offers of a round. */
  private n = 0;
  private heard = false;
  private was = false;
  private restarts = 0;
  /** Since when there has been no connection. */
  private down = Date.now();
  private tried = Date.now();
  private told = 0;
  /** What of their sound was lost and what arrived, up to the last look. */
  private counted = { lost: 0, got: 0 };
  /** How many looks in a row were bad. One is over before anybody has read it. */
  private bad = 0;
  private looks = 0;
  private early: { round: number; all: readonly RTCIceCandidateInit[] }[] = [];
  private found: RTCIceCandidateInit[] = [];
  private gathering: ReturnType<typeof setTimeout> | undefined;
  /** One thing after the other, or two offers get mixed up. */
  private turn: Promise<void> = Promise.resolve();
  private closed = false;

  constructor(mesh: Mesh, id: string) {
    this.mesh = mesh;
    this.id = id;
    this.leads = mesh.options.me < id;
    this.say({ is: 'hello' });
  }

  private say(what: Say): void {
    if (!this.closed) this.mesh.options.tell(this.id, what);
  }

  private next(does: () => Promise<void> | void): void {
    // What goes wrong here is tried again by `tick`.
    this.turn = this.turn.then(() => (this.closed ? undefined : does())).catch(() => {});
  }

  get connected(): boolean {
    return this.pc?.connectionState === 'connected';
  }

  private open(round: number): RTCPeerConnection {
    this.shut();
    const pc = new RTCPeerConnection(this.mesh.options.config());
    this.pc = pc;
    [this.round, this.n, this.was, this.restarts, this.tried] = [round, 0, false, 0, Date.now()];
    [this.counted, this.bad] = [{ lost: 0, got: 0 }, 0];
    pc.onicecandidate = ({ candidate }) => {
      if (pc !== this.pc || !candidate) return;
      this.found.push(candidate.toJSON());
      this.gathering ??= setTimeout(() => {
        this.gathering = undefined;
        this.say({ is: 'ice', round: this.round, all: this.found.splice(0) });
      }, GATHER);
    };
    pc.ontrack = ({ track, transceiver }) => {
      const line = LINES[pc.getTransceivers().indexOf(transceiver)];
      if (pc !== this.pc || !line) return;
      this.gets[line] = new MediaStream([track]);
      this.mesh.options.changed();
    };
    pc.onconnectionstatechange = () => pc === this.pc && this.look();
    return pc;
  }

  private shut(): void {
    clearTimeout(this.gathering);
    this.gathering = undefined;
    this.found = [];
    const old = this.pc;
    this.pc = undefined;
    old?.close();
  }

  private look(): void {
    const now = Date.now();
    const { connected } = this;
    if (connected && !this.was) this.mesh.tune();
    if (connected) [this.was, this.restarts, this.down] = [true, 0, 0];
    else if (this.down === 0) [this.down, this.tried] = [now, now];
    if (this.pc?.connectionState === 'failed') this.again();
    this.judge(now);
  }

  private judge(now: number): void {
    const link: Link = this.connected ? (this.bad > 1 ? 'weak' : 'there') : now - this.down > LOST ? 'lost' : 'coming';
    if (link === this.link) return;
    this.link = link;
    this.mesh.options.changed();
  }

  /** How much of what they send arrives, and how fast. */
  private async measure(): Promise<void> {
    const { pc } = this;
    if (!pc) return;
    let [lost, got, late] = [0, 0, 0];
    for (const one of (await pc.getStats()).values() as Iterable<{ type: string; kind?: string; packetsLost?: number; packetsReceived?: number; nominated?: boolean; state?: string; currentRoundTripTime?: number }>) {
      if (one.type === 'inbound-rtp' && one.kind === 'audio') [lost, got] = [one.packetsLost ?? 0, one.packetsReceived ?? 0];
      if (one.type === 'candidate-pair' && one.nominated && one.state === 'succeeded') late = one.currentRoundTripTime ?? 0;
    }
    if (pc !== this.pc) return;
    const gone = Math.max(0, lost - this.counted.lost);
    const all = gone + Math.max(0, got - this.counted.got);
    this.counted = { lost, got };
    this.bad = late > SLOW || (all > 20 && gone / all > LOSSY) ? this.bad + 1 : 0;
    this.judge(Date.now());
  }

  /** A new connection from nothing. Only the one that leads. */
  private begin(): void {
    this.next(async () => {
      const pc = this.open(Math.max(this.round + 1, Date.now()));
      const { mine, tracks } = this.mesh;
      for (const line of LINES) {
        const { sender } = pc.addTransceiver(line === 'sound' ? 'audio' : 'video', { direction: 'sendrecv', streams: [mine] });
        await sender.replaceTrack(tracks[line]);
      }
      await this.offer(pc, false);
    });
  }

  private async offer(pc: RTCPeerConnection, iceRestart: boolean): Promise<void> {
    this.tried = Date.now();
    await pc.setLocalDescription(await pc.createOffer({ iceRestart }));
    this.n += 1;
    this.repeat();
  }

  /** Says the last offer or answer, once more if need be. By now it has every
   * candidate in it that was found. */
  private repeat(): void {
    const mine = this.pc?.localDescription;
    if (!mine || (mine.type !== 'offer' && mine.type !== 'answer')) return;
    this.told = Date.now();
    this.say({ is: mine.type, round: this.round, n: this.n, sdp: mine.sdp });
  }

  /** It broke, or never worked. First over the same connection, and if that does
   * not help from the start. */
  again(): void {
    this.tried = Date.now();
    if (!this.leads) return this.say({ is: this.heard ? 'again' : 'hello' });
    const { pc } = this;
    if (!pc || !this.was || this.restarts >= 2 || pc.signalingState !== 'stable') return this.begin();
    this.restarts += 1;
    this.next(async () => {
      if (pc !== this.pc) return;
      pc.setConfiguration(this.mesh.options.config());
      await this.offer(pc, true);
    });
  }

  hear(say: Say): void {
    this.heard = true;
    const now = Date.now();
    if (say.is === 'hello') {
      // Whoever leads begins once the other one is there to hear it. If there is
      // a connection already, they have lost it.
      if (!this.leads) this.say({ is: 'hello' });
      else if (!this.pc || (now - this.tried > UNHEARD)) this.begin();
      return;
    }
    if (say.is === 'again') {
      if (this.leads && now - this.tried > UNHEARD) this.again();
      return;
    }
    this.next(async () => {
      if (say.is === 'ice') return this.candidates(say.round, say.all);
      if (say.is === 'answer') {
        const { pc } = this;
        if (!pc || say.round !== this.round || say.n !== this.n || pc.signalingState !== 'have-local-offer') return;
        await pc.setRemoteDescription({ type: 'answer', sdp: say.sdp });
        return this.catchUp();
      }
      if (this.leads || say.round < this.round) return;
      // The answer got lost.
      if (say.round === this.round && say.n === this.n) return this.repeat();
      const first = say.round > this.round;
      const pc = first || !this.pc ? this.open(say.round) : this.pc;
      this.tried = Date.now();
      if (!first) pc.setConfiguration(this.mesh.options.config());
      await pc.setRemoteDescription({ type: 'offer', sdp: say.sdp });
      if (first) {
        const { mine, tracks } = this.mesh;
        for (const [i, line] of LINES.entries()) {
          const at = pc.getTransceivers()[i];
          if (!at) continue;
          at.direction = 'sendrecv';
          // With the same name on all of them, lips and words stay together.
          at.sender.setStreams?.(mine);
          await at.sender.replaceTrack(tracks[line]);
        }
      }
      await pc.setLocalDescription(await pc.createAnswer());
      this.n = say.n;
      this.repeat();
      await this.catchUp();
    });
  }

  private async candidates(round: number, all: readonly RTCIceCandidateInit[]): Promise<void> {
    if (round < this.round) return;
    if (round > this.round || !this.pc?.remoteDescription) {
      this.early.push({ round, all });
      return;
    }
    // One from before a restart does not fit any more, and the others do.
    for (const one of all) await this.pc.addIceCandidate(one).catch(() => {});
  }

  private async catchUp(): Promise<void> {
    for (const { round, all } of this.early.splice(0)) await this.candidates(round, all);
  }

  /** Once a second. */
  tick(now: number): void {
    this.judge(now);
    if (this.connected) {
      this.looks += 1;
      if (this.looks % LOOKS === 0) void this.measure().catch(() => {});
      return;
    }
    if (!this.heard) return this.say({ is: 'hello' });
    const { pc } = this;
    if (pc?.connectionState === 'disconnected' && this.was && now - this.down < HICCUP) return;
    if (pc?.signalingState === 'have-local-offer' && now - this.told > UNHEARD && now - this.tried < PATIENCE) return this.repeat();
    if (now - this.tried > (pc?.connectionState === 'disconnected' ? HICCUP : PATIENCE)) this.again();
  }

  put(line: Line, track: MediaStreamTrack | null): void {
    this.next(() => this.pc?.getTransceivers()[LINES.indexOf(line)]?.sender.replaceTrack(track));
  }

  /** Not more than a home connection can send to everybody at once. */
  tune(others: number): void {
    const camera = others > 3 ? 300_000 : others > 1 ? 600_000 : 1_500_000;
    this.next(async () => {
      for (const [line, maxBitrate, smaller] of [['camera', camera, others > 1 ? 2 : 1], ['screen', others > 3 ? 1_200_000 : 2_500_000, 1]] as const) {
        const sender = this.pc?.getTransceivers()[LINES.indexOf(line)]?.sender;
        const all = sender?.getParameters();
        const [first] = all?.encodings ?? [];
        if (!sender || !all || !first) continue;
        [first.maxBitrate, first.scaleResolutionDownBy] = [maxBitrate, smaller];
        await sender.setParameters(all);
      }
    });
  }

  /** How loud they are right now, from 0 to 1. */
  level(): number {
    const receiver = this.connected ? this.pc?.getTransceivers()[0]?.receiver : undefined;
    return receiver?.getSynchronizationSources?.()[0]?.audioLevel ?? 0;
  }

  close(): void {
    this.closed = true;
    this.shut();
  }
}
export type { Peer };

export class Mesh {
  readonly options: MeshOptions;
  /** What this browser sends has one name for all of it. */
  readonly mine = new MediaStream();
  tracks: Tracks = NOTHING;
  private readonly peers = new Map<string, Peer>();
  /** From somebody who is not on the list yet. It comes a moment later. */
  private readonly early = new Map<string, { at: number; all: Say[] }>();
  private readonly timer: ReturnType<typeof setInterval>;

  constructor(options: MeshOptions) {
    this.options = options;
    this.timer = setInterval(() => {
      const now = Date.now();
      for (const peer of this.peers.values()) peer.tick(now);
      for (const [id, { at }] of this.early) if (now - at > 10_000) this.early.delete(id);
    }, 1000);
  }

  /** Who else is in the call now. Whoever is not on this list is cut off here,
   * whatever they do themselves. */
  sync(others: readonly string[]): void {
    let news = false;
    for (const [id, peer] of this.peers) {
      if (others.includes(id)) continue;
      peer.close();
      this.peers.delete(id);
      news = true;
    }
    for (const id of others) {
      if (this.peers.has(id)) continue;
      const peer = new Peer(this, id);
      this.peers.set(id, peer);
      news = true;
      for (const say of this.early.get(id)?.all ?? []) peer.hear(say);
      this.early.delete(id);
    }
    if (!news) return;
    this.tune();
    this.options.changed();
  }

  hear(from: string, say: Say): void {
    const peer = this.peers.get(from);
    if (peer) return peer.hear(say);
    const had = this.early.get(from);
    if (had) had.all.push(say);
    else if (this.early.size < 16) this.early.set(from, { at: Date.now(), all: [say] });
  }

  put(line: Line, track: MediaStreamTrack | null): void {
    this.tracks = { ...this.tracks, [line]: track };
    for (const peer of this.peers.values()) peer.put(line, track);
  }

  tune(): void {
    for (const peer of this.peers.values()) peer.tune(this.peers.size);
  }

  /** This computer is on another network, or was asleep. */
  wake(): void {
    for (const peer of this.peers.values()) peer.again();
  }

  get(id: string): Peer | undefined {
    return this.peers.get(id);
  }

  close(): void {
    clearInterval(this.timer);
    for (const peer of this.peers.values()) peer.close();
    this.peers.clear();
  }
}
