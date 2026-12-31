// @ts-check
/**
 * The office on the page: a canvas it is drawn on, with the names of the rooms and of those in it over
 * the picture. It lives as long as its element, so a new state of the work is a walk to another room
 * and never a new picture. It draws only while it moves and somebody can see it. All of it is a second
 * way to say what the list beside it says, so a screen reader skips it.
 */

import { drawOffice } from './office-drawing.js';
import { paintsOf } from './office-pixels.js';
import { TILE, planFor } from './office-plan.js';
import { openOffice } from './office-walk.js';
import { pageColours } from './page-colours.js';
import { tr } from './translate.js';

/** @typedef {import('./office-plan.js').Room} Room */

/**
 * Somebody in the office: how they are drawn, and what their name says and opens.
 * @typedef {import('./office-drawing.js').Drawn & { name: string, title: string, href: string, calls: boolean }} Shown
 */

/**
 * What the office shows.
 * @typedef {object} Show
 * @property {readonly Shown[]} crew
 * @property {readonly { room: Room, name: string, count: number }[]} rooms what each is called, and how
 *   many agents belong in it
 * @property {readonly number[]} board
 * @property {number} viewer the colour of the person who looks at the page
 * @property {boolean} moves whether anything moves
 */

/**
 * @typedef {object} StageDeps
 * @property {Window & typeof globalThis} window
 * @property {(key: string | null) => void} onPoint told whose figure the pointer is on
 */

/** The shortest time between two pictures, in milliseconds: the office is no faster than a cartoon. */
const FRAME_MS = 30;

/** The longest time one picture stands for, so that nobody jumps after a pause. */
const LONGEST_MS = 60;

/** @typedef {ReturnType<typeof openStage>} Stage */

/**
 * Opens the office in an element.
 * @param {HTMLElement} root
 * @param {StageDeps} deps
 */
export function openStage(root, { window, onPoint }) {
  const { document } = window;
  /** @param {string} name @param {string} [tag] */
  const layer = (name, tag = 'div') => {
    const made = document.createElement(tag);
    made.className = name;
    root.append(made);
    return made;
  };
  const canvas = document.createElement('canvas');
  root.append(canvas);
  const signs = layer('office__rooms');
  const names = layer('office__names');
  const paper = document.createElement('canvas');

  /** @type {Show} */
  let shown = { crew: [], rooms: [], board: [], viewer: 1, moves: false };
  /** @type {import('./office-walk.js').Office<Shown>} */
  let office = openOffice(planFor(root.clientWidth));
  /** @type {Map<string, HTMLAnchorElement>} */
  const labels = new Map();
  /** @type {string | null} */
  let pointed = null;
  let seen = true;
  let frame = 0;
  let last = 0;
  let clock = 0;

  const readPaints = () => paintsOf(pageColours(canvas));
  let paints = readPaints();

  /** @param {HTMLElement} element @param {number} x @param {number} y in the office's pixels */
  const put = (element, x, y) => {
    const { width, height } = office.plan;
    element.style.left = `${(x / width) * 100}%`;
    element.style.top = `${(y / height) * 100}%`;
  };

  /** The name of one of them, with what it says and opens. @param {Shown} one @returns {HTMLAnchorElement} */
  const labelOf = ({ key, name, title, href, calls, reviews }) => {
    const label = labels.get(key) ?? newLabel(key);
    if (label.textContent !== name) {
      label.firstElementChild?.replaceChildren(name);
    }
    if (label.title !== title) {
      label.title = title;
    }
    if (label.getAttribute('href') !== href) {
      label.setAttribute('href', href);
    }
    label.classList.toggle('is-waiting', calls);
    label.classList.toggle('is-reader', reviews !== null);
    return label;
  };

  /** @param {string} key @returns {HTMLAnchorElement} */
  const newLabel = (key) => {
    const label = document.createElement('a');
    label.className = 'office__name';
    label.tabIndex = -1;
    label.draggable = false;
    label.dataset.key = key;
    label.append(document.createElement('span'));
    labels.set(key, label);
    names.append(label);
    return label;
  };

  const nameRooms = () => {
    const { plan } = office;
    const you = document.createElement('i');
    you.textContent = tr('you');
    put(you, plan.viewer.x, plan.viewer.y + 1);
    signs.replaceChildren(you, ...shown.rooms.map(({ room, name, count }) => {
      const sign = document.createElement('span');
      const number = document.createElement('b');
      const here = office.figures().filter(({ guest, leaves }) => !leaves && guest.reviews === null && guest.place === room).length;
      number.textContent = here < count ? tr('{here} of {count}', { here, count }) : String(count);
      sign.append(name, number);
      put(sign, plan.rooms[room].x * TILE + 1, plan.rooms[room].y * TILE - 9);
      return sign;
    }));
  };

  /** Puts the names under those they are of. @param {number} scale how large a pixel of the office is on the page */
  const nameFigures = (scale) => {
    const figures = office.figures();
    const here = new Set(figures.map(({ guest: { key } }) => key));
    for (const [key, label] of labels) {
      if (!here.has(key)) {
        label.remove();
        labels.delete(key);
      }
    }
    for (const { guest, x, y, way, spot } of figures) {
      const label = labelOf(guest);
      const there = way.length === 0;
      label.style.transform = `translate(${(x * scale).toFixed(1)}px, ${(y * scale).toFixed(1)}px) translate(-50%, -100%)`;
      label.classList.toggle('is-close', there && spot.close);
      label.classList.toggle('is-above', there && spot.over);
      label.classList.toggle('is-walking', !there);
      label.classList.toggle('is-pointed', guest.key === pointed);
    }
  };

  const draw = () => {
    const { plan } = office;
    const wide = canvas.clientWidth;
    const [onPaper, onPage] = [paper.getContext('2d'), canvas.getContext('2d')];
    if (wide === 0 || onPaper === null || onPage === null) {
      return;
    }
    if (paper.width !== plan.width || paper.height !== plan.height) {
      [paper.width, paper.height] = [plan.width, plan.height];
    }
    drawOffice({ canvas: onPaper, plan, figures: office.figures(), scene: { board: shown.board, viewer: shown.viewer, pointed }, paints, at: clock });
    const times = Math.max(1, Math.ceil((wide * window.devicePixelRatio) / plan.width));
    if (canvas.width !== plan.width * times || canvas.height !== plan.height * times) {
      [canvas.width, canvas.height] = [plan.width * times, plan.height * times];
    }
    onPage.imageSmoothingEnabled = false;
    onPage.drawImage(paper, 0, 0, canvas.width, canvas.height);
    const scale = wide / plan.width;
    root.style.setProperty('--px', `${scale}px`);
    nameFigures(scale);
  };

  /** @param {number} now */
  const tick = (now) => {
    frame = 0;
    const passed = Math.min(LONGEST_MS, now - last);
    if (passed >= FRAME_MS) {
      last = now;
      clock += passed;
      office.move(passed);
      draw();
    }
    wake();
  };

  const wake = () => {
    if (frame === 0 && shown.moves && seen) {
      frame = window.requestAnimationFrame(tick);
    }
  };

  const halt = () => {
    window.cancelAnimationFrame(frame);
    frame = 0;
  };

  /** Lays the office out for the width of its element; another plan has everybody at their places. */
  const fit = () => {
    const plan = planFor(root.clientWidth);
    root.style.aspectRatio = `${plan.columns} / ${plan.rows}`;
    if (root.clientWidth > 0 && plan !== office.plan) {
      office = openOffice(plan);
      office.take(shown.crew);
      nameRooms();
    }
    draw();
  };

  const life = new AbortController();
  names.addEventListener('pointerover', ({ target }) => {
    onPoint(target instanceof window.Element ? target.closest('a')?.dataset.key ?? null : null);
  }, { signal: life.signal });
  names.addEventListener('pointerout', () => onPoint(null), { signal: life.signal });

  const sizes = new window.ResizeObserver(fit);
  const sights = new window.IntersectionObserver((entries) => {
    seen = entries.at(-1)?.isIntersecting ?? seen;
    if (seen) {
      wake();
    } else {
      halt();
    }
  });
  sizes.observe(root);
  sights.observe(root);
  fit();

  return {
    /** Shows who is in the office now. @param {Show} next */
    show(next) {
      shown = next;
      office.take(next.crew);
      if (!next.moves) {
        halt();
        office.settle();
      }
      nameRooms();
      draw();
      wake();
    },

    /** Marks one of them, from the list. @param {string | null} key */
    point(key) {
      pointed = key;
      if (!shown.moves) {
        draw();
      }
    },

    /** Takes the colours of the page again, once they changed. */
    repaint() {
      paints = readPaints();
      draw();
    },

    close() {
      halt();
      life.abort();
      sizes.disconnect();
      sights.disconnect();
      root.replaceChildren();
    },
  };
}
