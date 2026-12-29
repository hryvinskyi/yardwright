// @ts-check
/**
 * The texts of a page the server draws, formatted where they stand. The server prints such a text as it
 * was typed, with its references as links, in an element that asks for its marks to be drawn, so the page
 * reads without scripts too. The text is not trusted: its nodes are made one by one, never from HTML.
 */

import { formatted } from './formatted.js';
import { drawn, linkClass } from './formatted-view.js';
import { withAddresses } from './web-addresses.js';

/** @typedef {import('./kanban-references.js').LinkedText} LinkedText */

/** The attribute of an element whose text is still as it was typed. */
const ASKS = 'data-formatted';

/** @param {Node} node @returns {node is Element} */
const isLink = (node) => node.nodeName === 'A' && /** @type {Element} */ (node).matches('a.lnk[href]');

/**
 * The text an element holds, by its pieces; `null` when it holds more than words and links. A web address is
 * a link also where the server printed the text without links, so that no mark takes signs out of it.
 * @param {Element} box
 * @returns {LinkedText | null}
 */
function piecesIn(box) {
  /** @type {LinkedText[number][]} */
  const pieces = [];
  for (const node of Array.from(box.childNodes)) {
    const text = node.textContent ?? '';
    if (isLink(node)) {
      pieces.push({ text, link: { href: node.getAttribute('href') ?? '', outside: node.getAttribute('target') === '_blank' } });
    } else if (node.nodeName === '#text') {
      pieces.push(...withAddresses(text));
    } else {
      return null;
    }
  }
  return pieces;
}

/**
 * How the nodes of a text are made in a document.
 * @param {Document} doc
 * @param {LinkedText} pieces the text as the server linked it
 * @returns {import('./formatted-view.js').Drawing<Element>}
 */
function drawingIn(doc, pieces) {
  /** @type {import('./formatted-view.js').Drawing<Element>['node']} */
  const node = (tag, attributes, children) => {
    const element = doc.createElement(tag);
    for (const [name, value] of Object.entries(attributes)) {
      element.setAttribute(name, value);
    }
    element.append(...children);
    return element;
  };
  return {
    node,
    link: (link, children) => node('a', {
      class: linkClass(link, children, pieces),
      href: link.href,
      ...(link.outside ? { target: '_blank', rel: 'noopener noreferrer' } : {}),
    }, children),
  };
}

/** @param {Element} box */
function format(box) {
  const pieces = piecesIn(box);
  if (pieces === null) {
    return;
  }
  box.replaceChildren(...drawn(formatted(pieces).blocks, drawingIn(box.ownerDocument, pieces)));
  box.removeAttribute(ASKS);
}

/**
 * Puts the formatted text in place of the typed one in every element of `scope` that asks for it, `scope`
 * itself among them. An element asks once: read again, the signs a text shows would be taken for marks.
 * @param {Document | Element} scope
 * @returns {void}
 */
export function formatInPlace(scope) {
  const asks = `[${ASKS}]`;
  if ('matches' in scope && scope.matches(asks)) {
    format(scope);
  }
  scope.querySelectorAll(asks).forEach(format);
}
