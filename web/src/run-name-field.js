// @ts-check
/** The field a member names a run of theirs or a session of it in, for every form that asks for the name. */

import { Field } from './kanban-form-parts.js';
import { h } from './preact.js';
import { LONGEST_NAME } from './run-marks.js';
import { tr } from './translate.js';

/** What is said of the name of a run. */
const OF_RUN = tr('Everybody in the project sees it. Without a name the run goes by its item.');

/** @param {{ name: string | null, hint?: string }} props `name` is what it is called now, and `hint` who sees that */
export const RunNameField = ({ name, hint = OF_RUN }) => h(Field, {
  id: 'kb-run-name',
  label: tr('Name'),
  hint,
  children: h('input', {
    class: 'input',
    id: 'kb-run-name',
    name: 'name',
    maxLength: LONGEST_NAME,
    autocomplete: 'off',
    defaultValue: name ?? '',
    'aria-describedby': 'kb-run-name-hint',
  }),
});
