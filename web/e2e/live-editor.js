// @ts-check
/**
 * An editor without a page: somebody's own copy of a note as the libraries of Yjs keep it, which goes on while there
 * is no connection, and the connection on which it is exchanged with the server.
 */

import { createHash } from 'node:crypto';
import { setTimeout as pause } from 'node:timers/promises';

import * as decoding from 'lib0/decoding';
import * as encoding from 'lib0/encoding';
import * as awareness from 'y-protocols/awareness';
import * as sync from 'y-protocols/sync';
import * as Y from 'yjs';

import { isRecord, post } from './api-request.js';

const PROTOCOL = 'yw.live.1';

/** What a message about a text begins with. */
const SYNC = 0;
const PRESENCE = 1;

/** How long a case waits for what has to come, in milliseconds. */
const SOON_MS = 20_000;

/** Marks what came from the server among the changes of the text. */
const FROM_SERVER = Symbol('from the server');

/**
 * What the server said last of a text that it has whole.
 * @typedef {{ known: Uint8Array, text: string, version: number | null }} Confirmed
 */

/**
 * How the server had the text go on: `opened`, `fresh`, or `rejoin` with what the text was made from.
 * @typedef {{ kind: 'opened' | 'fresh' } | { kind: 'rejoin', base: string, version: number | null, isStored: boolean }} GoesOn
 */

/** @param {string} text */
const digest = (text) => createHash('sha256').update(text).digest('hex');

/**
 * @param {Record<string, unknown>} told
 * @param {string} field
 * @returns {number}
 */
function numberIn(told, field) {
  const value = told[field];
  if (typeof value !== 'number') {
    throw new Error(`${String(told.kind)} names no ${field}`);
  }
  return value;
}

/** A note that somebody has in their editor. */
export class LiveEditor {
  /** @type {WebSocket | null} */
  #socket = null;
  #channel = 0;
  /** Whether what is written here goes out at once. */
  #isOpen = false;
  #sent = 0;
  /** Whether something of the person's own is without an answer. */
  #hasUnanswered = false;
  /** @type {number | null} */
  #lineage = null;
  #serverWriter = 0;
  /** @type {number[]} */
  #versions = [];
  /** @type {Confirmed | null} */
  #confirmed = null;
  /** @type {GoesOn | null} */
  #goesOn = null;
  /** The text that is on the server, and how many messages of it are still to come. */
  #following = { doc: new Y.Doc(), left: 0, isThere: () => {} };

  /**
   * @param {string} token the person's
   * @param {number} document
   */
  constructor(token, document) {
    this.token = token;
    this.document = document;
    /** @type {string | null} why the document or the connection was closed */
    this.closed = null;
    /** @type {{ writer: number, handle: string }[]} */
    this.people = [];
    this.path = '';
    this.#begin(new Y.Doc());
  }

  /** @param {Y.Doc} doc */
  #begin(doc) {
    /** The person's copy. */
    this.doc = doc;
    this.text = doc.getText('text');
    this.undo = new Y.UndoManager(this.text, { captureTimeout: 0 });
    this.presence = new awareness.Awareness(doc);
    doc.on('update', (/** @type {Uint8Array} */ update, /** @type {unknown} */ origin) => {
      if (origin !== FROM_SERVER) {
        this.#hasUnanswered = true;
        if (this.#isOpen) {
          this.#send((encoder) => sync.writeUpdate(encoder, update));
          this.#sent += 1;
        }
      }
    });
    this.presence.on('update', (/** @type {unknown} */ _changes, /** @type {unknown} */ origin) => {
      if (origin !== FROM_SERVER && this.#isOpen) {
        this.#sendPresence();
      }
    });
  }

  says() {
    return this.text?.toString() ?? '';
  }

  /** Whether everything of this person is stored. */
  get isStored() {
    return !this.#hasUnanswered;
  }

  /**
   * Opens the document on a new connection.
   * @param {string} baseUrl
   * @param {number} [away] for how many seconds the editor says it was away
   * @returns {Promise<GoesOn>}
   */
  async connect(baseUrl, away = 0) {
    const issued = await post(baseUrl, this.token, '/v1/live/ticket', {});
    const ticket = isRecord(issued) ? issued.ticket : undefined;
    const socket = new WebSocket(`${baseUrl.replace('http', 'ws')}/v1/live`, [PROTOCOL, `yw.ticket.${String(ticket)}`]);
    socket.binaryType = 'arraybuffer';
    this.#socket = socket;
    this.#channel = 1;
    this.#goesOn = null;
    this.closed = null;
    socket.addEventListener('message', ({ data }) => {
      if (this.#socket !== socket) {
        return;
      }
      if (typeof data === 'string') {
        this.#told(JSON.parse(data), away);
      } else {
        this.#heard(new Uint8Array(data));
      }
    });
    socket.addEventListener('close', () => {
      if (this.#socket === socket) {
        this.#lose();
        this.closed ??= 'connection_lost';
      }
    });
    await this.until(() => this.#goesOn !== null && (this.#isOpen || this.#goesOn.kind === 'rejoin'), 'the document opens');
    return /** @type {GoesOn} */ (/** @type {unknown} */ (this.#goesOn));
  }

  /** Ends the connection, as a network that is gone does: nobody is told anything. */
  disconnect() {
    const socket = this.#socket;
    this.#lose();
    socket?.close();
  }

  #lose() {
    this.#socket = null;
    this.#isOpen = false;
  }

  /**
   * Hands the text in as a whole and takes the one that is on the server in its place.
   * @param {string} baseUrl
   * @param {{ base: string, version: number | null }} made what the server says the text was made from
   * @param {string} key
   * @returns {Promise<unknown>} the answer
   */
  async rejoin(baseUrl, { base, version }, key) {
    const from = base === 'confirmed' ? { base: this.#confirmed?.text } : base === 'version' ? { from: version } : {};
    const payload = { id: this.document, key, text: this.says(), ...from };
    const answer = await fetch(`${baseUrl}/v1/knowledge/document/rejoin`, {
      method: 'POST',
      headers: { authorization: `Bearer ${this.token}`, 'content-type': 'application/json' },
      body: JSON.stringify(payload),
    });
    if (!answer.ok) {
      throw new Error(`the text was not taken: ${answer.status} ${await answer.text()}`);
    }
    return answer.json();
  }

  /** Forgets the copy, and everything that was said of it. */
  forget() {
    this.disconnect();
    this.#lineage = null;
    this.#confirmed = null;
    this.#versions = [];
    this.#hasUnanswered = false;
    this.#begin(new Y.Doc());
  }

  /**
   * Waits until something holds.
   * @param {() => boolean} holds
   * @param {string} what
   */
  async until(holds, what) {
    const deadline = Date.now() + SOON_MS;
    while (!holds()) {
      if (this.closed !== null) {
        throw new Error(`${what}: closed, ${this.closed}`);
      }
      if (Date.now() > deadline) {
        throw new Error(`${what}: it took too long`);
      }
      await pause(10);
    }
  }

  /** Waits until everything of this person is stored. */
  stored() {
    return this.until(() => this.#isOpen && this.isStored, 'what was written is stored');
  }

  /** @param {number} away */
  #open(away) {
    const held = this.#lineage === null || this.#confirmed === null
      ? {}
      : {
          held: {
            lineage: this.#lineage,
            writer: this.#serverWriter,
            known: Buffer.from(this.#confirmed.known).toString('base64'),
            confirmed: { sha256: digest(this.#confirmed.text), version: this.#confirmed.version },
            versions: this.#versions.slice(-16),
            unsent: this.#hasUnanswered,
            away,
          },
        };
    this.#socket?.send(
      JSON.stringify({ kind: 'open', channel: this.#channel, document: this.document, writer: this.doc?.clientID, ...held }),
    );
  }

  /**
   * @param {Record<string, unknown>} told
   * @param {number} away
   */
  #told(told, away) {
    switch (told.kind) {
      case 'welcome':
        this.#open(away);
        break;
      case 'fresh':
      case 'opened':
        if (told.kind === 'fresh') {
          const doc = new Y.Doc();
          // The document is open under this number.
          doc.clientID = this.doc?.clientID ?? doc.clientID;
          this.#begin(doc);
        }
        this.#lineage = numberIn(told, 'lineage');
        this.#serverWriter = numberIn(told, 'writer');
        this.#versions.push(numberIn(told, 'version'));
        this.path = String(told.path);
        this.#sent = 0;
        this.#goesOn = { kind: told.kind };
        break;
      case 'rejoin': {
        const version = typeof told.version === 'number' ? told.version : null;
        const goesOn = /** @type {const} */ ({ kind: 'rejoin', base: String(told.base), version });
        const doc = new Y.Doc();
        const isThere = () => {
          this.#goesOn = { ...goesOn, isStored: this.#isAllIn(doc) };
        };
        this.#following = { doc, left: numberIn(told, 'follow'), isThere };
        if (this.#following.left === 0) {
          this.#goesOn = { ...goesOn, isStored: false };
        }
        break;
      }
      case 'kept':
        if (numberIn(told, 'count') === this.#sent) {
          this.#hasUnanswered = false;
          this.#confirm();
        }
        break;
      case 'version': {
        const version = numberIn(told, 'version');
        this.#versions.push(version);
        this.#serverWriter = numberIn(told, 'writer');
        if (this.#confirmed !== null && told.sha256 === digest(this.#confirmed.text)) {
          this.#confirmed.version = version;
        }
        break;
      }
      case 'moved':
        this.path = String(told.path);
        break;
      case 'people':
        this.people = Array.isArray(told.people) ? told.people : [];
        break;
      case 'closed':
        this.#isOpen = false;
        this.closed = String(told.code);
        break;
    }
  }

  /** Remembers the text as one that the server has whole. */
  #confirm() {
    if (this.doc !== undefined && !this.#hasUnanswered) {
      this.#confirmed = { known: Y.encodeStateVector(this.doc), text: this.says(), version: null };
    }
  }

  /**
   * Whether everything of this copy is in that one.
   * @param {Y.Doc} other
   */
  #isAllIn(other) {
    let brought = false;
    other.once('update', () => {
      brought = true;
    });
    if (this.doc !== undefined) {
      Y.applyUpdate(other, Y.encodeStateAsUpdate(this.doc));
    }
    return !brought;
  }

  /** @param {Uint8Array} bytes */
  #heard(bytes) {
    const decoder = decoding.createDecoder(bytes);
    decoding.readVarUint(decoder);
    const about = decoding.readVarUint(decoder);
    if (this.#following.left > 0) {
      decoding.readVarUint(decoder);
      Y.applyUpdate(this.#following.doc, decoding.readVarUint8Array(decoder));
      this.#following.left -= 1;
      if (this.#following.left === 0) {
        this.#following.isThere();
      }
      return;
    }
    if (this.doc === undefined || this.presence === undefined) {
      return;
    }
    if (about === PRESENCE) {
      awareness.applyAwarenessUpdate(this.presence, decoding.readVarUint8Array(decoder), FROM_SERVER);
      return;
    }
    const answer = encoding.createEncoder();
    this.#head(answer, SYNC);
    const kind = sync.readSyncMessage(decoder, answer, this.doc, FROM_SERVER);
    if (kind === sync.messageYjsSyncStep1) {
      this.#socket?.send(encoding.toUint8Array(answer));
      this.#sent += 1;
      this.#hasUnanswered = true;
      this.#isOpen = true;
      this.#sendPresence();
    } else {
      this.#confirm();
    }
  }

  /**
   * @param {encoding.Encoder} encoder
   * @param {number} about
   */
  #head(encoder, about) {
    encoding.writeVarUint(encoder, this.#channel);
    encoding.writeVarUint(encoder, about);
  }

  /** @param {(encoder: encoding.Encoder) => void} write */
  #send(write) {
    const encoder = encoding.createEncoder();
    this.#head(encoder, SYNC);
    write(encoder);
    this.#socket?.send(encoding.toUint8Array(encoder));
  }

  #sendPresence() {
    if (this.presence === undefined || this.presence.getLocalState() === null) {
      return;
    }
    const encoder = encoding.createEncoder();
    this.#head(encoder, PRESENCE);
    encoding.writeVarUint8Array(encoder, awareness.encodeAwarenessUpdate(this.presence, [this.presence.clientID]));
    this.#socket?.send(encoding.toUint8Array(encoder));
  }
}
