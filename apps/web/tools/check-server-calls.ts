// Three people of the demo in one call, each in a browser of their own, on the
// real server. It needs the program:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:calls
// NBK is another path to it, and SHOW keeps pictures of every step there.
//
// Nobody has a real microphone or camera here. Everybody has a pitch and a color
// of their own, made by this file, so it can tell whose sound and picture arrives
// at whom. What counts is what was received: the pitch in the sound, and the color
// in the picture. A connection that only says it is there does not count.
//
// Jo uses the engine of Safari. It has no made-up devices, so the page makes the
// sound and the picture itself. With WEBKIT=0 Jo has the same browser as the others.
//
// There are four parts, and each has a server of its own. PART=relay does only that
// one. Without it all of them run, two at a time.

import { type ChildProcess, spawn } from 'node:child_process';
import { createSocket, type Socket } from 'node:dgram';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { isIPv6 } from 'node:net';
import { networkInterfaces, tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { type Browser, chromium, type Page, webkit } from 'playwright';
import { comeInAs, readDemo } from './come-in.ts';

const PARTS = ['talk', 'breaks', 'ring', 'relay'] as const;
const { PART } = process.env;
if (!PART) {
  const left: string[] = [...PARTS];
  const line = async (): Promise<void> => {
    for (let part = left.shift(); part; part = left.shift()) {
      const start = Date.now();
      const one = spawn(process.execPath, [fileURLToPath(import.meta.url)], { env: { ...process.env, PART: part }, stdio: ['ignore', 'pipe', 'pipe'] });
      let said = '';
      for (const from of [one.stdout, one.stderr]) from.on('data', (bytes: Buffer) => { said += bytes.toString(); });
      const [code] = await once(one, 'exit') as [number | null];
      console.log(`${part} (${Math.round((Date.now() - start) / 1000)} s)\n${said.trimEnd()}`);
      if (code !== 0) process.exitCode = 1;
    }
  };
  await Promise.all([line(), line()]);
  process.exit();
}
if (!PARTS.some((one) => one === PART)) throw new Error(`PART is one of ${PARTS.join(', ')}`);

const NBK = process.env.NBK ?? fileURLToPath(new URL('../../../target/debug/nbk', import.meta.url));
const WEB = fileURLToPath(new URL('../dist', import.meta.url));
const { SHOW } = process.env;
if (SHOW) mkdirSync(SHOW, { recursive: true });
const folder = mkdtempSync(join(tmpdir(), 'nbk-calls-'));
const PLACE = '/launch/chat';

interface Who { id: string; name: string; pitch: number; color: readonly [number, number, number]; phone?: true }
const MIKA: Who = { id: 'mika', name: 'Mika', pitch: 440, color: [200, 40, 40] };
const DANA: Who = { id: 'dana', name: 'Dana', pitch: 700, color: [40, 170, 60] };
const JO: Who = { id: 'jo', name: 'Jo', pitch: 1100, color: [50, 70, 210], phone: true };
const ALL = [MIKA, DANA, JO];
/** Only with SIX=1, because it is a lot for one computer. */
const MORE: Who[] = [{ id: 'sam', name: 'Sam', pitch: 1500, color: [230, 160, 30] }, { id: 'lee', name: 'Lee', pitch: 1900, color: [150, 60, 190] }, { id: 'ines', name: 'Ines', pitch: 2300, color: [40, 180, 190] }];

/** Short notes with pauses, because a browser takes a steady one for noise. */
function sound({ pitch }: Who): Buffer {
  const [rate, seconds] = [48_000, 4];
  const out = Buffer.alloc(44 + rate * seconds * 2);
  out.write('RIFF', 0); out.writeUInt32LE(out.length - 8, 4); out.write('WAVEfmt ', 8);
  out.writeUInt32LE(16, 16); out.writeUInt16LE(1, 20); out.writeUInt16LE(1, 22); out.writeUInt32LE(rate, 24); out.writeUInt32LE(rate * 2, 28); out.writeUInt16LE(2, 32); out.writeUInt16LE(16, 34);
  out.write('data', 36); out.writeUInt32LE(rate * seconds * 2, 40);
  for (let i = 0; i < rate * seconds; i++) {
    const t = i / rate;
    const loud = Math.max(0, Math.sin(2 * Math.PI * 2.5 * t)) ** 0.5;
    out.writeInt16LE(Math.round(14_000 * loud * Math.sin(2 * Math.PI * pitch * t)), 44 + i * 2);
  }
  return out;
}

/** One color, with a bar that moves, so that every frame is another one. */
function picture({ color: [r, g, b] }: Who): Buffer {
  const [wide, high, frames] = [320, 240, 20];
  const y = Math.round(0.299 * r + 0.587 * g + 0.114 * b);
  const u = Math.round(128 - 0.169 * r - 0.331 * g + 0.5 * b);
  const v = Math.round(128 + 0.5 * r - 0.419 * g - 0.081 * b);
  const all = [Buffer.from(`YUV4MPEG2 W${wide} H${high} F10:1 Ip A1:1 C420jpeg\n`)];
  for (let n = 0; n < frames; n++) {
    const light = Buffer.alloc(wide * high, y);
    for (let row = 0; row < 24; row++) light.fill(235, row * wide + n * 14, row * wide + n * 14 + 20);
    all.push(Buffer.from('FRAME\n'), light, Buffer.alloc((wide * high) / 4, u), Buffer.alloc((wide * high) / 4, v));
  }
  return Buffer.concat(all);
}

// The server.

let nbk: ChildProcess | undefined;
let origin = '';
let links: ReadonlyMap<string, string> = new Map();
/** Every address it had. The last step gives it another. */
const ours = new Set<string>();
async function serve(listen: string, more: readonly string[] = []): Promise<void> {
  const mine = spawn(NBK, ['demo', '--folder', join(folder, 'demo'), '--listen', listen, '--web', WEB, ...more], { stdio: ['ignore', 'pipe', 'inherit'] });
  nbk = mine;
  ({ origin, links } = await readDemo(mine));
  mine.stdout?.resume();
  ours.add(origin);
}
/** Ends it like a computer that loses its power, and starts it at the same address. */
async function again(more: readonly string[] = [], listen = `127.0.0.1:${new URL(origin).port}`): Promise<void> {
  const old = nbk;
  if (!old) throw new Error('there is no server');
  old.kill('SIGKILL');
  await once(old, 'exit');
  await serve(listen, more);
}

// The network between the browsers. Everything they send each other goes through
// here, so it can be cut like a cable: a browser's own way of being offline does
// not reach this. For each place somebody can be reached at there is a second one
// here, and nobody ever learns the real one.

const doors = new Map<string, Promise<{ socket: Socket; port: number }>>();
let isCut = false;
/** How much of it gets lost, from 0 to 1. */
let loses = 0;
let passed = 0;
function doorOf(address: string, port: number): Promise<{ socket: Socket; port: number }> {
  const key = `${address}:${port}`;
  const had = doors.get(key);
  if (had) return had;
  const made = new Promise<{ socket: Socket; port: number }>((done, fail) => {
    // The engine of Safari may only name the one address it goes out with, and that can be either.
    const six = isIPv6(address);
    const socket = createSocket({ type: six ? 'udp6' : 'udp4', ipv6Only: six });
    socket.on('message', (bytes, from) => {
      if (isCut || Math.random() < loses) return;
      // Whoever sent this is known to the other one by a door as well.
      void doorOf(from.address, from.port).then((back) => {
        passed += 1;
        back.socket.send(bytes, port, address);
      });
    });
    socket.on('error', fail);
    socket.bind(0, six ? '::' : '0.0.0.0', () => done({ socket, port: socket.address().port }));
  });
  doors.set(key, made);
  return made;
}

// The people.

const wrong: string[] = [];
let at = 'starting';
interface Here { who: Who; browser: Browser; page: Page }

/** Keeps the connections of a page where the check can look at them, and takes
 * care that no real screen is ever shown. */
function watchful(made: { pitch: number; color: readonly number[] } | undefined): void {
  const all: RTCPeerConnection[] = [];
  const Real = RTCPeerConnection;
  const { door } = window as unknown as { door: (address: string, port: number) => Promise<number> };
  /** Leads to the door in place of the real address. Nothing for what cannot go
   * through one. */
  const through = async (line: string): Promise<string | undefined> => {
    const parts = line.split(' ');
    const [address, port] = [parts[4] ?? '', Number(parts[5])];
    // On the server, and that way stays as it is.
    if (parts[7] === 'relay') return line;
    if (parts[2]?.toLowerCase() !== 'udp' || !/^[\d.]+$|:/.test(address)) return undefined;
    parts[5] = String(await door(address, port));
    return parts.join(' ');
  };
  window.RTCPeerConnection = class extends Real {
    constructor(config?: RTCConfiguration) {
      super(config);
      all.push(this);
    }
    override close(): void {
      // A changed browser, that does not let go of anybody.
      if (!(window as unknown as { stubborn?: boolean }).stubborn) super.close();
    }
    override async addIceCandidate(one?: RTCIceCandidateInit | null): Promise<void> {
      const candidate = one?.candidate && (await through(one.candidate));
      if (candidate) await super.addIceCandidate({ ...one, candidate });
    }
    override async setRemoteDescription(one: RTCSessionDescriptionInit): Promise<void> {
      const lines = await Promise.all((one.sdp ?? '').split('\r\n').map(async (line) => (line.startsWith('a=candidate:') ? (await through(line.slice(2)).then((it) => it && `a=${it}`)) : line)));
      await super.setRemoteDescription({ type: one.type, sdp: lines.filter((line) => line !== undefined).join('\r\n') });
    }
  };
  // On the prototype, because an engine may make the object anew at any time, and
  // then the page would ask for the real microphone.
  if (typeof MediaDevices === 'undefined') return;
  if (made) {
    MediaDevices.prototype.getUserMedia = ({ audio }: MediaStreamConstraints = {}) => {
      if (audio) {
        const context = new AudioContext();
        const [note, loud, slow, deep, to] = [context.createOscillator(), context.createGain(), context.createOscillator(), context.createGain(), context.createMediaStreamDestination()];
        note.frequency.value = made.pitch;
        slow.frequency.value = 2.5;
        [loud.gain.value, deep.gain.value] = [0.2, 0.2];
        slow.connect(deep).connect(loud.gain);
        note.connect(loud).connect(to);
        note.start();
        slow.start();
        void context.resume();
        return Promise.resolve(to.stream);
      }
      const sheet = document.createElement('canvas');
      [sheet.width, sheet.height] = [320, 240];
      const pen = sheet.getContext('2d');
      let n = 0;
      setInterval(() => {
        if (!pen) return;
        pen.fillStyle = `rgb(${made.color.join(' ')})`;
        pen.fillRect(0, 0, 320, 240);
        pen.fillStyle = '#fff';
        pen.fillRect((n += 14) % 300, 0, 20, 24);
      }, 100);
      return Promise.resolve(sheet.captureStream(10));
    };
  }
  const paper = document.createElement('canvas');
  [paper.width, paper.height] = [1280, 800];
  MediaDevices.prototype.getDisplayMedia = () => {
    const pen = paper.getContext('2d');
    let n = 0;
    setInterval(() => {
      if (!pen) return;
      pen.fillStyle = '#e8c832';
      pen.fillRect(0, 0, 1280, 800);
      pen.fillStyle = '#222';
      for (let i = 0; i < 14; i++) pen.fillRect(90, 80 + i * 46, 300 + ((i * 211) % 700), 16);
      pen.fillRect((n += 8) % 1200, 760, 60, 12);
    }, 100);
    return Promise.resolve(paper.captureStream(10));
  };
  Object.assign(window, { all });
}

async function come(who: Who): Promise<Here> {
  const [wav, y4m] = [join(folder, `${who.id}.wav`), join(folder, `${who.id}.y4m`)];
  writeFileSync(wav, sound(who));
  writeFileSync(y4m, picture(who));
  const safari = process.env.WEBKIT !== '0' && who.id === 'jo';
  const browser = safari ? await webkit.launch() : await chromium.launch({ args: ['--use-fake-ui-for-media-stream', '--use-fake-device-for-media-stream', `--use-file-for-fake-audio-capture=${wav}`, `--use-file-for-fake-video-capture=${y4m}`, '--autoplay-policy=no-user-gesture-required',
    // Or it gives a made-up name in place of its address, and no door leads there.
    '--disable-features=WebRtcHideLocalIpsWithMdns'] });
  const context = await browser.newContext(who.phone ? { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true } : { viewport: { width: 1280, height: 800 } });
  await context.exposeFunction('door', async (address: string, port: number) => (await doorOf(address, port)).port);
  await context.addInitScript(watchful, safari ? { pitch: who.pitch, color: who.color } : undefined);
  const page = await context.newPage();
  page.setDefaultTimeout(60_000);
  page.on('console', (m) => m.type() === 'error' && !/40[1349]|422|net::ERR_|WebSocket|Could not connect to the server|network connection was lost/.test(m.text()) && wrong.push(`${at}, ${who.name}: ${m.text()}`));
  // The last one is how the engine of Safari says that something was measured again in the next frame.
  page.on('pageerror', (e) => !e.message.startsWith('ResizeObserver loop') && wrong.push(`${at}, ${who.name}: ${e.message}`));
  page.on('request', (r) => ![...ours].some((one) => r.url().startsWith(one)) && !/^(data|blob):/.test(r.url()) && wrong.push(`${at}, ${who.name}: asked for ${r.url()}`));
  await comeInAs(page, links, who.id);
  await page.goto(`${origin}/at${PLACE}`);
  await page.getByRole('button', { name: /a call$|the call$/ }).first().waitFor();
  return { who, browser, page };
}

const run = <T>({ page }: Here, op: string, input: object): Promise<T> => page.evaluate(async ([name, body]) => {
  const got = await fetch(`/v1/${name}`, { method: 'POST', body: JSON.stringify(body) });
  if (!got.ok) throw new Error(`${name}: ${await got.text()}`);
  return got.json();
}, [op, input] as const) as Promise<T>;

interface Received {
  /** The strongest pitch from each living connection, and how loud it was. */
  heard: { pitch: number; energy: number }[];
  /** The color of the middle of each picture, and the frames since before. */
  seen: { color: number[]; frames: number }[];
  connections: number;
}
/** What really arrives at somebody within a second and a half. */
const received = ({ page }: Here): Promise<Received> => page.evaluate(async () => {
  const alive = (window as unknown as { all: RTCPeerConnection[] }).all.filter((pc) => pc.connectionState !== 'closed');
  const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));
  const stats = async (pc: RTCPeerConnection) => {
    const out = { energy: 0, frames: new Map<string, number>() };
    for (const one of (await pc.getStats()).values() as Iterable<{ type: string; kind?: string; mid?: string; totalAudioEnergy?: number; framesDecoded?: number }>) {
      if (one.type !== 'inbound-rtp') continue;
      if (one.kind === 'audio') out.energy += one.totalAudioEnergy ?? 0;
      else out.frames.set(one.mid ?? '', one.framesDecoded ?? 0);
    }
    return out;
  };
  const context = new AudioContext({ sampleRate: 48_000 });
  await context.resume();
  const heard: { pitch: number; energy: number }[] = [];
  const seen: { color: number[]; frames: number }[] = [];
  await Promise.all(alive.map(async (pc) => {
    const [sound, ...pictures] = pc.getTransceivers();
    const ear = context.createAnalyser();
    ear.fftSize = 8192;
    if (sound) context.createMediaStreamSource(new MediaStream([sound.receiver.track])).connect(ear);
    const before = await stats(pc);
    const sum = new Float64Array(ear.frequencyBinCount);
    const now = new Uint8Array(ear.frequencyBinCount);
    for (let i = 0; i < 15; i++) {
      await wait(100);
      ear.getByteFrequencyData(now);
      now.forEach((one, k) => { sum[k] = (sum[k] ?? 0) + one; });
    }
    const after = await stats(pc);
    let best = 0;
    sum.forEach((one, k) => { if (k > 20 && one > (sum[best] ?? 0)) best = k; });
    heard.push({ pitch: Math.round((best * 48_000) / ear.fftSize), energy: after.energy - before.energy });
    for (const one of pictures) {
      const frames = (after.frames.get(one.mid ?? '') ?? 0) - (before.frames.get(one.mid ?? '') ?? 0);
      if (frames <= 0) continue;
      const video = document.createElement('video');
      video.muted = true;
      video.srcObject = new MediaStream([one.receiver.track]);
      // It may have been turned off just now, and then nothing comes any more.
      const plays = await Promise.race([video.play().then(() => true, () => false), wait(1500).then(() => false)]);
      await wait(150);
      if (!plays || video.videoWidth === 0) continue;
      const paper = document.createElement('canvas');
      [paper.width, paper.height] = [video.videoWidth, video.videoHeight];
      const pen = paper.getContext('2d');
      pen?.drawImage(video, 0, 0);
      seen.push({ color: [...(pen?.getImageData(paper.width >> 1, paper.height >> 1, 1, 1).data ?? [])].slice(0, 3), frames });
      video.srcObject = null;
    }
  }));
  await context.close();
  return { heard, seen, connections: alive.length };
});

const LOUD = 1e-5;
const hears = (got: Received, { pitch }: Who) => got.heard.some((one) => Math.abs(one.pitch - pitch) < 30 && one.energy > LOUD);
const sees = (got: Received, { color }: Pick<Who, 'color'>) => got.seen.some((one) => one.frames > 3 && one.color.every((part, i) => Math.abs(part - (color[i] ?? 0)) < 45));

/** Looks again and again, and says what was there if it never holds. Returns how
 * long it took. */
async function until(holds: () => Promise<string | undefined>, what: string, most = 30_000): Promise<number> {
  const start = Date.now();
  for (;;) {
    const not = await holds().catch((e: unknown) => String(e));
    if (not === undefined) return Date.now() - start;
    if (Date.now() - start > most) throw new Error(`${what}: ${not}`);
    await new Promise((done) => setTimeout(done, 150));
  }
}
/** Everybody gets the sound, or the picture, of everybody else. */
async function everybody(people: readonly Here[], gets: (got: Received, from: Who) => boolean, what: string, most?: number): Promise<number> {
  return until(async () => {
    const all = await Promise.all(people.map(async (one) => ({ one, got: await received(one) })));
    const missing = all.flatMap(({ one, got }) => people.filter((from) => from !== one && !gets(got, from.who)).map((from) => `${one.who.name} gets nothing of ${from.who.name} (${JSON.stringify(got)})`));
    return missing[0];
  }, what, most);
}

let steps = 0;
async function step(name: string, does: () => Promise<string | void>): Promise<void> {
  at = name;
  const start = Date.now();
  const more = await does();
  console.log(` ok  ${name} (${Date.now() - start} ms)${more ? `: ${more}` : ''}`);
}
/** Light and dark, for somebody to look at. */
async function show({ page, who }: Here, name: string): Promise<void> {
  if (!SHOW) return;
  steps += 1;
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme });
    await page.waitForTimeout(250);
    await page.screenshot({ path: join(SHOW, `${String(steps).padStart(2, '0')} ${name} ${who.phone ? 'phone' : 'desktop'} ${colorScheme}.png`) });
  }
}

const bar = ({ page }: Here) => page.locator('.nb-during').getByRole('region', { name: /^Call in/ });
const press = ({ page }: Here, name: string) => page.getByRole('button', { name, exact: true }).first().click();
/** Whoever is in no call has no button to leave one. */
const isOut = ({ page }: Here) => page.getByRole('button', { name: 'Leave the call', exact: true }).first().waitFor({ state: 'detached', timeout: 10_000 });
/** Who is in the call, by what the server says. */
const inCall = async (one: Here): Promise<{ id: string; started: number; who: string[] } | undefined> => {
  const [call] = await run<{ id: string; started: number; who: { user: { name: string } }[] }[]>(one, 'calls', {});
  return call && { id: call.id, started: call.started, who: call.who.map((each) => each.user.name).sort() };
};
const names = (people: readonly Here[]) => people.map((one) => one.who.name).sort().join(', ');

try {
  await serve('127.0.0.1:0');
  const people = await Promise.all(ALL.map(come));
  const [mika, dana, jo] = people as [Here, Here, Here];

  if (PART === 'talk') {
    await step('one press starts a call, and the others see who is in it', async () => {
      await show(mika, 'before a call');
      await press(mika, 'Start a call');
      await bar(mika).waitFor();
      for (const one of [dana, jo]) await one.page.getByText('Mika is in a call here').waitFor();
      await show(jo, 'somebody is in a call');
      await show(dana, 'somebody is in a call');
    });
    await step('one press joins, from the line and from the button', async () => {
      await press(jo, 'Join');
      await press(dana, 'Join the call');
      await until(async () => { const who = (await inCall(mika))?.who.join(', '); return who === names(people) ? undefined : `in it: ${who}`; }, 'the server');
    });
    await step('everybody hears everybody', async () => `the last one after ${await everybody(people, hears, 'sound')} ms`);
    if (process.env.SIX) await step('six people hear each other, and see each other', async () => {
      const more = await Promise.all(MORE.map(come));
      for (const one of more) await press(one, 'Join the call');
      const six = [...people, ...more];
      const heard = await everybody(six, hears, 'sound between six', 60_000);
      for (const one of six) {
        await bar(one).getByRole('link').click();
        await press(one, 'Turn on the camera');
      }
      const seen = await everybody(six, sees, 'pictures between six', 90_000);
      await show(mika, 'six people');
      await show(jo, 'six people');
      for (const one of more) await one.browser.close();
      for (const one of people) {
        await press(one, 'Turn off the camera');
        await one.page.goBack();
      }
      await until(async () => { const who = (await inCall(mika))?.who.join(', '); return who === names(people) ? undefined : `in it: ${who}`; }, 'the server');
      return `sound after ${heard} ms, pictures after ${seen} ms`;
    });
    await step('who speaks has a ring', async () => {
      await mika.page.locator('.nb-during [data-speaking]').first().waitFor();
      await show(mika, 'three talk');
      await show(jo, 'three talk');
    });
    await step('a microphone that is off sends nothing', async () => {
      await press(jo, 'Turn off the microphone');
      await until(async () => (hears(await received(mika), JO) ? 'Mika still hears Jo' : undefined), 'silence', 8000);
      if (!hears(await received(mika), DANA)) throw new Error('and Dana is gone as well');
      await press(jo, 'Turn on the microphone');
      await until(async () => (hears(await received(mika), JO) ? undefined : 'Mika does not hear Jo again'), 'sound', 8000);
    });
    await step('everybody sees everybody', async () => {
      for (const one of people) {
        await bar(one).getByRole('link').click();
        await press(one, 'Turn on the camera');
      }
      const time = await everybody(people, sees, 'pictures');
      await show(mika, 'three cameras');
      await show(jo, 'three cameras');
      return `the last one after ${time} ms`;
    });
    await step('a screen arrives, large', async () => {
      await press(dana, 'Show your screen');
      for (const one of [mika, jo]) await until(async () => (sees(await received(one), { color: [232, 200, 50] }) ? undefined : `${one.who.name} does not see it`), 'the screen');
      await mika.page.locator('.nb-call-stage[data-large] video').first().waitFor();
      await show(mika, 'a shared screen');
      await show(jo, 'a shared screen');
      await press(dana, 'Stop showing your screen');
      await mika.page.locator('.nb-call-stage:not([data-large])').waitFor();
    });
    await step('another microphone can be chosen', async () => {
      await press(mika, 'Microphone, camera and speaker');
      const dialog = mika.page.getByRole('dialog');
      await dialog.getByRole('button', { name: /Microphone/ }).or(dialog.getByRole('combobox', { name: 'Microphone' })).first().waitFor();
      await show(mika, 'devices');
      await mika.page.keyboard.press('Escape');
      await dialog.waitFor({ state: 'detached' });
    });
    await step('it goes on while somebody looks at other pages', async () => {
      const before = await mika.page.evaluate(() => (window as unknown as { all: unknown[] }).all.length);
      await mika.page.locator('.nb-side').getByRole('link', { name: /Notices/ }).click();
      await mika.page.getByRole('heading', { name: 'Notices' }).waitFor();
      const got = await received(mika);
      if (!hears(got, DANA) || !hears(got, JO)) throw new Error(`Mika hears ${JSON.stringify(got.heard)}`);
      const after = await mika.page.evaluate(() => (window as unknown as { all: unknown[] }).all.length);
      if (after !== before) throw new Error(`it connected again, ${after - before} times`);
      await show(mika, 'on another page');
    });
  }
  if (PART === 'breaks') {
    await step('three people are in a call', async () => {
      await press(mika, 'Start a call');
      for (const one of [dana, jo]) await press(one, 'Join');
      return `they hear each other after ${await everybody(people, hears, 'sound')} ms`;
    });
    await step('a bad line is said, and is forgotten when it is good again', async () => {
      loses = 0.35;
      const start = Date.now();
      await mika.page.locator('.nb-during').getByText(/^Bad connection to/).waitFor();
      const time = Date.now() - start;
      await show(mika, 'a bad line');
      loses = 0;
      await mika.page.locator('.nb-during').getByText(/^Bad connection to/).waitFor({ state: 'detached' });
      return `after ${time} ms`;
    });
    await step('a cut connection comes back', async () => {
      if (passed === 0) throw new Error('nothing went through the doors, so a cut would cut nothing');
      isCut = true;
      await until(async () => ((await received(mika)).heard.some((one) => one.energy > LOUD) ? 'Mika still hears somebody' : undefined), 'the cut', 15_000);
      await mika.page.locator('.nb-during').getByText(/Connecting|No connection/).waitFor();
      await show(mika, 'a cut connection');
      // Long enough that it does not mend by itself.
      await mika.page.locator('.nb-during').getByText(/No connection/).waitFor();
      isCut = false;
      return `sound again after ${await everybody(people, hears, 'sound after the cut', 40_000)} ms`;
    });
    await step('it goes on while the server is started again', async () => {
      const before = await inCall(mika);
      const old = nbk;
      if (!old) throw new Error('there is no server');
      old.kill('SIGKILL');
      await once(old, 'exit');
      await everybody(people, hears, 'sound without a server', 10_000);
      await serve(`127.0.0.1:${new URL(origin).port}`);
      await until(async () => {
        const now = await inCall(mika);
        return now?.id === before?.id && now?.started === before?.started && now?.who.join(', ') === names(people) ? undefined : JSON.stringify(now);
      }, 'the same call on the server', 40_000);
      await everybody(people, hears, 'sound after the server came back', 10_000);
    });
    await step('a second window takes over', async () => {
      const second = await dana.page.context().newPage();
      second.setDefaultTimeout(60_000);
      await second.goto(`${origin}/at${PLACE}`);
      await second.getByRole('button', { name: 'Join the call', exact: true }).click();
      await dana.page.getByText('The call goes on in another window of yours').waitFor();
      const there: Here = { ...dana, page: second };
      await everybody([mika, there, jo], hears, 'sound in the second window');
      const who = (await inCall(mika))?.who.join(', ');
      if (who !== names(people)) throw new Error(`in it: ${who}`);
      // Closing the first one changes nothing.
      await dana.page.close();
      dana.page = second;
      await everybody(people, hears, 'sound after the first window was closed');
    });
    await step('whoever loses access is out, everywhere', async () => {
      // Jo can also read what is at the top. Whoever has something from there stays
      // in, until the folder is only for the people on its own list.
      await run(dana, 'unshare', { ref: '/launch', user: 'jo' });
      const start = Date.now();
      await run(dana, 'limit', { ref: '/launch', on: true });
      await Promise.all([
        until(async () => ((await inCall(mika))?.who.includes('Jo') ? 'the server still names Jo' : undefined), 'the server', 5000),
        ...[mika, dana].map((one) => until(async () => {
          const open = await one.page.evaluate(() => (window as unknown as { all: RTCPeerConnection[] }).all.filter((pc) => pc.connectionState !== 'closed').length);
          return open === 1 ? undefined : `${one.who.name} has ${open} connections`;
        }, 'the others', 5000)),
        isOut(jo),
      ]);
      const time = Date.now() - start;
      const got = await received(jo);
      if (got.connections > 0) throw new Error(`Jo still has ${got.connections} connections`);
      if (!hears(await received(mika), DANA)) throw new Error('and Dana is gone as well');
      return `after ${time} ms`;
    });
    await step('whoever closes the window is out at once', async () => {
      const start = Date.now();
      await dana.page.close({ runBeforeUnload: false });
      await until(async () => ((await inCall(mika))?.who.join() === 'Mika' ? undefined : 'Dana is still in it'), 'the server', 25_000);
      return `after ${Date.now() - start} ms`;
    });
    await step('one line stays, with who was there', async () => {
      await bar(mika).getByRole('button', { name: 'Leave the call' }).click();
      await mika.page.goto(`${origin}/at${PLACE}`);
      await mika.page.getByText(/called, .* with (Dana and Jo|Jo and Dana)/).waitFor();
      await show(mika, 'after a call');
    });
  }
  if (PART === 'ring') {
    await step('a direct message rings, and can be declined and answered', async () => {
      const { entry } = await run<{ entry: { ref: string } }>(mika, 'create', { in: '/avatars/mika', name: 'Jo', kind: 'direct', input: { people: ['jo'] }, rename: true });
      await run(mika, 'share', { ref: entry.ref, user: 'jo', level: 'write' }).catch(() => {});
      await jo.page.goto(`${origin}/notices`);
      await mika.page.goto(`${origin}/node/${entry.ref.replace('node:', '')}`);
      await press(mika, 'Start a call');
      await bar(mika).getByText('Ringing').waitFor();
      const card = jo.page.getByRole('alertdialog', { name: 'Mika is calling' });
      await card.waitFor();
      await show(jo, 'it rings');
      if (await jo.page.title() !== 'Mika is calling') throw new Error(`the title of the page is ${await jo.page.title()}`);
      await card.getByRole('button', { name: 'Decline' }).click();
      await card.waitFor({ state: 'detached' });
      await bar(mika).getByText('Not now, they said').waitFor();
      await bar(mika).getByRole('button', { name: 'Leave the call' }).click();
      await bar(mika).waitFor({ state: 'detached' });
      await press(mika, 'Start a call');
      await card.getByRole('button', { name: 'Answer' }).click();
      await everybody([mika, jo], hears, 'sound between two');
      await show(mika, 'between two');
      await bar(jo).getByRole('button', { name: 'Leave the call' }).click();
      await bar(mika).getByRole('button', { name: 'Leave the call' }).click();
    });
    await step('answering leaves the call somebody is in, and says so before', async () => {
      await jo.page.goto(`${origin}/at${PLACE}`);
      await press(jo, 'Start a call');
      await bar(jo).waitFor();
      await press(mika, 'Start a call');
      const card = jo.page.getByRole('alertdialog', { name: 'Mika is calling' });
      await card.getByText('Answering leaves the call in chat').waitFor();
      await show(jo, 'a second call');
      await card.getByRole('button', { name: 'Answer' }).click();
      await jo.page.getByText('You left the other call').waitFor();
      await everybody([mika, jo], hears, 'sound in the second call');
      const all = await run<{ who: unknown[] }[]>(jo, 'calls', {});
      if (all.length !== 1) throw new Error(`there are ${all.length} calls`);
      await bar(jo).getByRole('button', { name: 'Leave the call' }).click();
      await bar(mika).getByRole('button', { name: 'Leave the call' }).click();
    });
    await step('over plain HTTP it says what to do', async () => {
      const [here] = Object.values(networkInterfaces()).flat().filter((one) => one?.family === 'IPv4' && !one.internal);
      if (!here) return 'left out, because this computer is in no network';
      const { port } = new URL(origin);
      await again([], `0.0.0.0:${port}`);
      const link = links.get('mika')?.replace(/^http:\/\/[^/]+/, `http://${here.address}:${port}`);
      if (!link) throw new Error('there is no link for Mika');
      origin = `http://${here.address}:${port}`;
      ours.add(origin);
      const page = await (await mika.browser.newContext({ viewport: { width: 1280, height: 800 } })).newPage();
      page.setDefaultTimeout(60_000);
      await comeInAs(page, new Map([['mika', link]]), 'mika');
      await page.goto(`${origin}/at${PLACE}`);
      await page.getByRole('button', { name: 'Start a call', exact: true }).click();
      await page.getByRole('dialog', { name: 'Calls need HTTPS' }).waitFor();
      await show({ ...mika, page }, 'plain http');
    });
  }
  if (PART === 'relay') {
    await step('without a direct way it goes through the server', async () => {
      const [here] = Object.values(networkInterfaces()).flat().filter((one) => one?.family === 'IPv4' && !one.internal);
      if (!here) return 'left out, because this computer is in no network';
      isCut = true;
      await again(['--relay', `${here.address}:${(await doorOf('0.0.0.0', 0)).port + 1}`]);
      await until(async () => { await run(mika, 'me', {}); return undefined; }, 'the server');
      for (const one of [mika, jo]) await one.page.reload();
      await press(mika, 'Start a call');
      await press(jo, 'Join');
      const time = await everybody([mika, jo], hears, 'sound through the server', 40_000);
      const ways = await mika.page.evaluate(async () => {
        const out: string[] = [];
        for (const pc of (window as unknown as { all: RTCPeerConnection[] }).all) {
          const all = [...(await pc.getStats()).values()] as { id: string; type: string; nominated?: boolean; state?: string; remoteCandidateId?: string; localCandidateId?: string; candidateType?: string }[];
          for (const pair of all) if (pair.type === 'candidate-pair' && pair.nominated && pair.state === 'succeeded') out.push(...[pair.localCandidateId, pair.remoteCandidateId].map((id) => all.find((one) => one.id === id)?.candidateType ?? '?'));
        }
        return out;
      });
      if (ways.join() !== 'relay,relay') throw new Error(`it went another way: ${ways.join()}`);
      return `sound after ${time} ms`;
    });
    await step('whoever loses access is out of the relay, also with changed browsers', async () => {
      if (!(await inCall(mika))) return 'left out as well';
      // Neither of the two lets go, and both go on sending.
      for (const one of [mika, jo]) await one.page.evaluate(() => { Object.assign(window, { stubborn: true }); });
      await run(dana, 'unshare', { ref: '/launch', user: 'jo' });
      const energy = ({ page }: Here) => page.evaluate(async () => {
        let sum = 0;
        for (const pc of (window as unknown as { all: RTCPeerConnection[] }).all) for (const one of (await pc.getStats()).values() as Iterable<{ type: string; kind?: string; packetsReceived?: number }>) if (one.type === 'inbound-rtp' && one.kind === 'audio') sum += one.packetsReceived ?? 0;
        return sum;
      });
      const start = Date.now();
      await run(dana, 'limit', { ref: '/launch', on: true });
      let [last, count] = [Date.now(), -1];
      while (Date.now() - start < 6000) {
        const now = (await energy(mika)) + (await energy(jo));
        if (now !== count) [last, count] = [Date.now(), now];
        await new Promise((done) => setTimeout(done, 100));
      }
      if (last - start > 2000) throw new Error(`sound still arrived ${last - start} ms after Jo lost access`);
      return `the last sound arrived after ${last - start} ms`;
    });
  }
  if (wrong.length > 0) throw new Error([...new Set(wrong)].join('\n'));
  console.log('Everything works');
  await Promise.all(people.map((one) => one.browser.close()));
} catch (e) {
  console.error(`FAIL ${at}\n     ${e instanceof Error ? e.message : String(e)}`);
  if (wrong.length > 0) console.error([...new Set(wrong)].join('\n'));
  process.exitCode = 1;
} finally {
  nbk?.kill('SIGKILL');
  for (const one of doors.values()) await one.then(({ socket }) => socket.close(), () => {});
  rmSync(folder, { recursive: true, force: true });
}
process.exit();
