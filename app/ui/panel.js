// The side panel: the dictionaries that have the word on the page, and the history. The web view keeps the history, and
// whether the panel is open, until the next start.

import { find, make } from './backend.js';
import { wordEvents } from './menu.js';

const HISTORY = 'sentences';
const IS_OPEN = 'side-open';
const MOST = 1000;

/** What the web view has kept under a name. A damaged value counts as none. */
function kept(name) {
  try {
    return JSON.parse(localStorage.getItem(name));
  } catch {
    return null;
  }
}

function keep(name, value) {
  try {
    localStorage.setItem(name, JSON.stringify(value));
  } catch {
    // There is no room for more. The list stays until the program ends.
  }
}

/**
 * The newest sentence first: `{ input, words }`. `input` is a text from the field or from mpv, and `words` are those
 * that were clicked since, in that order: `{ label, place, text, reading }`.
 */
let past = [kept(HISTORY)].flat().filter(one => typeof one?.input === 'string' && Array.isArray(one.words));
let current = {};
/** What was cleared last, until something new is looked up. */
let cleared = [];
let open = () => {};

/** Scrolls the history to what is on the page. */
function showCurrent() {
  find('history-list').querySelector('[aria-current]')?.scrollIntoView({ block: 'nearest' });
}

/** Draws the history. What is on the page stays marked. */
export function drawPast() {
  find('history-empty').hidden = past.length > 0;
  find('history-empty').textContent = cleared.length ? 'The history is cleared.' : 'Sentences and words you look up appear here.';
  find('history-clear').hidden = !past.length && !cleared.length;
  find('history-clear').textContent = cleared.length ? 'Undo' : 'Clear';
  const row = (input, word, isCurrent) => make('li', {}, make('button', {
    type: 'button',
    class: word ? 'word' : 'sentence-row',
    dir: 'auto',
    title: word ? null : input,
    'aria-current': isCurrent && 'true',
    ...wordEvents(word ? word.label : input, isNewTab => open(input, word, isNewTab)),
  }, word ? word.label : input));
  find('history-list').replaceChildren(...past.flatMap(({ input, words }) => {
    const isHere = input === current.input;
    const word = isHere && words.find(one => one.label === current.label);
    return [row(input, null, isHere && !word), ...words.map(one => row(input, one, one === word))];
  }));
  showCurrent();
}

/** Puts a sentence at the top of the list. It stands there once and keeps its words. */
export function rememberInput(input) {
  const known = past.find(one => one.input === input);
  past = [known || { input, words: [] }, ...past.filter(one => one !== known)].slice(0, MOST);
  cleared = [];
  keep(HISTORY, past);
}

/** Puts a clicked word under its sentence. */
export function rememberWord(input, word) {
  // The list can have been cleared since the sentence came.
  if (!past.some(one => one.input === input)) rememberInput(input);
  const { words } = past.find(one => one.input === input);
  if (!words.some(one => one.label === word.label)) words.push(word);
  keep(HISTORY, past);
}

/** Marks what is on the page: a word, or only its sentence. */
export function markPast(input, label) {
  current = { input, label };
  drawPast();
}

/** `open(input, word, isNewTab)` is called with what the reader clicks. `word` is missing for a sentence. */
export function openPastWith(handle) { open = handle; }

/** Lists dictionaries, each with its name and the element to which a click leads. */
export function listFound(sections) {
  find('found').hidden = !sections.length;
  find('found-list').replaceChildren(...sections.map(([element, name]) => make('li', {}, make('button', {
    type: 'button',
    dir: 'auto',
    title: name,
    onclick: () => {
      // One near the end cannot come to the top, so its name is marked.
      for (const [other] of sections) other.classList.toggle('chosen', other === element);
      element.scrollIntoView();
    },
  }, name))));
  // This list takes its height from the history.
  showCurrent();
}

function setOpen(isOpen) {
  find('side').hidden = !isOpen;
  find('side-toggle').setAttribute('aria-expanded', String(isOpen));
}
find('side-toggle').addEventListener('click', () => {
  const isOpen = find('side').hidden;
  setOpen(isOpen);
  keep(IS_OPEN, isOpen);
});
find('history-clear').addEventListener('click', () => {
  [past, cleared] = cleared.length ? [cleared, []] : [[], past];
  keep(HISTORY, past);
  drawPast();
});
setOpen(kept(IS_OPEN) === true);
drawPast();
