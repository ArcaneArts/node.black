// Every driver whose screens are in the main app. Add yours here.

import type { DriverWeb } from '@node-black/app';
import applet from '@node-black/applet-web';
import automation from '@node-black/automation-web';
import calendar from '@node-black/calendar-web';
import chat from '@node-black/chat-web';
import computer from '@node-black/computer-web';
import domain from '@node-black/domain-web';
import files from '@node-black/files-web';
import form from '@node-black/form-web';
import bringing from '@node-black/import';
import mail from '@node-black/mail-web';
import mount from '@node-black/mount-web';
import repository from '@node-black/repository-web';
import notes from '@node-black/notes-web';
import table from '@node-black/table-web';
import users from '@node-black/users';
import vault from '@node-black/vault-web';

export const DRIVERS: readonly DriverWeb[] = [files, users, notes, mail, calendar, chat, table, form, repository, mount, computer, domain, automation, applet, vault, bringing];
