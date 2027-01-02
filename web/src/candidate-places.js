// @ts-check
/**
 * The places where candidates are kept, as the page tells them apart. The checkouts of a machine that share the
 * folder of the records are one place; until a checkout has said which folder it has, it is a place of its own.
 */

/** @typedef {import('./kanban-control.js').Machine} Machine */

/**
 * @typedef {object} Place
 * @property {string} id
 * @property {string} host
 * @property {string} label its machine and its repository, with a number where another place reads the same
 * @property {readonly Machine[]} checkouts those that can be asked about it
 */

/**
 * The places of some checkouts, by machine and repository.
 * @param {readonly Machine[]} machines
 * @param {(listener: string) => string | null} placeOf the folder that a checkout said it has; `null` until it did
 * @returns {readonly Place[]}
 */
export function placesOf(machines, placeOf) {
  /** @type {Map<string, Machine[]>} */
  const found = new Map();
  for (const machine of machines) {
    const place = placeOf(machine.listener);
    const id = place === null ? machine.listener : `${machine.id} ${place}`;
    found.set(id, [...(found.get(id) ?? []), machine]);
  }
  const places = [...found].flatMap(([id, checkouts]) => checkouts.slice(0, 1).map(({ host, repository }) => ({ id, host, name: `${host} · ${repository}`, checkouts })));
  places.sort((one, other) => one.name.localeCompare(other.name) || one.id.localeCompare(other.id));
  return places.map(({ name, ...place }) => {
    const alike = places.filter((other) => other.name === name);
    return { ...place, label: alike.length === 1 ? name : `${name} · ${alike.findIndex(({ id }) => id === place.id) + 1}` };
  });
}
