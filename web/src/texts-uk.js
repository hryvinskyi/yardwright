// @ts-check
/**
 * The texts of the pages in Ukrainian, by the English ones of the code.
 *
 * One word for one thing: a run is «прогін», an item «задача», a claim «взята задача», a machine «машина», a
 * checkout «робоча копія», a worktree «дерево», a branch «гілка», an area «ділянка», a slot «слот», a review
 * «рев’ю», a check «перевірка», an alert «сповіщення», a saved text «заготовка», the rail «ліва панель». A pull request
 * stays pull request, and so do the names of programs, commands and files. The person is «ви». A button says what it does:
 * «Зберегти».
 */

import { TEXTS as board } from './texts-uk-board.js';
import { TEXTS as candidates } from './texts-uk-candidates.js';
import { TEXTS as conversation } from './texts-uk-conversation.js';
import { TEXTS as entry } from './texts-uk-entry.js';
import { TEXTS as impact } from './texts-uk-impact.js';
import { TEXTS as item } from './texts-uk-item.js';
import { TEXTS as machines } from './texts-uk-machines.js';
import { TEXTS as pages } from './texts-uk-pages.js';
import { TEXTS as project } from './texts-uk-project.js';
import { TEXTS as runs } from './texts-uk-runs.js';
import { TEXTS as settings } from './texts-uk-settings.js';
import { TEXTS as start } from './texts-uk-start.js';
import { TEXTS as talk } from './texts-uk-talk.js';
import { TEXTS as work } from './texts-uk-work.js';
import { TEXTS as writing } from './texts-uk-writing.js';

export const TEXTS = Object.freeze({
  ...board, ...candidates, ...conversation, ...entry, ...impact, ...item, ...machines, ...pages, ...project, ...runs, ...settings, ...start,
  ...talk, ...work, ...writing,
});
