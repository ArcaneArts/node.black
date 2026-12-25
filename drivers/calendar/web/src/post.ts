// Invitations and answers that came as a file with a notice.

import type { Client } from '@node-black/client';

export interface Post {
  /** An invitation or a change to one, an answer, or something called off. */
  method: 'REQUEST' | 'REPLY' | 'CANCEL';
  uid: string;
}

/** What a file is about, or null if it is no invitation at all. */
export function postOf(text: string): Post | null {
  if (!/^BEGIN:VCALENDAR[ \t\r]*$/m.test(text)) return null;
  const whole = text.replace(/\r\n?/g, '\n').replace(/\n[ \t]/g, '');
  const method = /^METHOD:(REQUEST|REPLY|CANCEL)[ \t]*$/m.exec(whole)?.[1] as Post['method'] | undefined;
  const uid = /^UID:(.+)$/m.exec(whole)?.[1]?.trim();
  return method && uid ? { method, uid } : null;
}

/** Which event of which calendar here it is, if it is one of ours. A part of a
 * series counts as the series. */
export function homeOf(uid: string): { calendar: string; event: string } | null {
  const found = /^(.+)\.([\w-]+)@nbk$/.exec(uid);
  return found?.[1] && found[2] ? { event: found[1].split('_from_')[0] ?? found[1], calendar: `node:${found[2]}` } : null;
}

/** Has a calendar take a file in, and says which events it was about. The
 * driver decides what counts. */
export async function takeIn(client: Client, calendar: string, text: string): Promise<{ ids: string[]; left_out: string[] }> {
  const blob = await client.do('upload', { label: 'calendar' }, { bytes: new Blob([text], { type: 'text/calendar' }), quiet: true }).done;
  const { reply } = await client.do('call', { ref: calendar, action: 'receive', input: { file: blob.id } }, { quiet: true }).done;
  return reply as { ids: string[]; left_out: string[] };
}
