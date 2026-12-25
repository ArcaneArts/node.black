// What a browser remembers of a form that somebody filled in with a link: which
// answer was theirs, and its key. It is only sent to that link, and gone after an
// hour, when the answer cannot be changed any more.

export interface Kept {
  answer: string;
  key: string;
}
const NAME = 'nbk_answer';

export function readKept(cookies: string): Kept | null {
  const found = cookies.split('; ').find((one) => one.startsWith(`${NAME}=`))?.slice(NAME.length + 1);
  const [answer, key] = found?.split('.') ?? [];
  return answer && key ? { answer, key } : null;
}

export function writeKept({ answer, key }: Kept, until: number, path: string, now: number, secure: boolean): string {
  const left = Math.max(0, Math.floor((until - now) / 1000));
  return `${NAME}=${answer}.${key}; Path=${path}; Max-Age=${left}; SameSite=Strict${secure ? '; Secure' : ''}`;
}
