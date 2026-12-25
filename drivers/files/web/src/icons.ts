import { Archive, BookOpenText, ContactRound, File, FileAudio, FileCode, FileText, FileVideo, Globe, Image, Mails, NotebookText, Table, Type } from 'lucide-react';
import type { What } from './what.ts';

export const ICONS: Readonly<Record<What, typeof File>> = { picture: Image, page: NotebookText, rich: NotebookText, plain: FileText, code: FileCode, video: FileVideo, sound: FileAudio, pdf: BookOpenText, web: Globe, grid: Table, font: Type, archive: Archive, mailbox: Mails, people: ContactRound, reading: FileText, other: File };
