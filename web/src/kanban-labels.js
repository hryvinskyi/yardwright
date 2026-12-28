// @ts-check
/**
 * The labels a project keeps for its items: what each is known by, and its colour. Pure.
 */

import { count, list, oneOf, record, text } from './shape.js';

/** @typedef {'gray' | 'red' | 'orange' | 'green' | 'teal' | 'blue' | 'violet' | 'pink'} Colour */

/** @typedef {{ name: string, colour: Colour }} Label */

/** A label of the project, and how many items have it. @typedef {Label & { items: number }} ProjectLabel */

/** The colours there are. @type {readonly Colour[]} */
export const COLOURS = Object.freeze(['gray', 'red', 'orange', 'green', 'teal', 'blue', 'violet', 'pink']);

/** The colour of a label the project has no more. */
const GONE = 'gray';

/** How many labels a card shows by name. */
const SHOWN = 3;

/** @type {import('./shape.js').Parse<Label>} */
export const label = (value, path) => {
  const raw = record(value, path);
  return { name: text(raw.name, `${path}.name`), colour: oneOf(COLOURS)(raw.colour, `${path}.colour`) };
};

/** @type {import('./shape.js').Parse<ProjectLabel>} */
export const projectLabel = (value, path) => ({
  ...label(value, path),
  items: count(record(value, path).items, `${path}.items`),
});

/**
 * The labels of the project, by name.
 * @param {unknown} body
 * @returns {readonly ProjectLabel[]}
 * @throws {import('./shape.js').ContractError}
 */
export const parseLabels = (body) => list(projectLabel)(record(body, 'answer').labels, 'labels');

/**
 * Labels by their names, each in the colour the project gave it.
 * @param {readonly string[]} names
 * @param {readonly Label[]} labels the project's
 * @returns {readonly Label[]}
 */
export const coloured = (names, labels) => names.map((name) => ({
  name,
  colour: labels.find((one) => one.name === name)?.colour ?? GONE,
}));

/**
 * The labels of the project, and those that were chosen though it has them no more, by name.
 * @param {readonly Label[]} labels the project's
 * @param {readonly string[]} chosen
 * @returns {readonly Label[]}
 */
export const withChosen = (labels, chosen) => coloured([...new Set([...labels.map(({ name }) => name), ...chosen])].sort(), labels);

/** What a label is known by, as a person typed it. @param {string} typed @returns {string} */
export const labelNamed = (typed) => typed.trim().replace(/\s+/g, ' ').toLowerCase().normalize('NFC');

/**
 * What a name that is typed finds among the labels: those whose names hold it; the one that is meant, when
 * it is that name or alone; and whether none is called that, so that it can be made.
 * @param {readonly Label[]} labels
 * @param {string} name
 * @returns {{ shown: readonly Label[], meant: Label | null, isNew: boolean }}
 */
export function labelsFor(labels, name) {
  const shown = labels.filter((one) => one.name.includes(name));
  const same = shown.find((one) => one.name === name) ?? null;
  return { shown, meant: same ?? (name !== '' && shown.length === 1 ? shown[0] ?? null : null), isNew: name !== '' && same === null };
}

/**
 * The labels a card shows by name, and the names of the others.
 * @param {readonly Label[]} labels
 * @returns {{ shown: readonly Label[], others: readonly string[] }}
 */
export const onCard = (labels) => ({ shown: labels.slice(0, SHOWN), others: labels.slice(SHOWN).map(({ name }) => name) });
