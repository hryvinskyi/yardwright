// @ts-check
/**
 * A part of the settings with a list the server keeps, whose rows are changed there. Each is changed in
 * its own row, and several can be open at once. A form stays as it was filled until it is saved or the
 * person cancels, also when what it changes is gone by then.
 */

import { filledWith } from './kanban-filled.js';
import { Lock, Refusal, entriesOf } from './kanban-form-sending.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { Part } from './settings-part.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */

/**
 * Where what is kept is read and changed.
 * @template T what is kept
 * @template F what a form says of one
 * @typedef {object} Desk
 * @property {() => import('./kept-desk.js').Known<T>} state
 * @property {() => Promise<void>} read
 * @property {(one: F, insteadOf: T | null) => Promise<string>} save why it was not saved; empty when it was. `insteadOf` is
 *   what it takes the place of, as it was when its form was opened
 * @property {(name: string) => Promise<string>} forget why it was not deleted; empty when it was
 */

/**
 * What a list holds: how its part is worded, how one is shown and what its form asks for.
 * @template T
 * @template F
 * @typedef {object} Kind
 * @property {string} id what the ids of its elements begin with
 * @property {{ id: string, title: string, says: string }} part
 * @property {Readonly<Record<'reading' | 'failed' | 'none' | 'add' | 'adding', string>>} words
 * @property {boolean} [short] whether what a row says fits on one line with its buttons
 * @property {(one: T) => Children} shown what a row says
 * @property {(one: T) => Children} asks the question before one is deleted
 * @property {string} first the field a change begins in; a new one begins with its name
 * @property {(props: { id: string, one: T | null }) => Children} fields those of its form
 * @property {(filled: import('./kanban-filled.js').Filled) => F} filled what the form says
 * @property {(name: string) => string} named the name it is kept by
 */

/** Whether nothing of the page has the focus. */
const isFocusLost = () => (document.activeElement ?? document.body) === document.body;

/**
 * A change on its way, and why the last one was not made. What had the focus is locked meanwhile and
 * loses it: it comes back with an answer that leaves the form open.
 * @param {() => void} onMade
 */
function useMaking(onMade) {
  const [busy, setBusy] = useState(false);
  const [why, setWhy] = useState('');
  const from = useRef(/** @type {Element | null} */ (null));
  useLayoutEffect(() => {
    if (!busy && from.current instanceof HTMLElement && isFocusLost()) {
      from.current.focus();
    }
  }, [busy]);
  /** @param {() => Promise<string>} change */
  const make = async (change) => {
    from.current = document.activeElement;
    setBusy(true);
    setWhy('');
    const refused = await change();
    setBusy(false);
    setWhy(refused);
    if (refused === '') {
      onMade();
    }
  };
  return { busy, why, make };
}

/** What is said when the page itself went wrong. @param {unknown} error */
const broken = (error) => console.error('yw: the settings could not be changed', error);

/**
 * The part of the settings with a list of one kind.
 * @template {{ name: string }} T
 * @template {{ name: string }} F
 * @param {Kind<T, F>} kind
 * @returns {(props: { desk: Desk<T, F> }) => Children}
 */
export function keptPart(kind) {
  /** The button that adds one. */
  const addId = `${kind.id}-add`;
  /** What the ids in the form of a new one begin with. */
  const newId = `${kind.id}-new`;
  /** Where a person goes on when what they were at is gone: to adding one, or to the one they add already. */
  const goesOn = Object.freeze([addId, `${newId}-name`]);
  /** An id for what belongs to one: a name may hold a space, and an id may not. @param {string} part @param {string} name */
  const idOf = (part, name) => `${kind.id}-${part}-${encodeURIComponent(name)}`;

  /**
   * The form of one.
   * @param {{ desk: Desk<T, F>, one: T | null, onSaved: (name: string) => void, onCancel: () => void }} props
   *   `one` is what is changed; none for a new one
   */
  function KeptForm({ desk, one, onSaved, onCancel }) {
    const form = useRef(/** @type {HTMLFormElement | null} */ (null));
    const named = useRef('');
    const { busy, why, make } = useMaking(() => onSaved(named.current));

    useLayoutEffect(() => {
      const first = form.current?.elements.namedItem(one === null ? 'name' : kind.first);
      if (first instanceof HTMLElement) {
        first.focus();
      }
    }, []);

    /** @param {SubmitEvent} event */
    const onSubmit = (event) => {
      event.preventDefault();
      if (busy || form.current === null) {
        return;
      }
      const filled = kind.filled(filledWith(entriesOf(form.current)));
      named.current = kind.named(filled.name);
      make(() => desk.save(filled, one)).catch(broken);
    };

    return h(
      'form',
      { class: 'settings__form', ref: form, onSubmit, 'aria-label': one === null ? kind.words.adding : `Change ${one.name}` },
      h(Lock, { busy, children: kind.fields({ id: one === null ? newId : idOf('of', one.name), one }) }),
      h(Refusal, { why }),
      h(
        'div',
        { class: 'acts' },
        h('button', { type: 'submit', class: 'btn btn--pri', disabled: busy }, 'Save'),
        h('button', { type: 'button', class: 'btn', disabled: busy, onClick: onCancel }, 'Cancel'),
      ),
    );
  }

  /**
   * The question before one is deleted.
   * @param {{ desk: Desk<T, F>, one: T, onDeleted: () => void, onCancel: () => void }} props
   */
  function DeleteKept({ desk, one, onDeleted, onCancel }) {
    const cancel = useRef(/** @type {HTMLButtonElement | null} */ (null));
    const { busy, why, make } = useMaking(onDeleted);
    useLayoutEffect(() => cancel.current?.focus(), []);
    return h(
      'div',
      { class: 'settings__form', role: 'group', 'aria-label': `Delete ${one.name}?` },
      h('p', {}, kind.asks(one)),
      h(Refusal, { why }),
      h(
        'div',
        { class: 'acts' },
        h('button', { type: 'button', class: 'btn btn--bad', disabled: busy, onClick: () => { make(() => desk.forget(one.name)).catch(broken); } }, 'Delete'),
        h('button', { type: 'button', class: 'btn', ref: cancel, disabled: busy, onClick: onCancel }, 'Cancel'),
      ),
    );
  }

  /**
   * What a row is open for, with what it holds as it was when it was opened.
   * @typedef {{ act: 'change' | 'delete', one: T }} Open
   */

  /** @param {{ one: T, open: (act: Open['act']) => void }} props */
  const Row = ({ one, open }) => [
    kind.shown(one),
    h(
      'div',
      { class: 'acts' },
      h('button', { type: 'button', class: 'btn btn--small', id: idOf('change', one.name), 'aria-label': `Change ${one.name}`, onClick: () => open('change') }, 'Change'),
      h('button', { type: 'button', class: 'btn btn--small', id: idOf('delete', one.name), 'aria-label': `Delete ${one.name}`, onClick: () => open('delete') }, 'Delete'),
    ),
  ];

  /** @type {Readonly<Record<import('./kept-desk.js').Known<T>['status'], string | null>>} */
  const read = Object.freeze({ reading: kind.words.reading, failed: kind.words.failed, shown: null });

  return function KeptPart({ desk }) {
    const { status, kept } = desk.state();
    const [adding, setAdding] = useState(false);
    const [opened, setOpened] = useState(/** @type {readonly Open[]} */ ([]));
    const next = useRef(/** @type {readonly string[]} */ ([]));
    const looksAgain = useRef(false);
    const now = (/** @type {T} */ { name }) => kept.find((one) => one.name === name);

    // A question about what is gone is gone with it, and is none about what is saved later by its name.
    useLayoutEffect(() => {
      const stands = opened.filter(({ act, one }) => act === 'change' || now(one) !== undefined);
      if (stands.length !== opened.length) {
        next.current = goesOn;
        setOpened(stands);
      }
    });
    // What had the focus is gone with its form, or with the button that had the list read again: the focus
    // goes on to what the person can do next, unless they took it elsewhere.
    useLayoutEffect(() => {
      const [to] = (looksAgain.current && status === 'shown' ? goesOn : next.current).flatMap((id) => document.getElementById(id) ?? []);
      if (to !== undefined && isFocusLost()) {
        to.focus();
      }
      next.current = [];
    });
    const lookAgain = () => {
      looksAgain.current = true;
      desk.read().catch(broken).finally(() => {
        looksAgain.current = false;
      });
    };

    /** @param {string} name @param {string} [button] what takes the focus */
    const close = (name, button = addId) => {
      next.current = [button, ...goesOn];
      setOpened((all) => all.filter(({ one }) => one.name !== name));
    };
    const closeNew = () => {
      next.current = [addId];
      setAdding(false);
    };

    const gone = opened.filter(({ act, one }) => act === 'change' && now(one) === undefined);
    const rows = [...kept, ...gone.map(({ one }) => one)].sort((one, other) => one.name.localeCompare(other.name));
    const said = read[status];

    return h(
      Part,
      kind.part,
      said === null ? null : h(
        'p',
        { role: 'status' },
        said,
        status === 'failed' ? [' ', h('button', { type: 'button', class: 'btn btn--small', key: 'again', onClick: lookAgain }, 'Look again')] : null,
      ),
      status === 'shown' && rows.length === 0 && !adding ? h('p', {}, kind.words.none) : null,
      rows.length === 0 ? null : h('ul', { class: 'settings__kept' }, rows.map((row) => {
        const open = opened.find(({ one }) => one.name === row.name);
        return h(
          'li',
          { class: `settings__one${open === undefined && kind.short === true ? ' settings__one--short' : ''}`, key: row.name },
          open === undefined
            ? h(Row, { one: row, open: (act) => setOpened((all) => [...all, { act, one: row }]) })
            : open.act === 'change'
              ? h(KeptForm, {
                desk,
                one: open.one,
                onSaved: (name) => close(row.name, idOf('change', name)),
                onCancel: () => close(row.name, idOf('change', row.name)),
              })
              : h(DeleteKept, {
                desk,
                one: row,
                onDeleted: () => close(row.name),
                onCancel: () => close(row.name, idOf('delete', row.name)),
              }),
        );
      })),
      adding
        ? h('div', { class: 'settings__one' }, h(KeptForm, { desk, one: null, onSaved: closeNew, onCancel: closeNew }))
        : h('button', { type: 'button', class: 'btn', id: addId, onClick: () => setAdding(true) }, kind.words.add),
    );
  };
}
