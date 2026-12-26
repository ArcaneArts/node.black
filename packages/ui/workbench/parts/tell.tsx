import { FileText, Plus } from 'lucide-react';
import { Act, ActRow, Broken, Caught, Codes, Form, Front, Loading, NoAccess, NotHere, Nothing, Offline, say, Scan, Strip } from '../../src/index.ts';
import type { Specimen } from '../bench.ts';
import { ago } from '../sample.tsx';

/** Only looks like one. Nothing can read it. */
const SAMPLE = Array.from({ length: 25 }, (_, y) => Array.from({ length: 25 }, (_, x) => { const corner = (ox: number, oy: number) => { const [dx, dy] = [Math.abs(x - ox), Math.abs(y - oy)]; const far = Math.max(dx, dy); return far > 4 ? undefined : far === 4 || far === 2 ? '0' : '1'; }; return corner(3, 3) ?? corner(21, 3) ?? corner(3, 21) ?? ((x * 7 + y * 13 + x * y) % 5 < 2 ? '1' : '0'); }).join(''));

export const TELL: Specimen[] = [
  { of: 'say', state: 'press to see one', draw: () => <ActRow><Act do={{ label: 'Move to trash', does: () => { say('survey.pdf is in the trash', () => {}); } }} /></ActRow> },
  { of: 'Strip', state: 'attention, trouble, quiet', wide: true, draw: () => <><Strip title="Two versions, pick one." act={{ label: 'Keep both', does: () => {} }}>You and Dana both changed it while this Mac was offline.</Strip><Strip tone="trouble" title="Mail is not coming in.">The mail server refused the password.</Strip><Strip tone="quiet">You see this because you manage users.</Strip></> },
  { of: 'Offline', state: 'with what happens to changes', wide: true, draw: () => <Offline since={ago(26)}>One file goes out when you are back.</Offline> },
  { of: 'Nothing', state: 'with other ways', draw: () => <Nothing title="Your key is not in this browser" act={{ label: 'Use a passkey', does: () => {} }} others={[{ label: 'Get it from another device', does: () => {} }, { label: 'I lost all of them', does: () => {} }]}>Most passkeys bring it along.</Nothing> },
  { of: 'Nothing', state: 'empty, with what to do', draw: () => <Nothing title="Nothing in interviews yet" act={{ label: 'Files from this Mac', icon: Plus, does: () => {} }}>Drop files anywhere in this window, or pick some.</Nothing> },
  { of: 'Nothing', state: 'with an icon', draw: () => <Nothing icon={FileText} title="No preview for this kind" /> },
  { of: 'Front', state: 'signing in', draw: () => <div style={{ height: 460, overflow: 'hidden' }}><Front title="Sign in"><Form fields={[{ id: 'user', name: 'Name', holds: 'text', fills: 'username' }, { id: 'digits', name: 'Code', holds: 'text', fills: 'one-time-code' }]} does="Sign in" onSave={() => ({ digits: 'The name or the code is wrong' })} /></Front></div> },
  { of: 'Scan', state: 'with the same to type', draw: () => <Scan rows={SAMPLE} label="Signs this browser in" code="K7QF-93MD" /> },
  { of: 'Scan', state: 'on its way', draw: () => <Scan rows={undefined} label="One moment" /> },
  { of: 'Codes', state: 'to keep', draw: () => <Codes codes={['K7QF-93MD-XWPT-2HVA', '8RTC-0N5E-JQ4B-YS6G', 'M3ZD-V1KA-7T9P-E0WH', '5CXR-GQ82-NB6J-F4TY']} file="codes.txt" about="Codes for files.example.org" /> },
  { of: 'NoAccess', state: 'who decides', draw: () => <NoAccess name="legal" admins={['dana']} onAsk={() => {}} /> },
  { of: 'NotHere', state: 'offline, never opened', draw: () => <NotHere name="roof plan.png" /> },
  { of: 'Broken', state: 'a page', draw: () => <Broken wrong={new Error('broken')} again={() => {}} /> },
  { of: 'Caught', state: 'nothing wrong', draw: () => <Caught broken={() => null}><Loading as="side" /></Caught> },
  { of: 'Loading', state: 'rows', draw: () => <Loading /> },
  { of: 'Loading', state: 'a page', draw: () => <Loading as="page" /> },
  { of: 'Loading', state: 'pictures', draw: () => <Loading as="pictures" /> },
  { of: 'Loading', state: 'a panel', draw: () => <Loading as="side" /> },
];
