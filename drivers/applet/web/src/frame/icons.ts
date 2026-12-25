// The icons an app can name. Few, so that they come with the frame.
import type { Icon } from '@node-black/ui';
import { Anchor, Archive, Bell, BookOpen, Box, CalendarDays, Camera, Car, Check, CircleAlert, Clock, Coffee, Copy, Eye, File, Flag, Folder, Heart, House, KeyRound, List, Lock, Mail, Map, MessageSquare, Minus, Moon, Pencil, Phone, Play, Plus, RefreshCw, Sailboat, Search, Settings, Star, Sun, Tag, Trash2, Truck, Undo2, User, Users, Wallet, Waves, Wrench, X } from 'lucide-react';
import type { ICONS } from '../kit/parts.ts';

export const SHAPES: Readonly<Record<(typeof ICONS)[number], Icon>> = {
  alert: CircleAlert, anchor: Anchor, archive: Archive, bell: Bell, book: BookOpen, box: Box, calendar: CalendarDays, camera: Camera, car: Car, check: Check, clock: Clock, coffee: Coffee, copy: Copy, edit: Pencil, eye: Eye, file: File, flag: Flag, folder: Folder, heart: Heart, home: House, key: KeyRound, list: List, lock: Lock,
  mail: Mail, map: Map, message: MessageSquare, minus: Minus, money: Wallet, moon: Moon, phone: Phone, play: Play, plus: Plus, refresh: RefreshCw, sailboat: Sailboat, search: Search, settings: Settings, star: Star, sun: Sun, tag: Tag, tool: Wrench, trash: Trash2, truck: Truck, undo: Undo2, user: User, users: Users, waves: Waves, x: X,
};
