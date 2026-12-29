// @ts-check
/**
 * The files the person's machines name, for the fields they are offered in. What asks the machines for them
 * is loaded once somebody calls a file.
 */

import { PAGE_TIMER } from './page-timer.js';
import { doorOf } from './screen-config.js';

/**
 * The files the person's machines name. What asks for them is loaded once somebody calls one.
 * @param {HTMLElement} app
 * @param {{ clock: { now: () => Date }, onChange: () => void, onSignedOut: () => void }} deps
 * @returns {import('./text-offer.js').FilesDesk}
 */
export function namedFiles(app, { clock, onChange, onSignedOut }) {
  /** @type {import('./machine-files.js').MachineFiles | null} */
  let desk = null;
  let isLoading = false;
  const load = async () => {
    isLoading = true;
    try {
      const [{ machineFiles }, { kanbanGateway }] = await Promise.all([import('./machine-files.js'), import('./kanban-gateway.js')]);
      const { control, send, files } = kanbanGateway(doorOf(app.dataset));
      desk = machineFiles({
        control,
        send,
        files,
        timer: PAGE_TIMER,
        now: () => clock.now().getTime(),
        hidden: () => app.ownerDocument.hidden,
        onChange,
        onSignedOut,
      });
      onChange();
    } catch (error) {
      console.error('yw: the files of the machines could not be looked up', error);
    } finally {
      isLoading = false;
    }
  };
  return {
    seek(whose, typed, isNew) {
      if (desk !== null) {
        desk.seek(whose, typed, isNew);
      } else if (isNew && !isLoading) {
        load();
      }
    },
    offered: (whose, typed) => desk?.offered(whose, typed) ?? null,
  };
}
