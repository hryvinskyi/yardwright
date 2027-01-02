// @ts-check
/**
 * The entry point of every page: records the viewer's offset, localizes the page's times, formats its
 * texts and keeps the page drawn as the person chose; on a page drawn in the frame (its `.app` element),
 * it also makes the rail a menu on narrow screens and folds it on wide ones, serves the copy buttons and
 * the keys of every page, keeps the screen's regions current from the page's one event stream, swaps the
 * inspector in place, opens the search palette, marks the news a person opens as read, has a form of
 * choices ask for the words it lacks, lists the person's saved texts, the files their machines name and
 * what they can do where they write, and keeps each conversation live on that same stream. The board, the
 * office of the agents, the settings and the project, on the pages that have one, draw and refresh
 * themselves, and the board moves through its own addresses in place of the inspector. Each region swapped
 * in is localized, its copy buttons shown, the rail's menu state applied, and the conversation in it
 * mounted, while the one of the region it replaced is torn down. The card that leads a new member to their
 * first run and the candidates of the person's machines, on the pages that have them, keep themselves current beside
 * the regions; the candidates are told when the list they stand over or the inspector was swapped. Whatever finds the
 * session ended shows the page's session-ended notice, whose link has the person come back once they signed in. While
 * the server does not answer, or the page cannot follow the work, a strip above the work says so, and nothing is sent.
 * The form to sign out notes who asked for it, so that what they typed and did not send goes once they are
 * signed out; what was noted before the page is settled first.
 */

import { browserAlerts } from './browser-alerts.js';
import { fieldCommands } from './command-offer.js';
import { mountConnectionStrip } from './connection-strip.js';
import { mountCopy } from './copy.js';
import { editorChoice } from './editors.js';
import { mountFieldOffer } from './field-offer.js';
import { formatInPlace } from './formatted-in-place.js';
import { holdForms } from './held-forms.js';
import { mountInspector } from './inspector.js';
import { mountKeyLabels } from './key-labels.js';
import { localizeTimes, rememberZone } from './local-times.js';
import { pageLook } from './look.js';
import { machinePlaces } from './machine-places.js';
import { namedFiles } from './named-files.js';
import { followMovingRegions } from './moving-regions.js';
import { newsReadNotice } from './news-read-notice.js';
import { mountNewsReading } from './news-reading.js';
import { createOffers } from './offers.js';
import { mountOwnWords } from './own-words.js';
import { pageCommands } from './page-commands.js';
import { pageConnection } from './page-connection.js';
import { mountPageKeys } from './page-keys.js';
import { pageLanguage } from './page-language.js';
import { pageNotices } from './page-notices.js';
import { PAGE_TIMER } from './page-timer.js';
import { mountPalette } from './palette.js';
import { commandKeyOf } from './platform.js';
import { drawCandidates, drawFirstSteps, drawOwnScreen } from './own-screens.js';
import { questionNotifications } from './question-notifications.js';
import { mountRailFold } from './rail-fold.js';
import { mountRailMenu } from './rail-menu.js';
import { pageAddress } from './readable-address.js';
import { fetchRegions } from './region-answer.js';
import { mountReleaseNews, releaseNews } from './release-news.js';
import { savedTexts } from './saved-texts.js';
import { doorOf } from './screen-config.js';
import { mountScreen } from './screen-view.js';
import { sendKey } from './send-key.js';
import { mountSignInLinks } from './sign-in-link.js';
import { mountSignOut, settleSignOuts } from './sign-out.js';
import { catchingUp } from './stream-catch-up.js';
import { textSource } from './text-offer.js';
import { mount as mountThread } from './thread-view.js';
import { tr } from './translate.js';
import { isLocalPath, required } from './view-config.js';

/**
 * Fetching the regions of a page of this service, telling an answer that lands on the sign-in page
 * at `loginPath`, or that was drawn for another than `member`, as an ended session.
 * @param {{ loginPath: string | undefined, member: string, fetchImpl: typeof fetch }} shown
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
 * Reads the person's saved texts. The door it goes through is loaded once somebody calls one.
 * @param {import('./server-door.js').DoorOptions} door
 * @returns {ReturnType<import('./kanban-gateway.js').KanbanGateway['savedTexts']>}
 */
async function readTexts(door) {
  try {
    const { kanbanGateway } = await import('./kanban-gateway.js');
    return await kanbanGateway(door).savedTexts(new AbortController().signal);
  } catch (error) {
    console.error('yw: the saved texts could not be read', error);
    return { kind: 'failed' };
  }
}

/**
 * Wires the live behaviour of a page drawn in the frame.
 * @param {HTMLElement} app the `.app` element
 * @param {import('./look.js').PageLook} look
 * @param {import('./page-language.js').PageLanguage} language
 * @returns {void}
 */
function startScreen(app, look, language) {
  const doc = app.ownerDocument;
  const login = loginPathOf(app.dataset.loginUrl);
  const connection = pageConnection(window, required(app.dataset, 'sessionUrl'));
  const { fetch: fetchImpl, isLost } = connection;
  const door = { ...doorOf(app.dataset), fetchImpl, isLost };
  const strip = mountConnectionStrip(doc, connection, clock);
  holdForms(doc, { isLost, onHeld: () => strip.missed(tr('Nothing was sent.')) });
  const pages = regionsOfPages({ loginPath: login, member: door.member, fetchImpl });
  const notices = pageNotices(doc);
  const signedOut = () => {
    connection.over();
    notices.showEnded();
  };
  const address = pageAddress(app, window.location);
  if (login !== undefined) {
    mountSignInLinks(doc, { login, address });
  }
  const tab = () => window.sessionStorage;
  settleSignOuts(tab, door.member);
  mountSignOut(doc, tab);
  const railMenu = mountRailMenu(app);
  mountRailFold(app, look);
  const sends = sendKey(window);
  /** @type {import('./offers.js').Offers<import('./key-help-view.js').KeyGroup>} */
  const keyHelp = createOffers();
  /** @type {import('./offers.js').Offers<import('./palette-commands.js').Command>} */
  const commands = createOffers();
  const actions = fieldCommands();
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
  /** The conversations mounted, by root. @type {Map<HTMLElement, import('./thread-view.js').Conversation>} */
  const conversations = new Map();
  /** @type {import('./stream-catch-up.js').SubscribeAfter} */
  let subscribe = () => () => {};

  /**
   * Tears down the conversations no longer on the page and mounts those inside `scope`.
   * @param {ParentNode} scope
   */
  const mountConversations = (scope) => {
    for (const [root, conversation] of conversations) {
      if (!root.isConnected) {
        conversation.teardown();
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

  /** Who is told when a region was swapped, each with its name. @type {Set<{ name: string, told: () => void }>} */
  const followers = new Set();
  /** @param {string} name @param {() => void} told */
  const followRegion = (name, told) => {
    const follower = { name, told };
    followers.add(follower);
    return () => {
      followers.delete(follower);
    };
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
    followers.forEach(({ name, told }) => {
      if (name === region.getAttribute('data-region')) {
        told();
      }
    });
  };

  const screen = mountScreen(app, {
    fetchRegions: pages,
    location: window.location,
    onSwap,
    onLeft: (region, incoming) => conversations.forEach((conversation, root) => {
      if (region.contains(root)) {
        conversation.catchUp(incoming);
      }
    }),
    backgroundAlerts: alerts.active,
    connection,
  });
  subscribe = catchingUp(screen.subscribe, CATCH_UP_EVENTS);
  const newsRead = newsReadNotice(window, screen.refresh);
  const releases = releaseNews(window, required(app.dataset, 'release'));
  const ofPage = { connection, door, onSignedOut: signedOut, editors: editorChoice(window), alerts, window };
  /** Wires a page whose regions the server draws. */
  const startServed = () => {
    mountInspector(app, {
      address,
      fetchRegions: pages,
      history: window.history,
      location: window.location,
      keyHelp,
      onSwap,
      onNavigate: () => {
        strip.settle();
        screen.onNavigate();
      },
      onUnanswered: () => strip.missed(tr('That could not be shown.')),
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
    followMovingRegions(app, { readUnless: screen.readUnless, timer: PAGE_TIMER });
  };
  const drawsItself = drawOwnScreen(app, {
    ...ofPage, clock, subscribe, look, language, releases, sends, showHelp, places: machinePlaces(window), keyHelp, commands, offerActions: actions.offer,
  });
  if (!drawsItself) {
    startServed();
  }
  mountReleaseNews(app, releases);
  drawFirstSteps(app, ofPage);
  drawCandidates(app, { ...ofPage, clock, followRegion });
  mountKeyLabels(doc, app);
  mountPalette(doc, app, {
    fetchRegions: pages,
    commands: () => [...commands.all(), ...pageCommands(app, { look, showHelp, open })],
    onSignedOut: signedOut,
  });
  mountConversations(doc);
  mountOwnWords(doc);
  mountFieldOffer(doc, (desk) => [
    actions.source(desk),
    textSource(
      doc,
      savedTexts({ read: () => readTexts(door), now: () => clock.now().getTime(), onSignedOut: signedOut }),
      (onChange) => namedFiles(doc, door, { clock, onChange, onSignedOut: signedOut }),
      desk,
    ),
  ]);
}

function start() {
  rememberZone(document, clock);
  localizeTimes(document, clock);
  formatInPlace(document);
  const look = pageLook(window);
  const language = pageLanguage(window);
  const app = document.querySelector('.app');
  if (app instanceof HTMLElement) {
    startScreen(app, look, language);
  }
}

if (document.readyState === 'loading') {
  document.addEventListener('DOMContentLoaded', start, { once: true });
} else {
  start();
}
