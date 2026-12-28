// @ts-check
/**
 * The search palette: a dialog over the page that searches the project as the person types and
 * opens a hit here or outside, from the keyboard. It opens on `⌘K` or `Ctrl K`, on `/` outside a
 * field, and on a click or a character typed in the rail's search box, carrying what was typed
 * there; focus alone never opens it, since closing it gives the focus back to where it was, or to
 * what stands there when the page was refreshed meanwhile. The hits are the server's: after a pause
 * in the typing the palette asks the search for its compact answer and shows a copy of its results
 * region. The rail's search box still submits without scripts, and so does the palette's when it has
 * no hit to act on. What it lists always answers the query in its box: a search that fails, or is
 * still being asked, leaves no hit to open, and a failed one says so in place of the hint, politely
 * announced, until the next answer, with the search's own page to choose. Above them stands what the
 * page can do, as it was on offer when the palette opened: that needs no answer, so it is there to
 * choose while the search is asked.
 */

import { isComposing, keyName } from './key-name.js';
import { isTyped } from './key-taken.js';
import { matching } from './palette-commands.js';
import { commandRows } from './palette-commands-view.js';
import { standIn } from './region-swap.js';
import { findRegion } from './region-on-page.js';
import { next } from './palette-keys.js';
import { offered } from './palette-offer.js';
import { createPaletteSearch } from './palette-search.js';

/** The rail's search box. */
const RAIL_INPUT = 'form[data-search] input[name="q"]';

/**
 * What the palette is given.
 * @typedef {object} PaletteDeps
 * @property {import('./region-answer.js').FetchRegions} fetchRegions
 * @property {() => readonly import('./palette-commands.js').Command[]} commands what can be done on the
 *   page now
 * @property {() => void} onSignedOut called when the session turns out to have ended
 */

/** @type {WeakSet<Element>} */
const mounted = new WeakSet();

/**
 * Makes the palette rendered after `app` work. Mounting the same palette again does nothing.
 * @param {Document} doc the page's document, which holds the palette's dialog
 * @param {Element} app the `.app` element, which holds the rail
 * @param {PaletteDeps} deps
 * @returns {() => void} teardown
 */
export function mountPalette(doc, app, { fetchRegions, commands, onSignedOut }) {
  const dialog = doc.querySelector('dialog[data-palette]');
  const input = dialog?.querySelector('input[data-palette-input]');
  const done = dialog?.querySelector('[data-palette-commands]');
  const results = dialog?.querySelector('[data-palette-results]');
  if (
    !(dialog instanceof HTMLDialogElement) ||
    !(input instanceof HTMLInputElement) ||
    !(done instanceof HTMLElement) ||
    !(results instanceof HTMLElement) ||
    mounted.has(dialog)
  ) {
    return () => {};
  }
  mounted.add(dialog);
  const controller = new AbortController();
  const { signal } = controller;
  const failed = results.querySelector('[data-palette-failed]');
  const failure = failed === null ? null : failed.cloneNode(true);
  failed?.remove();
  const hint = Array.from(results.childNodes, (node) => node.cloneNode(true));
  let index = 0;
  /** @type {Element | null} */
  let returnTo = null;

  /** What the page could do when the palette opened. @type {readonly import('./palette-commands.js').Command[]} */
  let onOffer = [];
  /** How many of those are listed. */
  let doable = 0;

  /** @returns {HTMLElement[]} what is listed to choose: the commands, then the hits */
  const hits = () =>
    [done, ...(results.hidden ? [] : [results])]
      .flatMap((list) => Array.from(list.querySelectorAll('[data-hit]')))
      .filter((hit) => hit instanceof HTMLElement);

  /**
   * Selects the hit at `at`: marks it, points the input at it and scrolls it into view.
   * @param {number} at
   */
  const select = (at) => {
    index = at;
    const listed = hits();
    listed.forEach((hit, position) => {
      hit.setAttribute('aria-selected', position === at ? 'true' : 'false');
    });
    const selected = listed[at];
    if (selected !== undefined && selected.id !== '') {
      input.setAttribute('aria-activedescendant', selected.id);
      selected.scrollIntoView({ block: 'nearest' });
    } else {
      input.removeAttribute('aria-activedescendant');
    }
  };

  /** Selects the first of what is listed, unless a command is selected: those stay as they are. */
  const settle = () => select(index < doable ? index : 0);

  /** Shows the hint in place of any hits. */
  const showHint = () => {
    results.replaceChildren(...hint.map((node) => node.cloneNode(true)));
    settle();
  };

  /** Lists the commands that answer what the input holds. */
  const showCommands = () => {
    const listed = matching(onOffer, input.value);
    doable = listed.length;
    done.replaceChildren(...commandRows(doc, listed, run));
    select(0);
  };

  /**
   * Shows that the search did not answer in place of any hits, with its own page to choose for what the
   * input holds; the hint when the markup has no words for it.
   */
  const showFailure = () => {
    if (!(failure instanceof HTMLElement)) {
      showHint();
      return;
    }
    results.replaceChildren(failure.cloneNode(true));
    results.querySelectorAll('[data-palette-failed]').forEach((line) => line.removeAttribute('hidden'));
    results.querySelectorAll('a[data-palette-page]').forEach((link) => {
      link.setAttribute('href', `/ui/search?q=${encodeURIComponent(input.value)}`);
    });
    settle();
  };

  const search = createPaletteSearch(fetchRegions, (offer) => {
    if (offer.kind === 'signed-out') {
      onSignedOut();
      return;
    }
    if (offer.kind === 'clear') {
      showFailure();
      return;
    }
    results.replaceChildren(...Array.from(offer.region.childNodes, (node) => doc.importNode(node, true)));
    settle();
  });

  /**
   * Lists the commands for what the input holds, and searches for it once the typing pauses; an empty
   * query shows the hint.
   */
  const schedule = () => {
    search.halt();
    showCommands();
    if (input.value.trim() === '') {
      showHint();
    } else {
      search.ask(input.value);
    }
  };

  /**
   * Opens the palette with `text` in its input.
   * @param {string} text
   */
  const show = (text) => {
    if (dialog.open) {
      return;
    }
    // A closing that is not handled yet has not given the focus back, so what it goes back to stands.
    returnTo ??= doc.activeElement;
    onOffer = commands();
    dialog.showModal();
    input.value = text;
    showHint();
    input.focus();
    schedule();
  };

  /**
   * Opens the palette with the rail's search box's text, which leaves the box: a box left holding
   * text would keep its region from following the page's changes.
   * @param {HTMLInputElement} box
   */
  const showFromRail = (box) => {
    const text = box.value;
    box.value = box.defaultValue;
    show(text);
  };

  /** The rail's search box, as the rail now is. */
  const railInput = () => {
    const box = findRegion(app, 'rail')?.querySelector(RAIL_INPUT);
    return box instanceof HTMLInputElement ? box : null;
  };

  /** Gives the focus of a closed palette back to where it was, once. */
  const giveBack = () => {
    if (dialog.open || returnTo === null) {
      return;
    }
    search.halt();
    const back = standIn(app, returnTo) ?? railInput();
    returnTo = null;
    if (back instanceof HTMLElement) {
      back.focus({ preventScroll: true });
    }
  };

  /**
   * Closes the palette and does what was chosen. The focus is back by then, so what the command opens
   * gives it back there in its turn.
   * @param {import('./palette-commands.js').Command} command
   */
  const run = (command) => {
    dialog.close();
    giveBack();
    command.run();
  };

  /**
   * Chooses the part of what is listed that `part` finds, as a click on it does.
   * @param {number} at
   * @param {string} part
   * @returns {boolean} whether there is one
   */
  const choose = (at, part) => {
    const chosen = hits()[at]?.querySelector(part);
    if (!(chosen instanceof HTMLElement)) {
      return false;
    }
    chosen.click();
    return true;
  };

  /**
   * What each action of a key does; `true` when the palette acted on the key.
   * @type {{ [A in import('./palette-keys.js').PaletteAction]: (at: number) => boolean }}
   */
  const actions = {
    none: () => false,
    open: () => {
      show('');
      return true;
    },
    close: () => {
      dialog.close();
      return true;
    },
    move: (at) => {
      select(at);
      return true;
    },
    here: (at) => choose(at, '[data-hit-here], [data-hit-run]'),
    out: (at) => choose(at, '[data-hit-out], [data-hit-run]'),
  };

  doc.addEventListener('keydown', (event) => {
    if (event.defaultPrevented || isComposing(event)) {
      return;
    }
    const step = next(
      {
        open: dialog.open,
        typing: isTyped(event),
        count: doable + offered(hits().length - doable, search.isAsking()),
        index,
      },
      keyName(event),
      { meta: event.metaKey, ctrl: event.ctrlKey },
    );
    if (actions[step.action](step.index)) {
      event.preventDefault();
    }
  }, { signal });

  app.addEventListener('click', (event) => {
    const box = event.target instanceof Element ? event.target.closest(RAIL_INPUT) : null;
    if (box instanceof HTMLInputElement && box === railInput()) {
      showFromRail(box);
    }
  }, { signal });

  app.addEventListener('input', (event) => {
    const box = event.target;
    if (box instanceof HTMLInputElement && box === railInput() && box.value !== '') {
      showFromRail(box);
    }
  }, { signal });

  input.addEventListener('input', schedule, { signal });

  dialog.addEventListener('click', (event) => {
    if (event.target === dialog) {
      dialog.close();
    }
  }, { signal });

  // The close event arrives after the keys already queued behind the closing key. A palette one of
  // them opened again is left as it is, and one closed again by then has given the focus back at the
  // first of its close events.
  dialog.addEventListener('close', giveBack, { signal });

  return () => {
    controller.abort();
    search.halt();
    if (dialog.open) {
      dialog.close();
    }
    mounted.delete(dialog);
  };
}
