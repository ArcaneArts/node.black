// The codes of authenticator apps, for a vault that is encrypted end to end. For
// an ordinary one the server works them out: `src/code.rs`, with the same tests.

export interface Codes {
  key: Uint8Array;
  way: 'SHA-1' | 'SHA-256' | 'SHA-512';
  digits: number;
  /** In milliseconds. */
  every: number;
}

const LETTERS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
function keyOf(text: string): Uint8Array {
  const out: number[] = [];
  let [held, bits] = [0, 0];
  for (const letter of text.toUpperCase().replace(/[\s=-]/g, '')) {
    const value = LETTERS.indexOf(letter);
    if (value < 0) throw new Error('It has only the letters A to Z and digits 2 to 7');
    held = ((held << 5) | value) & 0xfff;
    bits += 5;
    if (bits >= 8) {
      bits -= 8;
      out.push((held >> bits) & 0xff);
    }
  }
  if (out.length === 0) throw new Error('It is too short');
  return Uint8Array.from(out);
}

/** Reads the secret alone, or the whole address from the picture of a site. An
 * error never repeats what was typed. */
export function readCodes(text: string): Codes {
  const plain = text.trim();
  if (!plain.includes('://')) return { key: keyOf(plain), way: 'SHA-1', digits: 6, every: 30_000 };
  if (!/^otpauth:\/\/totp/i.test(plain)) throw new Error('Only codes that change with the time work');
  const asks = new Map([...new URLSearchParams(plain.split('?').slice(1).join('?'))].map(([name, value]) => [name.toLowerCase(), value]));
  const way = ({ SHA1: 'SHA-1', SHA256: 'SHA-256', SHA512: 'SHA-512' } as const)[(asks.get('algorithm') ?? 'SHA1').toUpperCase()];
  const [digits, every] = [Number(asks.get('digits') ?? 6), Number(asks.get('period') ?? 30)];
  if (!way) throw new Error('Nobody here knows this way to make codes');
  if (![6, 7, 8].includes(digits)) throw new Error('Codes have six to eight digits');
  if (!Number.isInteger(every) || every < 10 || every > 300) throw new Error('A code lasts between ten seconds and five minutes');
  return { key: keyOf(asks.get('secret') ?? ''), way, digits, every: every * 1000 };
}

export async function codeAt({ key, way, digits, every }: Codes, now: number): Promise<{ digits: string; until: number; every: number }> {
  const step = Math.floor(now / every);
  const counter = new DataView(new ArrayBuffer(8));
  counter.setBigUint64(0, BigInt(step));
  const signs = await crypto.subtle.importKey('raw', key.slice(), { name: 'HMAC', hash: way }, false, ['sign']);
  const mac = new DataView(await crypto.subtle.sign('HMAC', signs, counter.buffer));
  const number = mac.getUint32((mac.getUint8(mac.byteLength - 1) & 15)) & 0x7fffffff;
  return { digits: String(number % 10 ** digits).padStart(digits, '0'), until: (step + 1) * every, every };
}
