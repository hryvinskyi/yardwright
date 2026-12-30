// @ts-check
/** What the page of the project shows, part by part. */

import { h, useRef } from './preact.js';
import { Ending } from './project-ending.js';
import { Invitations } from './project-invitations.js';
import { NameAndColour, Shown } from './project-look.js';
import { NewProject } from './project-new.js';
import { People } from './project-people.js';
import { adminsText } from './project-words.js';
import { Part } from './settings-part.js';
import { tr } from './translate.js';

/** @typedef {import('./project-gateway.js').Project} Project */

/**
 * What the page is drawn with.
 * @typedef {object} ProjectPorts
 * @property {import('./project-desk.js').ProjectDesk} desk
 * @property {import('./new-project-desk.js').NewProjectDesk} projects
 * @property {string} me the viewer's handle
 * @property {string} base the path every address of the server's door starts with
 * @property {import('./secret-text.js').Copy | null} copy
 * @property {(secret: string) => string} linkWith the link of the invitation with this secret
 * @property {() => string} newKey
 * @property {import('./project-new.js').Leaving} leaving
 */

/** The items as files. @param {{ base: string }} props */
const Download = ({ base }) => h(
  Part,
  {
    id: 'project-download',
    title: tr('Download the items'),
    says: tr('Every item of the project in one file: a table with a line for each, or a document with all that is shown of each. The file is written while you download it, so it is not the project at one moment.'),
  },
  h(
    'div',
    { class: 'acts' },
    h('a', { class: 'btn', href: `${base}/project/items.csv`, download: '' }, tr('Table (CSV)')),
    h('a', { class: 'btn', href: `${base}/project/items.json`, download: '' }, tr('Document (JSON)')),
  ),
);

/** @param {{ ports: ProjectPorts, project: Project, title: import('./preact.js').RefObject<HTMLElement | null> }} props `title` is the page's */
function Parts({ ports: { desk, projects, me, base, copy, linkWith, newKey, leaving }, project, title }) {
  const mayChange = project.administers && !project.isClosed;
  return [
    project.administers || project.isClosed ? null : h('p', { key: 'whom' }, tr('Only an admin can change something here. Ask {admins}.', { admins: adminsText(project.people) })),
    h(NameAndColour, { key: 'look', desk, project, mayChange }),
    h(People, { key: 'people', desk, project, me, mayChange, copy }),
    h(Invitations, { key: 'invitations', desk, project, mayChange, copy, linkWith }),
    h(Download, { key: 'download', base }),
    h(NewProject, { key: 'new', desk: projects, here: project.slug, mayMake: project.makesProjects, newKey, copy, leaving }),
    mayChange ? h(Ending, { key: 'end', desk, slug: project.slug, title }) : null,
  ];
}

/** What is said of a project that is not read, or not any more. */
const UNREAD = Object.freeze({ reading: tr('Reading the project…'), failed: tr('The project could not be read.') });

/** @param {{ ports: ProjectPorts }} props */
export function ProjectView({ ports }) {
  const { status, project } = ports.desk.state();
  const title = useRef(/** @type {HTMLElement | null} */ (null));
  const again = () => {
    ports.desk.read().catch((error) => console.error('yw: the project could not be read', error));
  };
  return [
    h('div', { class: 'bar-top', key: 'top' }, h('h1', { ref: title, tabIndex: -1 }, tr('Project')), project === null ? null : h(Shown, { project })),
    h(
      'div',
      { class: 'settings__body', key: 'body' },
      status === 'shown' ? null : h(
        'p',
        { role: 'status', key: 'unread' },
        UNREAD[status],
        status === 'failed' ? [' ', h('button', { type: 'button', class: 'btn btn--small', key: 'again', onClick: again }, tr('Look again'))] : null,
      ),
      project === null ? null : h(Parts, { key: 'parts', ports, project, title }),
    ),
  ];
}
