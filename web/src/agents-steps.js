// @ts-check
/**
 * What the page of the agents knows of the steps of an agent, and where the name of one leads. Pure.
 */

import { pathOf } from './kanban-paths.js';

/** @typedef {import('./agents-crew.js').Agent} Agent */
/** @typedef {import('./agents-store.js').AgentsState} AgentsState */
/** @typedef {import('./kanban-feed.js').FeedState} FeedState */

/** What is known of the steps of an agent; nothing of one that is not the viewer's. @param {AgentsState['feeds']} feeds @param {Agent} agent */
export const feedOf = (feeds, { run }) => (run === null ? undefined : feeds.get(run.run));

/** The helpers that an agent of the viewer has at work. @param {FeedState | undefined} feed */
export const helpersOf = (feed) => feed?.helpers.filter(({ end, left }) => end === null && !left) ?? [];

/** Where the name of an agent leads: to what it did, or to its item when that is another member's to know. @param {Agent} agent */
export const wayOf = ({ item, mine, run }) => pathOf({ item, part: mine && run !== null ? { run: run.run, helper: null } : null });
