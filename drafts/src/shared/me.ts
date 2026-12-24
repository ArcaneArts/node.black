import { ME, USERS } from '../data/people.ts';
import { usePlace } from './router.ts';

/** Whose eyes the drafts are seen through. `?as=lee` borrows Lee's. */
export function useMe(): string {
  const as = usePlace().shows.get('as');
  return USERS.some((one) => one.id === as) && as ? as : ME;
}
