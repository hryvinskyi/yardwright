// @ts-check
/**
 * The sound that goes with an alert: two short tones the page makes itself. A browser lets a page
 * sound only after the person pressed something on it; a sound it keeps back is not played later.
 */

/** How long the browser is given to let the sound through, in milliseconds. */
const LET_THROUGH_MS = 500;

/** The tones of the sound: how high each is, in hertz, and how many seconds after the first it comes. */
const TONES = Object.freeze([{ pitch: 660, after: 0 }, { pitch: 880, after: 0.12 }]);

/** How long a tone lasts, in seconds, and how loud it gets. */
const TONE = Object.freeze({ lasts: 0.35, rises: 0.02, loud: 0.12, quiet: 0.0001 });

/** The presses after which a browser lets a page sound. */
const PRESSES = Object.freeze(['click', 'keydown']);

/**
 * @param {AudioContext} audio
 * @returns {void}
 */
function ring(audio) {
  for (const { pitch, after } of TONES) {
    const tone = audio.createOscillator();
    const volume = audio.createGain();
    const from = audio.currentTime + after;
    tone.frequency.value = pitch;
    volume.gain.setValueAtTime(TONE.quiet, from);
    volume.gain.exponentialRampToValueAtTime(TONE.loud, from + TONE.rises);
    volume.gain.exponentialRampToValueAtTime(TONE.quiet, from + TONE.lasts);
    tone.connect(volume).connect(audio.destination);
    tone.start(from);
    tone.stop(from + TONE.lasts);
  }
}

/**
 * @param {Window & typeof globalThis} win
 * @param {() => void} changed told when the browser begins to keep the sound back, and when it stops
 */
export function browserSound(win, changed) {
  /** @type {AudioContext | null} */
  let audio = null;
  let held = false;

  /** @param {boolean} value */
  const holdBack = (value) => {
    if (held !== value) {
      held = value;
      changed();
    }
  };

  /** Whether the browser lets this page sound by now. */
  const audible = async () => {
    try {
      audio ??= new win.AudioContext();
      if (audio.state !== 'running') {
        await Promise.race([audio.resume(), new Promise((resolve) => { win.setTimeout(resolve, LET_THROUGH_MS, null); })]);
      }
      return audio.state === 'running';
    } catch {
      return false;
    }
  };

  const onPress = () => {
    audible().then((heard) => {
      if (heard) {
        PRESSES.forEach((press) => win.removeEventListener(press, onPress, true));
        holdBack(false);
      }
    });
  };

  return {
    /** Whether the browser kept the last sound back and would keep the next one. */
    keptBack: () => held,

    /** Plays the sound, or waits for a press that lets the next one through. */
    async play() {
      if (await audible() && audio !== null) {
        holdBack(false);
        ring(audio);
        return;
      }
      PRESSES.forEach((press) => win.addEventListener(press, onPress, true));
      holdBack(true);
    },
  };
}
