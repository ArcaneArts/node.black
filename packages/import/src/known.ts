// Whether a file looks like something another service gave out. Only the server
// really knows. This is for the line at the top of its page, so a wrong guess
// costs nothing.

/** By the names at the top of an archive. */
export function serviceIn(names: readonly string[]): string | null {
  const has = (name: string) => names.includes(name);
  if ((has('users.json') || has('org_users.json')) && ['channels.json', 'groups.json', 'dms.json', 'mpims.json'].some(has)) return 'Slack';
  return null;
}

/** By how a JSON file begins. */
export function serviceOf(text: string): string | null {
  const says = (name: string) => text.includes(`"${name}"`);
  if (!text.trimStart().startsWith('{')) return null;
  return ['idOrganization', 'labelNames', 'commentCard', 'idMemberCreator'].some(says) ? 'Trello' : null;
}
