import { FileText, Plus } from 'lucide-react';
import { Act, ActRow, Form, Front, Loading, NoAccess, NotHere, Nothing, Offline, say, Strip } from '../../src/index.ts';
import type { Specimen } from '../bench.ts';
import { ago } from '../sample.tsx';

export const TELL: Specimen[] = [
  { of: 'say', state: 'press to see one', draw: () => <ActRow><Act do={{ label: 'Move to trash', does: () => { say('survey.pdf is in the trash', () => {}); } }} /></ActRow> },
  { of: 'Strip', state: 'attention, trouble, quiet', wide: true, draw: () => <><Strip title="Two versions, pick one." act={{ label: 'Keep both', does: () => {} }}>You and Dana both changed it while this Mac was offline.</Strip><Strip tone="trouble" title="Mail is not coming in.">The password for this account was refused.</Strip><Strip tone="quiet">You see this because you manage users.</Strip></> },
  { of: 'Offline', state: 'with what happens to changes', wide: true, draw: () => <Offline since={ago(26)}>One file goes out when you are back.</Offline> },
  { of: 'Nothing', state: 'empty, with what to do', draw: () => <Nothing title="Nothing in interviews yet" act={{ label: 'Files from this Mac', icon: Plus, does: () => {} }}>Drop files anywhere in this window, or pick some.</Nothing> },
  { of: 'Nothing', state: 'with an icon', draw: () => <Nothing icon={FileText} title="No preview for this kind" /> },
  { of: 'Front', state: 'signing in', draw: () => <div style={{ height: 460, overflow: 'hidden' }}><Front title="Sign in"><Form fields={[{ id: 'user', name: 'Name', holds: 'text', fills: 'username' }, { id: 'password', name: 'Password', holds: 'secret', fills: 'current-password' }]} does="Sign in" onSave={() => ({ password: 'The name or the password is wrong' })} /></Front></div> },
  { of: 'NoAccess', state: 'who decides', draw: () => <NoAccess name="legal" admins={['dana']} onAsk={() => {}} /> },
  { of: 'NotHere', state: 'offline, never opened', draw: () => <NotHere name="roof plan.png" /> },
  { of: 'Loading', state: 'rows', draw: () => <Loading /> },
  { of: 'Loading', state: 'a page', draw: () => <Loading as="page" /> },
  { of: 'Loading', state: 'pictures', draw: () => <Loading as="pictures" /> },
  { of: 'Loading', state: 'a panel', draw: () => <Loading as="side" /> },
];
