// The sentence, the clicked word and what the dictionaries say about it.

import { ask, find, letterOf, make, sentence as asSentence, show } from './backend.js';
import { openedMore, selectedText, showEntries } from './entries.js';
import { closeMenu, wordEvents } from './menu.js';
import { drawPast, listFound, markPast, openPastWith, rememberInput, rememberWord } from './panel.js';
import { closeSuggestions, suggestFor } from './suggestions.js';
import { addTab, nameTab, showTabsWith, tabKey } from './tabs.js';

/**
 * What is on the page: `{ input, sentence, place, text, reading, root }`. `input` is what was asked for, and `text`
 * a word that is not in the sentence. With a `root` the entries are those of the root, and the word and its card stay the same.
 * What the other tabs keep is what `leave` gives.
 */
let view = {};
/** The views to which Back and Forward lead. */
let before = [];
let after = [];
/** Where the reader was on the page when it was left. It is for the time until the entries are there again. */
let lastPlace;
/** The sentences that were read since the dictionaries changed. In the others the marks under the words can be wrong. */
let upToDate = new WeakSet();
let sources = [];
let openPage;
/** Counts how often the page is drawn, so that a slow answer does not replace a newer one. */
let turn = 0;
/** Opens once more the sentence that is being opened. Without one it is `null`, and so it is as soon as the page is drawn. */
let openAgain = null;
/** Whether the word and the entries on the page are those of `view`. */
let isDrawn = false;
let isSaving = false;
/** Whether the word on the page makes a card. */
let canSave = false;
/** The word on the page, for messages that come after the reader has gone on. */
let shownWord = '';

const hasWord = ({ place, text } = view) => place != null || text != null;
const isEmpty = () => !view.sentence && view.text == null;
const target = ({ sentence, place, text, reading } = view) => text != null
  ? { text, place: null, reading: reading ?? null }
  : { text: sentence.text, place, reading: reading ?? null };

export function leaveForStart(open) { openPage = open; }

/** Says what is missing before the first lookup, or how to begin. Returns whether words can be taken apart. */
async function showStart() {
  const status = await ask('status');
  const isBeginning = !openAgain && isEmpty();
  const missing = !status.has_database
    ? ['Download the Arabic database first', 'Mujam needs it to take words apart. It is downloaded once and then works offline.']
    : !status.dictionaries
      ? ['Add your dictionaries', 'Download a free one, or choose a folder with StarDict, DSL or MDX files. Without them you only see the dictionary form, the root and a short meaning.']
      : null;
  const parts = missing || (isBeginning && ['Look up a sentence', 'Type or paste Arabic text above and press Enter. Then click a word to see its entries.']);
  find('start').hidden = !parts;
  find('start-mark').hidden = !isBeginning;
  find('start-button').hidden = !missing;
  if (parts) ['start-title', 'start-text'].forEach((id, i) => { find(id).textContent = parts[i]; });
  if (status.settings_error) show('problem', asSentence(status.settings_error));
  return status.has_database;
}
find('start-button').addEventListener('click', () => openPage('dictionaries'));

async function readSentence(text) {
  const sentence = await ask('read_sentence', { text });
  upToDate.add(sentence);
  return sentence;
}

/** Draws the page again, after the dictionaries or the colours have changed. */
export function refresh() {
  upToDate = new WeakSet();
  return drawAgain();
}

async function drawAgain() {
  const mine = turn;
  allowMoving();
  await showStart();
  if (openAgain || isEmpty()) return;
  const sentence = view.sentence && await readSentence(view.sentence.text);
  if (openAgain || mine !== turn) return;
  view.sentence = sentence;
  await draw({ place: placeNow() });
}

/** Where the reader is on the page, and which "Other meanings" are open. */
const placeNow = () => isDrawn
  ? { top: find('pages').scrollTop, height: find('entries').offsetHeight, opened: openedMore() }
  : lastPlace;

showTabsWith({
  leave: () => ({ view, before, after, text: field.value, place: placeNow(), openAgain }),
  enter({ text = '', place, openAgain: open, ...kept }) {
    closeSuggestions();
    ({ view = {}, before = [], after = [] } = kept);
    field.value = text;
    draw({ place });
    if (open) open();
    else if (isEmpty()) {
      showStart();
      field.focus();
    } else if (view.sentence && !upToDate.has(view.sentence)) drawAgain();
  },
});

function allowMoving() {
  find('back').disabled = !before.length;
  find('forward').disabled = !after.length;
}

/** Makes this the view. The one before it stays within reach of Back. */
function setView(next) {
  if (hasWord() || view.sentence) before.push(view);
  after = [];
  view = next;
}

const wordsOf = sentence => sentence.pieces.flatMap((piece, place) => piece.is_word ? [place] : []);

/** How a text looks at first. A single word is looked up at once. */
function firstView(sentence) {
  const places = wordsOf(sentence);
  // A text without an Arabic word can still be a headword, in an English dictionary of Arabic.
  return places.length
    ? { input: sentence.text, sentence, place: places.length === 1 ? places[0] : null }
    : { input: sentence.text, text: sentence.text };
}

/** Opens a text as the sentence. A single word is looked up at once. */
export async function openSentence(text) {
  if (find('look-up').hidden) openPage('look-up');
  const isWanted = beginOpening(() => openSentence(text));
  closeSuggestions();
  show('problem', '');
  // It stays there when the lookup fails, so it can be tried again.
  field.value = text;
  try {
    const sentence = await readSentence(text);
    if (!isWanted() || !sentence.text) return;
    field.value = sentence.text;
    setView(firstView(sentence));
    rememberInput(view.input);
    await draw();
    field.select();
  } catch (error) {
    await showFailure(error, isWanted);
  } finally {
    if (isWanted()) openAgain = null;
  }
}

/** Returns whether the reader still waits for this sentence. A lookup that is under way goes on until it is there. */
function beginOpening(open) {
  openAgain = open;
  return () => openAgain === open;
}

/** Says why a sentence could not be opened, unless the reader has gone on since. */
async function showFailure(error, isWanted) {
  // Without the database the page says already what to do.
  if (await showStart() && isWanted()) show('problem', asSentence(error));
}

function go(change, isNewTab, from = view) {
  const next = { ...from, text: undefined, reading: undefined, root: undefined, ...change };
  if (isNewTab) return openBehind(next, { isNew: true });
  setView(next);
  return draw({ isNew: true });
}

/**
 * Looks up a word of an entry. When it is the root or the dictionary form of the word on the page, only the
 * entries change, so that the card keeps its sentence.
 */
async function lookUp(text, isNewTab) {
  const mine = turn;
  const opening = openAgain;
  const from = view;
  const belongs = from.place != null && from.text == null
    && await ask('belongs', { target: target(from), text }).catch(() => false);
  // A new tab takes nothing away from what the reader looks at by now.
  const hasGoneOn = mine !== turn || (openAgain && openAgain !== opening);
  if (hasGoneOn && !isNewTab) return;
  await go(belongs ? { reading: from.reading, root: text } : { place: null, text }, isNewTab, from);
}

/** Opens a view in a tab behind the page. Its name is there at once, and becomes the dictionary form when that is known. */
async function openBehind(next, { isNew = false } = {}) {
  const tab = addTab(nameAsWritten(next), { view: next, text: next.input });
  if (!hasWord(next)) return;
  try {
    const found = await findWord(next);
    const name = nameOf(found.word, next);
    // The reader can have gone on in it by now.
    if (tab.kept?.view === next) nameTab(name, tab);
    if (isNew && remember(next, found, name)) drawPast();
  } catch {
    // The tab says what is wrong when the reader looks at it.
  }
}

/** Goes to the last view of one list and puts the present one on the other. */
function move(from, to) {
  if (find('look-up').hidden) {
    openPage('look-up');
    return;
  }
  if (!from.length) return;
  to.push(view);
  view = from.pop();
  field.value = view.input;
  draw();
}
const back = () => move(before, after);
const forward = () => move(after, before);

/** A sentence of the history, and the word that was clicked in it. */
async function pastView(input, word) {
  const first = firstView(await readSentence(input));
  return word
    ? { input: first.input, sentence: first.sentence, place: word.place, text: word.text, reading: word.reading }
    : first;
}

async function openPast(input, word) {
  const isWanted = beginOpening(() => openPast(input, word));
  try {
    const next = await pastView(input, word);
    if (!isWanted()) return;
    setView(next);
    field.value = input;
    await draw();
  } catch (error) {
    await showFailure(error, isWanted);
  } finally {
    if (isWanted()) openAgain = null;
  }
}

async function openPastBehind(input, word) {
  const mine = turn;
  try {
    openBehind(await pastView(input, word));
  } catch (error) {
    await showFailure(error, () => mine === turn);
  }
}
openPastWith((input, word, isNewTab) => {
  if (find('look-up').hidden) openPage('look-up');
  return isNewTab ? openPastBehind(input, word) : openPast(input, word);
});

function drawSentence() {
  find('panel').hidden = !view.sentence;
  if (!view.sentence) return;
  const button = (piece, place) => make('button', {
    type: 'button',
    class: piece.has_entry ? 'has-entry' : null,
    'aria-pressed': String(view.place === place),
    ...wordEvents(piece.text, isNewTab => go({ place }, isNewTab)),
  }, piece.text);
  // A line can break at each side of a button, so a comma could begin the next line. Signs stay with their word.
  const line = [];
  let signs = '';
  for (const [place, piece] of view.sentence.pieces.entries()) {
    if (piece.is_word) {
      line.push(make('span', { class: 'unbroken' }, signs, button(piece, place)));
      signs = '';
      continue;
    }
    const [, behind, between, before] = /^([^\s\p{L}\p{N}]*)(.*?)([^\s\p{L}\p{N}]*)$/su.exec(signs + piece.text);
    if (line.length) line.at(-1).append(behind);
    if (between) line.push(make('span', {}, line.length ? '' : behind, between));
    signs = between ? before : line.length ? '' : behind;
  }
  find('sentence').replaceChildren(...line, signs);
}

/** The dictionary form of a word, or the word as it was written when there is none. */
const nameOf = (word, { text } = view) => word?.readings[word.active]?.lemma ?? word?.text ?? text;
/** What a view is called before its word is looked up. */
const nameAsWritten = ({ sentence, place, text }) => text ?? sentence?.pieces[place]?.text ?? sentence?.text;

/** The word of a view and its entries. */
async function findWord(of) {
  const isPlain = of.text != null && of.reading == null;
  const [found, ofRoot] = await Promise.all([
    isPlain ? ask('search', { text: of.text }) : ask('look_up_word', { target: target(of) }),
    of.root && ask('search', { text: of.root }),
  ]);
  if (ofRoot?.entries.length) found.entries = ofRoot.entries;
  return found;
}

/** Puts a word under its sentence in the history. Returns whether it belongs there. */
function remember({ input, place, text, reading, root }, found, label) {
  // The entries of a root belong to a word that is in the history already.
  if (root || (!found.word && !found.entries.length)) return false;
  rememberWord(input, { label, place, text, reading });
  return true;
}

function drawWord(word, hasEntries) {
  const reading = word?.readings[word.active];
  const shown = nameOf(word);
  shownWord = shown;
  nameTab(shown);
  const link = (name, change, attributes, ...children) => make('button', {
    type: 'button', ...attributes, ...wordEvents(name, isNewTab => go(change, isNewTab)),
  }, ...children);
  // The entries are those of the word as it was written. This leads to those of its dictionary form.
  const isLink = reading && view.text != null && view.reading == null;
  const line = [make('h1', { class: 'lemma', dir: 'auto' }, isLink
    ? link(shown, { text: view.text, reading: reading.id }, {}, shown)
    : shown)];
  if (reading?.roots.length) {
    const roots = reading.roots.flatMap(root => [' ', link(root, { text: view.text, reading: view.reading, root }, {}, root)]);
    // The sign is a mirrored character: in text from right to left it would be drawn the other way round.
    line.push(make('span', { class: 'roots' }, make('span', { dir: 'ltr' }, '√'), ...roots));
  }
  if (reading?.parts) line.push(make('span', { class: 'parts' }, reading.parts));
  if (reading) line.push(make('span', { class: 'label-text', dir: 'ltr', lang: 'en' }, reading.label));
  find('word-line').replaceChildren(...line);

  // The dictionaries give the meaning. The short one stands in for them.
  const meaning = reading?.gloss && make('span', {}, `Short meaning: ${reading.gloss}`);
  find('word-note').replaceChildren(...(hasEntries ? [] : [make('strong', {}, 'No entry found'), ' ', meaning || '']));

  const others = (word?.readings || []).filter(other => other !== reading);
  find('readings').replaceChildren(...(others.length ? [
    make('span', { dir: 'ltr', lang: 'en' }, 'Other readings'),
    ...others.map(other => link(other.lemma, { text: view.text, reading: other.id }, { title: other.gloss }, other.lemma, ' ', make('small', { dir: 'ltr', lang: 'en' }, other.label))),
  ] : []));
}

function setSources(list) {
  sources = list;
  listFound(Array.from(new Map(list.map(source => [source.section(), source.name]))));
}

/** Until the word and the entries of the view are there, those of the one before it can be seen but not clicked. */
function setDrawn(is) {
  isDrawn = is;
  // `#word` stays as it is, or a screen reader would not say the new word.
  for (const id of ['word-line', 'readings', 'entries']) find(id).inert = !is;
}

/** Draws the view. `isNew` puts its word under the sentence in the history. With a `place` the reader comes back to it. */
async function draw({ isNew = false, place } = {}) {
  const mine = ++turn;
  openAgain = null;
  // Its words are those of the view that goes.
  closeMenu();
  drawSentence();
  allowMoving();
  const pages = find('pages');
  const entries = find('entries');
  // New frames have no height until they are loaded. Without this the page would be too short for the place of the reader.
  entries.style.minHeight = place ? `${place.height}px` : '';
  pages.scrollTop = place?.top ?? 0;
  const top = pages.scrollTop;
  setDrawn(false);
  lastPlace = place;
  // Without a button it only says how to begin.
  if (find('start-button').hidden) find('start').hidden = true;
  find('start-mark').hidden = true;
  show('hint', hasWord() || isEmpty() ? '' : 'Click a word to see its entries.');
  if (!isSaving) find('saved').replaceChildren();
  show('problem', '');
  if (!hasWord()) {
    find('word').hidden = true;
    find('word-note').textContent = '';
    find('entries').replaceChildren();
    setSources([]);
    markPast(view.input);
    nameTab(nameAsWritten(view));
    return;
  }
  try {
    const [found, list] = await Promise.all([findWord(view), ask('dictionaries')]);
    if (mine !== turn) return;
    const names = new Map(list.dictionaries.map(one => [one.id, one.name]));
    drawWord(found.word, found.entries.length > 0);
    // A phrase or a word of another language has no form, root or readings. It is only a heading over the entries.
    find('word').classList.toggle('is-text', !found.word);
    find('word').hidden = false;
    if (isNew) remember(view, found, shownWord);
    markPast(view.input, shownWord);
    // A phrase or a word of another language makes no card of its own.
    canSave = Boolean(found.word);
    setSources(showEntries(find('entries'), found.entries, { names, style: list.style, opened: place?.opened }, {
      lookUp, save: source => save(source, source.selected()), key: shortcuts, problem: error => show('problem', asSentence(error)),
    }));
    if (!canSave) for (const button of find('entries').querySelectorAll('.save')) button.hidden = true;
    find('save-plain').hidden = !canSave;
    setDrawn(true);
    allowSaving();
    if (!place) return;
    // It may not have been high enough for the place before. The reader can have gone to another one since.
    if (pages.scrollTop === top) pages.scrollTop = place.top;
    const loaded = Array.from(entries.querySelectorAll('iframe'), frame =>
      new Promise(done => frame.addEventListener('load', done, { once: true })));
    Promise.all(loaded).then(() => { if (mine === turn) entries.style.minHeight = ''; });
  } catch (error) {
    if (mine !== turn) return;
    entries.style.minHeight = '';
    find('word').hidden = true;
    find('word-note').textContent = '';
    find('entries').replaceChildren();
    setSources([]);
    nameTab(nameAsWritten(view));
    show('problem', asSentence(error));
  }
}

/** The entry for a card when the reader names none. One about the word goes before one about its root. */
const favourite = () => sources.find(source => source.fits) || sources[0];

function allowSaving() {
  const buttons = [find('save-plain'), ...find('entries').querySelectorAll('.save')];
  for (const one of buttons) one.disabled = isSaving || !isDrawn || !canSave;
}

/** Saves a card with the selected text, else with the text of the given entry. */
async function save(source, selected = '') {
  if (isSaving || !isDrawn || !canSave) return;
  const status = find('saved');
  const word = shownWord;
  const saved = view;
  const definition = selected || source?.text() || '';
  const card = { target: target(), definition, sound: source?.sound() || null };
  isSaving = true;
  allowSaving();
  status.replaceChildren('Saving…');
  let answer;
  try {
    const { note, is_sound_missing } = await ask('save_card', { card });
    const what = selected ? 'the selected text' : source ? source.name : 'no definition';
    const open = make('button', {
      type: 'button',
      class: 'button button-quiet',
      onclick: () => ask('show_card', { note }).catch(error => status.replaceChildren(asSentence(error))),
    }, 'Show in Anki');
    const sound = is_sound_missing ? ' The recording could not be added.' : '';
    answer = [`Saved with ${what}.${sound}`, ' ', open];
  } catch (error) {
    answer = [make('span', { class: 'problem' }, asSentence(error))];
  }
  isSaving = false;
  allowSaving();
  // The reader may look at another word by now, but must still learn what has become of this one.
  if (view !== saved) answer.unshift(make('bdi', {}, word), ': ');
  status.replaceChildren(...answer);
}

const field = find('text');
find('ask').addEventListener('submit', event => {
  event.preventDefault();
  openSentence(field.value);
});
// The field has one line. Pasted text can have more.
field.addEventListener('input', () => {
  if (!/[\r\n]/.test(field.value)) return;
  const place = field.selectionStart;
  field.value = field.value.replace(/[\r\n]/g, ' ');
  field.setSelectionRange(place, place);
});
field.addEventListener('keydown', event => {
  if (event.key === 'Enter' && !event.isComposing && !event.defaultPrevented) {
    event.preventDefault();
    openSentence(field.value);
  } else if (!event.ctrlKey && (event.key === 'PageDown' || event.key === 'PageUp')) {
    event.preventDefault();
    const pages = find('pages');
    pages.scrollBy(0, (event.key === 'PageDown' ? 0.9 : -0.9) * pages.clientHeight);
  }
});
suggestFor(field, openSentence);
// The sentence stays at the top while the reader scrolls. The word stops under it, and so does a jump.
new ResizeObserver(() => {
  find('pages').style.setProperty('--sentence', `${find('panel').offsetHeight}px`);
}).observe(find('panel'));
find('save-plain').addEventListener('click', () => save(null));
find('back').addEventListener('click', back);
find('forward').addEventListener('click', forward);

function shortcuts(event) {
  const withControl = event.ctrlKey && !event.altKey && !event.shiftKey;
  if (withControl && letterOf(event) === 's' && !find('look-up').hidden) {
    event.preventDefault();
    save(favourite(), selectedText());
  } else if (withControl && letterOf(event) === 'l') {
    event.preventDefault();
    field.focus();
    field.select();
  } else if (event.altKey && event.key === 'ArrowLeft') {
    event.preventDefault();
    back();
  } else if (event.altKey && event.key === 'ArrowRight') {
    event.preventDefault();
    forward();
  } else if (!find('look-up').hidden) tabKey(event);
}
document.addEventListener('keydown', shortcuts);
document.addEventListener('mouseup', event => {
  if (event.button === 3) back();
  else if (event.button === 4) forward();
});
