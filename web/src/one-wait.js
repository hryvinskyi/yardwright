// @ts-check
/** One thing that waits for its time: whatever is to wait next takes its place. The timer is a parameter. */

/** @template H @param {import('./coalesce.js').Timer<H>} timer */
export function oneWait(timer) {
  /** @type {{ handle: H } | null} */
  let waiting = null;
  const drop = () => {
    if (waiting !== null) {
      timer.clear(waiting.handle);
      waiting = null;
    }
  };
  return {
    isSet: () => waiting !== null,
    drop,
    /** @param {number} ms @param {() => void} run */
    set(ms, run) {
      drop();
      waiting = {
        handle: timer.set(() => {
          waiting = null;
          run();
        }, ms),
      };
    },
  };
}
