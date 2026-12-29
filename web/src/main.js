// @ts-check
/**
 * The entry point of every page: records the viewer's offset, localizes the page's times, formats its
 * texts and keeps the page drawn as the person chose; on a page drawn in the frame (its `.app` element),
 * it also makes the rail a menu on narrow screens and folds it on wide ones, serves the copy buttons and
 * the keys of every page, keeps the screen's regions current from the page's one event stream, swaps the inspector
 * in place, opens the search palette, marks the news a person opens as read, has a form of choices ask
 * for the words it lacks, lists the person's saved texts, and the files their machines name, where they
 * write and keeps each conversation live on that same stream. The board, the office of the agents and the settings, on the pages that have
 * one, draw and refresh themselves, and the board moves through its own addresses in place of the
 * inspector. Each region swapped in is localized, its copy buttons shown, the rail's menu state applied,
 * and the conversation in it mounted, while the one of the region it replaced is torn down. Whatever
 * finds the session ended shows the page's session-ended notice, whose link has the person come back once
 * they signed in. The form to sign out notes who asked for it, so that what they typed and did not send
 * goes once they are signed out.
 */

import { browserAlerts } from './browser-alerts.js';
import { mountCopy } from './copy.js';
import { editorChoice } from './editors.js';
import { formatInPlace } from './formatted-in-place.js';
import { mountInspector } from './inspector.js';
import { mountKeyLabels } from './key-labels.js';
import { localizeTimes, rememberZone } from './local-times.js';
import { pageLook } from './look.js';
import { newsReadNotice } from './news-read-notice.js';
import { mountNewsReading } from './news-reading.js';
import { createOffers } from './offers.js';
import { mountOwnWords } from './own-words.js';
import { pageCommands } from './page-commands.js';
import { mountPageKeys } from './page-keys.js';
import { pageNotices } from './page-notices.js';
import { PAGE_TIMER } from './page-timer.js';
import { mountPalette } from './palette.js';
import { commandKeyOf } from './platform.js';
import { questionNotifications } from './question-notifications.js';
import { mountRailFold } from './rail-fold.js';
import { mountRailMenu } from './rail-menu.js';
import { pageAddress } from './readable-address.js';
import { fetchRegions } from './region-answer.js';
import { savedTexts } from './saved-texts.js';
import { doorOf } from './screen-config.js';
import { mountScreen } from './screen-view.js';
import { sendKey } from './send-key.js';
import { mountSignInLinks } from './sign-in-link.js';
import { mountSignOut } from './sign-out.js';
import { catchingUp } from './stream-catch-up.js';
import { mountTextOffer } from './text-offer.js';
import { mount as mountThread } from './thread-view.js';
import { isLocalPath } from './view-config.js';

/**
 * Fetching the regions of a page of this service, telling an answer that lands on the sign-in page
 * at `loginPath`, or that was drawn for another than `member`, as an ended session.
 * @param {{ loginPath: string | undefined, member: string | undefined }} shown
 * @returns {import('./region-answer.js').FetchRegions}
 */
const regionsOfPages = (shown) => (url, names, options = {}) => fetchRegions(url, names, { ...options, ...shown });

/** The path of the sign-in page the frame names. @param {string | undefined} named */
const loginPathOf = (named) => (named !== undefined && isLocalPath(named) ? named : undefined);

/** How many of the stream's newest events a conversation mounted later can catch up on. */
const CATCH_UP_EVENTS = 512;

/** The system's clock, given to the modules that write times against the current one. */
const clock = Object.freeze({ now: () => new Date() });

/**
 * Draws the board of the page that has one. Its modules are loaded once a page needs them.
 * @param {HTMLElement} board
 * @param {HTMLElement} app
 * @param {Omit<import('./kanban.js').BoardDeps, 'clock' | 'window'>} deps
 * @returns {void}
 */
function startBoard(board, app, deps) {
  import('./kanban.js')
    .then(({ mountKanban }) => mountKanban(board, app, { ...deps, clock, window }))
    .catch((error) => {
      console.error('yw: the board could not be drawn', error);
    });
}

/**
 * Draws the agents of the page that shows them. Its modules are loaded once a page needs them.
 * @param {HTMLElement} office
 * @param {HTMLElement} app
 * @param {import('./stream-catch-up.js').SubscribeAfter} subscribe
 * @param {import('./look.js').PageLook} look
 * @param {() => void} onSignedOut
 * @returns {void}
 */
function startOffice(office, app, subscribe, look, onSignedOut) {
  import('./agents.js')
    .then(({ mountAgents }) => mountAgents(office, app, { clock, subscribe, window, look, onSignedOut }))
    .catch((error) => {
      console.error('yw: the agents could not be drawn', error);
    });
}

/**
 * Draws the settings of the page that shows them. Its modules are loaded once a page needs them.
 * @param {HTMLElement} settings
 * @param {HTMLElement} app
 * @param {Omit<import('./settings.js').SettingsPageDeps, 'window'>} deps
 * @returns {void}
 */
function startSettings(settings, app, deps) {
  import('./settings.js')
    .then(({ mountSettings }) => mountSettings(settings, app, { ...deps, window }))
    .catch((error) => {
      console.error('yw: the settings could not be drawn', error);
    });
}

/**
 * Reads the person's saved texts. The door it goes through is loaded once somebody calls one.
 * @param {HTMLElement} app
 * @returns {ReturnType<import('./kanban-gateway.js').KanbanGateway['savedTexts']>}
 */
async function readTexts(app) {
  try {
    const { kanbanGateway } = await import('./kanban-gateway.js');
    return await kanbanGateway(doorOf(app.dataset)).savedTexts(new AbortController().signal);
  } catch (error) {
    console.error('yw: the saved texts could not be read', error);
    return { kind: 'failed' };
  }
}

/**
 * The files the person's machines name. What asks for them is loaded once somebody calls one.
 * @param {HTMLElement} app
 * @param {() => void} onSignedOut
 * @param {() => void} onChange
 * @returns {import('./text-offer.js').FilesDesk}
 */
function namedFiles(app, onSignedOut, onChange) {
  /** @type {import('./machine-files.js').MachineFiles | null} */
  let desk = null;
  let isLoading = false;
  const load = async () => {
    isLoading = true;
    try {
      const [{ machineFiles }, { kanbanGateway }] = await Promise.all([import('./machine-files.js'), import('./kanban-gateway.js')]);
      const { control, send, files } = kanbanGateway(doorOf(app.dataset));
      desk = machineFiles({
        control,
        send,
        files,
        timer: PAGE_TIMER,
        now: () => clock.now().getTime(),
        hidden: () => app.ownerDocument.hidden,
        onChange,
        onSignedOut,
      });
      onChange();
    } catch (error) {
      console.error('yw: the files of the machines could not be looked up', error);
    } finally {
      isLoading = false;
    }
  };
  return {
    seek(whose, typed, isNew) {
      if (desk !== null) {
        desk.seek(whose, typed, isNew);
      } else if (isNew && !isLoading) {
        load();
      }
    },
    offered: (whose, typed) => desk?.offered(whose, typed) ?? null,
  };
}

/**
 * Wires the live behaviour of a page drawn in the frame.
 * @param {HTMLElement} app the `.app` element
 * @param {import('./look.js').PageLook} look
 * @returns {void}
 */
function startScreen(app, look) {
  const doc = app.ownerDocument;
  const login = loginPathOf(app.dataset.loginUrl);
  const pages = regionsOfPages({ loginPath: login, member: app.dataset.member });
  const signedOut = pageNotices(doc).showEnded;
  const address = pageAddress(app, window.location);
  if (login !== undefined) {
    mountSignInLinks(doc, { login, address });
  }
  mountSignOut(doc, () => window.sessionStorage);
  const railMenu = mountRailMenu(app);
  mountRailFold(app, look);
  const sends = sendKey(window);
  /** @type {import('./offers.js').Offers<import('./key-help-view.js').KeyGroup>} */
  const keyHelp = createOffers();
  /** @type {import('./offers.js').Offers<import('./palette-commands.js').Command>} */
  const commands = createOffers();
  const showHelp = () => {
    import('./key-help-view.js')
      .then(({ showKeys }) => showKeys(doc, keyHelp.all()))
      .catch((error) => {
        console.error('yw: the keys could not be shown', error);
      });
  };
  const open = (/** @type {string} */ href) => window.location.assign(href);
  mountPageKeys(app, { help: keyHelp, commandKey: commandKeyOf(window), sendsWith: sends.chosen, showHelp, open });
  const alerts = browserAlerts(window);
  const questions = questionNotifications(doc, window, alerts);
  const updateQuestions = () => {
    const keys = app.querySelector('[data-questions-link]')?.getAttribute('data-waiting-turns') ?? '';
    questions.update(keys.split(' ').filter(Boolean));
  };
  updateQuestions();
  const copy = mountCopy(doc.body, {
    clipboard: window.navigator.clipboard,
    location: window.location,
    toast: doc.querySelector('[data-toast]'),
  });
  /** The conversations mounted, by root, with their teardowns. @type {Map<HTMLElement, () => void>} */
  const conversations = new Map();
  /** @type {import('./stream-catch-up.js').SubscribeAfter} */
  let subscribe = () => () => {};

  /**
   * Tears down the conversations no longer on the page and mounts those inside `scope`.
   * @param {ParentNode} scope
   */
  const mountConversations = (scope) => {
    for (const [root, teardown] of conversations) {
      if (!root.isConnected) {
        teardown();
        conversations.delete(root);
      }
    }
    scope.querySelectorAll('[data-thread-view]').forEach((root) => {
      if (root instanceof HTMLElement && !conversations.has(root)) {
        conversations.set(
          root,
          mountThread(root, { clock, subscribe, fetchRegions: pages, address }),
        );
      }
    });
  };

  /** @param {Element} region */
  const onSwap = (region) => {
    localizeTimes(region, clock);
    copy.reveal(region);
    if (region.getAttribute('data-region') === 'rail') {
      railMenu.sync(region);
    }
    updateQuestions();
    mountConversations(region);
  };

  const screen = mountScreen(app, { fetchRegions: pages, location: window.location, onSwap, backgroundAlerts: alerts.active });
  subscribe = catchingUp(screen.subscribe, CATCH_UP_EVENTS);
  const newsRead = newsReadNotice(window, screen.refresh);
  /** What draws and refreshes itself, by the element it is drawn in. @type {Readonly<Record<string, (element: HTMLElement) => void>>} */
  const ownScreens = {
    '[data-kanban]': (board) => startBoard(board, app, { subscribe, alerts, editors: editorChoice(window), keyHelp, commands, onSignedOut: signedOut }),
    '[data-agents]': (office) => startOffice(office, app, subscribe, look, signedOut),
    '[data-settings]': (settings) => startSettings(settings, app, { subscribe, look, sends, editors: editorChoice(window), alerts, showHelp, onSignedOut: signedOut }),
  };
  /** Wires a page whose regions the server draws. */
  const startServed = () => {
    mountInspector(app, {
      address,
      fetchRegions: pages,
      history: window.history,
      location: window.location,
      keyHelp,
      onSwap,
      onNavigate: screen.onNavigate,
      showSignedOut: signedOut,
    });
    mountNewsReading(app, {
      open: (to) => window.location.assign(to),
      onRead: () => {
        newsRead.tell();
        screen.refresh();
      },
      onForm: newsRead.tellFromNextPage,
    });
  };
  const own = Object.entries(ownScreens).flatMap(([where, begin]) => {
    const element = app.querySelector(where);
    return element instanceof HTMLElement ? [() => begin(element)] : [];
  });
  (own.length === 0 ? [startServed] : own).forEach((begin) => begin());
  mountKeyLabels(doc, app);
  mountPalette(doc, app, {
    fetchRegions: pages,
    commands: () => [...commands.all(), ...pageCommands(app, { look, showHelp, open })],
    onSignedOut: signedOut,
  });
  mountConversations(doc);
  mountOwnWords(doc);
  mountTextOffer(
    doc,
    savedTexts({ read: () => readTexts(app), now: () => clock.now().getTime(), onSignedOut: signedOut }),
    (onChange) => namedFiles(app, signedOut, onChange),
  );
}

function start() {
  rememberZone(document, clock);
  localizeTimes(document, clock);
  formatInPlace(document);
  const look = pageLook(window);
  const app = document.querySelector('.app');
  if (app instanceof HTMLElement) {
    startScreen(app, look);
  }
}

if (document.readyState === 'loading') {
  document.addEventListener('DOMContentLoaded', start, { once: true });
} else {
  start();
}
