// @ts-check
/**
 * The blocks of a formatted text as nodes: which element each of them is, and what it says to a screen
 * reader. Whoever shows the text says how a node is made and how a link is drawn, so this knows neither a
 * library of views nor the page.
 */

import { tr } from './translate.js';

/** @typedef {import('./formatted.js').Block} Block */
/** @typedef {import('./formatted.js').Span} Span */

/**
 * @template {Span['kind']} K
 * @typedef {{ [P in K]: { kind: P } & Extract<Span, { kind: P }> }[K]} SpanOf
 */

/**
 * @template {Block['kind']} K
 * @typedef {{ [P in K]: { kind: P } & Extract<Block, { kind: P }> }[K]} BlockOf
 */

/** @typedef {import('./kanban-references.js').Link} Link */

/**
 * How nodes are made. Attributes have their names in HTML.
 * @template Node
 * @typedef {object} Drawing
 * @property {(tag: string, attributes: Readonly<Record<string, string>>, children: readonly (Node | string)[]) => Node} node
 * @property {(link: Link, children: readonly (Node | string)[]) => Node} link
 */

/**
 * The class of a link. Words that a person made a link stand out, because they name no address and are no
 * reference the server `found`.
 * @param {Link} link
 * @param {readonly unknown[]} children what the link shows
 * @param {import('./kanban-references.js').LinkedText} found the text as the server linked it
 */
export function linkClass(link, children, found) {
  const isPlain = found.some((piece) => piece.link === link) || (children.length === 1 && children[0] === link.href);
  return isPlain ? 'lnk' : 'lnk lnk--named';
}

/**
 * How each kind of a part of a line is drawn.
 * @type {{ [K in Span['kind']]: <Node>(span: SpanOf<K>, drawing: Drawing<Node>) => Node | string }}
 */
const SPANS = {
  text: ({ text }) => text,
  link: ({ link, spans }, drawing) => drawing.link(link, inline(spans, drawing)),
  strong: ({ spans }, drawing) => drawing.node('strong', {}, inline(spans, drawing)),
  emphasis: ({ spans }, drawing) => drawing.node('em', {}, inline(spans, drawing)),
  struck: ({ spans }, drawing) => drawing.node('s', {}, inline(spans, drawing)),
  code: ({ spans }, drawing) => drawing.node('code', {}, inline(spans, drawing)),
};

/**
 * @template {Span['kind']} K
 * @template Node
 * @param {SpanOf<K>} span
 * @param {Drawing<Node>} drawing
 * @returns {Node | string}
 */
const spanNode = (span, drawing) => SPANS[span.kind](span, drawing);

/**
 * @template Node
 * @param {readonly Span[]} spans
 * @param {Drawing<Node>} drawing
 * @returns {readonly (Node | string)[]}
 */
const inline = (spans, drawing) => spans.map((span) => spanNode(span, drawing));

/**
 * Lines as they were typed. They can be wider than the page, so the keyboard reaches them to scroll them.
 * @template Node
 * @param {string} text
 * @param {string} name
 * @param {Drawing<Node>} drawing
 */
const asTyped = (text, name, { node }) => node('pre', { tabindex: '0', role: 'group', 'aria-label': name }, [text]);

/**
 * The box of a list item: it says whether the item is done, and nobody can press it.
 * @template Node
 * @param {boolean} checked
 * @param {Drawing<Node>} drawing
 */
const box = (checked, { node }) => node('span', { class: `fmt__box${checked ? ' is-done' : ''}`, role: 'img', 'aria-label': checked ? tr('Done') : tr('Not done') }, []);

/**
 * How each kind of block is drawn.
 * @type {{ [K in Block['kind']]: <Node>(block: BlockOf<K>, drawing: Drawing<Node>) => Node }}
 */
const BLOCKS = {
  paragraph: ({ spans }, drawing) => drawing.node('p', {}, inline(spans, drawing)),
  heading: ({ spans }, drawing) => drawing.node('h4', {}, inline(spans, drawing)),
  code: ({ text }, drawing) => asTyped(text, tr('Code'), drawing),
  table: ({ text }, drawing) => asTyped(text, tr('Table'), drawing),
  list: ({ first, items }, drawing) => drawing.node(
    first === null ? 'ul' : 'ol',
    first === null || first === 1 ? {} : { start: String(first) },
    items.map(({ checked, blocks }) => drawing.node('li', {}, [
      ...(checked === null ? [] : [box(checked, drawing)]),
      ...drawn(blocks, drawing),
    ])),
  ),
  quote: ({ blocks }, drawing) => drawing.node('blockquote', { class: 'quote' }, drawn(blocks, drawing)),
};

/**
 * @template {Block['kind']} K
 * @template Node
 * @param {BlockOf<K>} block
 * @param {Drawing<Node>} drawing
 * @returns {Node}
 */
const blockNode = (block, drawing) => BLOCKS[block.kind](block, drawing);

/**
 * The nodes of a formatted text, in their order.
 * @template Node
 * @param {readonly Block[]} blocks
 * @param {Drawing<Node>} drawing
 * @returns {readonly (Node | string)[]}
 */
export function drawn(blocks, drawing) {
  return blocks.map((block) => blockNode(block, drawing));
}
