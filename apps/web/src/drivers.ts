// Every driver whose screens are in the main app. Add yours here.

import type { DriverWeb } from '@node-black/app';
import exampleCalendar from '@node-black/example-calendar-web';
import files from '@node-black/files-web';
import mail from '@node-black/mail-web';
import users from '@node-black/users-web';
import { madeUp } from './made-up.ts';

export const DRIVERS: readonly DriverWeb[] = [files, users, mail, exampleCalendar, madeUp];
