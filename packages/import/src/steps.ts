// How to take one's things out at each service. Their menus change, so each has a
// link to what they say themselves. Last compared with that in December 2026.

export type ServiceId = 'google' | 'notion' | 'slack' | 'trello';

export interface Steps {
  id: ServiceId;
  name: string;
  /** What becomes of it here. */
  note: string;
  /** One line for each step. */
  steps: readonly string[];
  /** What somebody should know before they start over there. */
  know: string;
  /** Where the service explains it. */
  help: string;
  /** It can come in several files, which belong together. */
  several?: boolean;
}

export const SERVICES: readonly Steps[] = [
  {
    id: 'google', name: 'Google', note: 'Drive, Photos, Calendar, Contacts, Keep, Chat, Tasks and mail', several: true,
    steps: [
      'Open [takeout.google.com](https://takeout.google.com) on a computer and sign in. Everything you have there is ticked. Take out what you do not need.',
      'Press **Next step**. Keep **Send download link via email** and **Export once**.',
      'Choose **.zip**, and not .tgz. Choose **50 GB** as the size, or 10 GB if your connection breaks often.',
      'Press **Create export**. Google sends you a mail, mostly on the same day. For many years of photos it can take a few days.',
      'Download **all** files within 7 days. Their names end in `-001.zip`, `-002.zip` and so on. Do not rename or unpack them.',
      'Choose all of them here at once.',
    ],
    know: 'Documents come as Word, Excel and PowerPoint files, and they open here. What others share with you is not in it, only what is yours. A company or school can forbid this.',
    help: 'https://support.google.com/accounts/answer/3024190',
  },
  {
    id: 'notion', name: 'Notion', note: 'Pages become notes, databases become tables, and links keep working',
    steps: [
      'Open Notion on a computer. Go to **Settings**, then **General**.',
      'Press **Export all workspace content**. If it offers **Include private pages**, turn that on, or yours stay behind.',
      'Choose **Markdown & CSV**, with everything in it. Leave **Create folders for subpages** on.',
      'Wait for the mail from Notion. It can take up to 30 hours, and the link in it works for 7 days.',
      'Download the `.zip` and choose it here. Do not unpack it.',
    ],
    know: 'For a single page, open it and choose **Export** in its menu at the top right. Comments and older versions are not in the file.',
    help: 'https://www.notion.com/help/export-your-content',
  },
  {
    id: 'slack', name: 'Slack', note: 'Channels with everything that was said',
    steps: [
      'An owner or admin of the workspace opens **Admin** in the sidebar on a computer, then **Workspace settings**.',
      'Under **Security**, choose **Import & export data**, and there **Export**.',
      'Choose how far back it goes, and press **Start Export**.',
      'Wait for the mail from Slack, and press **Ready for download** on the page it leads to.',
      'Choose the `.zip` here. Do not unpack it.',
    ],
    know: 'Whether private channels and direct messages are in it depends on what your company pays for. Files are only links in there.',
    help: 'https://slack.com/help/articles/201658943-Export-your-workspace-data',
  },
  {
    id: 'trello', name: 'Trello', note: 'A board becomes a table with its cards',
    steps: [
      'Open the board, and its menu at the top right.',
      'Choose **Print, export, and share**, then **Export as JSON**.',
      'If the browser shows a page full of text, save that page as a file.',
      'Choose the `.json` here. Each board is a file of its own.',
    ],
    know: 'Of comments, only those among the last 1,000 things that happened on the board are in it.',
    help: 'https://support.atlassian.com/trello/docs/exporting-data-from-trello/',
  },
];

/** The steps as Markdown, numbered. */
export const asList = ({ steps }: Steps): string => steps.map((step, n) => `${n + 1}. ${step}`).join('\n');
