import { Archive, BookOpenText, File, FileAudio, FileCode, FileText, FileVideo, Globe, Image, NotebookText, Table, Type } from 'lucide-react';
import type { What } from './what.ts';

export const ICONS: Readonly<Record<What, typeof File>> = { picture: Image, page: NotebookText, rich: NotebookText, plain: FileText, code: FileCode, video: FileVideo, sound: FileAudio, pdf: BookOpenText, web: Globe, grid: Table, font: Type, archive: Archive, reading: FileText, other: File };
