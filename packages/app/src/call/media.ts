// The microphone, the camera, the screen and the speaker of this device, and what
// to say when one of them cannot be used.

export type Device = 'microphone' | 'camera' | 'speaker';

/** Why nobody can call from here at all, and what to do about it. */
export interface Cannot {
  title: string;
  why: string;
}

const isApp = () => !/^https?:$/.test(location.protocol) || /\.localhost$/.test(location.hostname);

/** Browsers only give a page the microphone if nobody on the way can change that
 * page: over HTTPS, or on the same computer. */
export function cannotCall(): Cannot | undefined {
  if (!isSecureContext && !isApp()) {
    return {
      title: 'Calls need HTTPS',
      why: `This page came over plain HTTP, and then browsers keep the microphone and the camera closed. Whoever looks after ${location.hostname} can turn on HTTPS. On the computer the server runs on, calls work at http://localhost${location.port && `:${location.port}`}.`,
    };
  }
  if (typeof RTCPeerConnection === 'undefined' || !navigator.mediaDevices) {
    return isApp()
      ? { title: 'This app cannot call yet', why: 'The system gives it no way to use the microphone. Open the same conversation in a browser.' }
      : { title: 'This browser cannot call', why: 'It has no way to send sound to another browser. A current Safari, Chrome, Edge or Firefox does.' };
  }
  return undefined;
}

export const canShare = (): boolean => typeof navigator !== 'undefined' && typeof navigator.mediaDevices?.getDisplayMedia === 'function' && !/iPhone|iPad|Android/.test(navigator.userAgent);
export const canPickSpeaker = (): boolean => typeof HTMLMediaElement !== 'undefined' && 'setSinkId' in HTMLMediaElement.prototype;

const KEY = 'call.devices';
type Chosen = Partial<Record<Device, string>> & {
  /** Never connect directly, because that shows the others an address. */
  hidden?: boolean;
};
export function chosen(): Chosen {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? '{}') as Chosen;
  } catch {
    return {};
  }
}
export function choose(what: Chosen): void {
  try {
    localStorage.setItem(KEY, JSON.stringify({ ...chosen(), ...what }));
  } catch { /* It lasts as long as the call. */ }
}

/** The one somebody chose, or another if that is not plugged in. */
const wanted = (device: Device): { deviceId?: ConstrainDOMString } => {
  const id = chosen()[device];
  return id ? { deviceId: { ideal: id } } : {};
};

const only = (stream: MediaStream): MediaStreamTrack => {
  const [track] = stream.getTracks();
  if (!track) throw new DOMException('Nothing came', 'NotFoundError');
  return track;
};

/** Echo and noise are left to the browser, which knows its speakers. */
export const openMicrophone = async (): Promise<MediaStreamTrack> =>
  only(await navigator.mediaDevices.getUserMedia({ audio: { ...wanted('microphone'), echoCancellation: true, noiseSuppression: true, autoGainControl: true } }));
export const openCamera = async (): Promise<MediaStreamTrack> =>
  // Whoever chose one on a phone may want the one on the back.
  only(await navigator.mediaDevices.getUserMedia({ video: { ...(chosen().camera ? wanted('camera') : { facingMode: 'user' }), width: { ideal: 1280 }, height: { ideal: 720 }, frameRate: { ideal: 24, max: 30 } } }));
export async function openScreen(): Promise<MediaStreamTrack> {
  const track = only(await navigator.mediaDevices.getDisplayMedia({ video: { frameRate: { max: 15 } }, audio: false }));
  // Sharp letters matter more than smooth movement.
  track.contentHint = 'detail';
  return track;
}

/** Whether something is heard or seen of it. A phone takes a camera away while
 * somebody looks at another app, and the microphone during a phone call. It gives
 * them back by itself. */
export const works = (track: MediaStreamTrack | null | undefined): boolean => !!track && track.enabled && !track.muted;

/** Keeps the screen of a phone on until the answer is called. A locked phone may
 * stop everything. */
export function stayAwake(): () => void {
  let lock: WakeLockSentinel | undefined;
  let over = false;
  const ask = async () => {
    if (document.visibilityState !== 'visible') return;
    const got = await navigator.wakeLock.request('screen');
    if (over) return got.release();
    lock = got;
  };
  // The browser lets go of it whenever the page is out of sight.
  const again = () => void ask().catch(() => {});
  if (!('wakeLock' in navigator)) return () => {};
  again();
  document.addEventListener('visibilitychange', again);
  return () => {
    over = true;
    document.removeEventListener('visibilitychange', again);
    void lock?.release().catch(() => {});
  };
}

/** Why it did not open, for whoever pressed the button. Nothing if they changed
 * their mind themselves. */
export function whyNot(e: unknown, device: 'microphone' | 'camera' | 'screen'): string | undefined {
  const name = e instanceof DOMException ? e.name : '';
  if (name === 'NotAllowedError') {
    if (device === 'screen') return undefined;
    return isApp() ? `Allow the ${device} for this app in the settings of ${/iPhone|iPad|Android/.test(navigator.userAgent) ? 'the phone' : 'this computer'}` : `Allow the ${device} for this page, next to its address`;
  }
  if (name === 'NotFoundError' || name === 'OverconstrainedError') return `There is no ${device} here`;
  if (name === 'NotReadableError' || name === 'AbortError') return `Another program is using the ${device}`;
  return `The ${device} does not open`;
}

export interface Known {
  id: string;
  name: string;
}

/** What is plugged in. Browsers only give the names once one of them is in use. */
export async function devices(): Promise<Readonly<Record<Device, readonly Known[]>>> {
  const all = await navigator.mediaDevices.enumerateDevices();
  const of = (kind: MediaDeviceKind) => all.filter((one) => one.kind === kind && one.deviceId !== '' && one.label !== '').map((one) => ({ id: one.deviceId, name: one.label }));
  return { microphone: of('audioinput'), camera: of('videoinput'), speaker: canPickSpeaker() ? of('audiooutput') : [] };
}
