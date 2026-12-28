// @ts-check
/** The field a member names a run of theirs in, for every form that asks for the name. */

import { Field } from './kanban-form-parts.js';
import { h } from './preact.js';
import { LONGEST_NAME } from './run-marks.js';

/** @param {{ name: string | null }} props `name` is what the run is called now */
export const RunNameField = ({ name }) => h(Field, {
  id: 'kb-run-name',
  label: 'Name',
  hint: 'Everybody in the project sees it. Without a name the run goes by its item.',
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
