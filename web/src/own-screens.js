// @ts-check
/**
 * The parts of a page that draw and refresh themselves: the board, the office of the agents, the settings, the
 * project, the card that leads a new member to their first run, and the candidates of a person's machines. The modules of each are loaded once a page
 * has it.
 */

/** @typedef {import('./kanban.js').BoardDeps & import('./agents.js').AgentsPageDeps & import('./settings.js').SettingsPageDeps & import('./project.js').ProjectPageDeps} ScreenDeps */

/** @typedef {(element: HTMLElement, app: HTMLElement, deps: ScreenDeps) => Promise<unknown>} Draw */

/**
 * What is drawn in the place of a page's regions, by the element that it is drawn in.
 * @type {readonly { where: string, what: string, draw: Draw }[]}
 */
const SCREENS = Object.freeze([
  {
    where: '[data-kanban]',
    what: 'the board',
    draw: async (element, app, deps) => (await import('./kanban.js')).mountKanban(element, app, deps),
  },
  {
    where: '[data-agents]',
    what: 'the agents',
    draw: async (element, app, deps) => (await import('./agents.js')).mountAgents(element, app, deps),
  },
  {
    where: '[data-settings]',
    what: 'the settings',
    draw: async (element, app, deps) => (await import('./settings.js')).mountSettings(element, app, deps),
  },
  {
    where: '[data-project-page]',
    what: 'the project',
    draw: async (element, app, deps) => (await import('./project.js')).mountProject(element, app, deps),
  },
]);

/** @param {string} what @param {Promise<unknown>} drawn */
const reported = (what, drawn) => drawn.catch((error) => console.error(`yw: ${what} could not be drawn`, error));

/**
 * Draws what the page has of them, and answers whether it has one: the server draws the regions of any other.
 * @param {HTMLElement} app the `.app` element
 * @param {ScreenDeps} deps
 * @returns {boolean}
 */
export function drawOwnScreen(app, deps) {
  for (const { where, what, draw } of SCREENS) {
    const element = app.querySelector(where);
    if (element instanceof HTMLElement) {
      reported(what, draw(element, app, deps));
      return true;
    }
  }
  return false;
}

/**
 * Draws the card that leads a new member to their first run, on a page that has one.
 * @param {HTMLElement} app the `.app` element
 * @param {import('./first-steps.js').FirstStepsDeps} deps
 * @returns {void}
 */
export function drawFirstSteps(app, deps) {
  const card = app.querySelector('[data-first-steps]');
  if (card instanceof HTMLElement) {
    reported('the first steps', import('./first-steps.js').then(({ mountFirstSteps }) => mountFirstSteps(card, deps)));
  }
}

/**
 * Draws the candidates of the person's machines, on a page that has a place for them.
 * @param {HTMLElement} app the `.app` element
 * @param {import('./candidates.js').CandidatesDeps} deps
 * @returns {void}
 */
export function drawCandidates(app, deps) {
  const desk = app.querySelector('[data-candidate-desk]');
  if (desk instanceof HTMLElement) {
    reported('the candidates of the machines', import('./candidates.js').then(({ mountCandidates }) => mountCandidates(desk, app, deps)));
  }
}
