import type { ReactNode } from 'react';

/** One component in one state. */
export interface Specimen {
  /** The component it shows, exactly as it is exported. */
  of: string;
  state: string;
  draw: () => ReactNode;
  /** Needs more width than a card. */
  wide?: boolean;
}

/** A whole window, made only from components. */
export interface Example {
  id: string;
  title: string;
  draw: () => ReactNode;
}
