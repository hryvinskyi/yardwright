// @ts-check
/** The switch of the alerts of the board, above its cards. */

import { h } from './preact.js';

/**
 * Whether the browser calls the person when a run of theirs stops or is ready, and with a sound.
 * @param {{ kanban: import('./kanban-store.js').Kanban, alerts: import('./kanban-on-page.js').PagePorts['alerts'] }} props
 */
export function AlertSwitch({ kanban, alerts }) {
  const { alerts: stand, sound, note } = alerts.state();
  if (stand === 'unavailable') {
    return null;
  }
  const failed = (/** @type {unknown} */ error) => console.error('yw: the alerts could not be changed', error);
  return h(
    'div',
    { class: 'seg seg--alerts', role: 'group', 'aria-label': 'Browser alerts' },
    h('button', {
      type: 'button',
      'aria-pressed': stand === 'on',
      title: 'Call me in my browser when a run of mine stops or is ready, or an agent asks me something',
      onClick: () => {
        if (stand === 'refused') {
          kanban.say(note);
        } else {
          alerts.toggle().catch(failed);
        }
      },
    }, 'Alerts'),
    stand === 'on'
      ? h('button', { type: 'button', 'aria-pressed': sound, title: 'Call me with a sound too', onClick: () => alerts.toggleSound().catch(failed) }, 'Sound')
      : null,
  );
}
