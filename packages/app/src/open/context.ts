import { createContext, useContext } from 'react';
import type { DriverWeb } from '../driver.ts';

/** What the pages behind a link for anybody share. */
export interface Opening {
  /** The secret part of the link, for addresses. */
  link: string;
  drivers: readonly DriverWeb[];
}
export const OpenContext = createContext<Opening | null>(null);
export function useOpen(): Opening {
  const open = useContext(OpenContext);
  if (!open) throw new Error('This is only for what somebody opens with a link');
  return open;
}
