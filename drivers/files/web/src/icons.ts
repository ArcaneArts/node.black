import { Archive, BookOpenText, ContactRound, File, FileAudio, FileCode, FileText, FileVideo, Globe, Image, KeyRound, Mails, NotebookText, ScrollText, Table, Type } from 'lucide-react';
import type { What } from './what.ts';

export const ICONS: Readonly<Record<What, typeof File>> = { picture: Image, page: NotebookText, rich: NotebookText, plain: FileText, code: FileCode, log: ScrollText, env: KeyRound, video: FileVideo, sound: FileAudio, pdf: BookOpenText, web: Globe, grid: Table, font: Type, archive: Archive, mailbox: Mails, people: ContactRound, reading: FileText, other: File };
