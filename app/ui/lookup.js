// The sentence, the clicked word and what the dictionaries say about it.

import { ask, find, make, sentence as asSentence, show } from './backend.js';
import { selectedText, showEntries } from './entries.js';
import { listFound, markPast, openPastWith, rememberInput, rememberWord } from './panel.js';
import { closeSuggestions, suggestFor } from './suggestions.js';

/**
 * What is on the page: `{ input, sentence, place, text, reading, root }`. `input` is what was asked for, and `text`
 * a word that is not in the sentence. With a `root` the entries are those of the root, and the word and its card stay the same.
 */
let view = {};
/** The views to which Back and Forward lead. */
let before = [];
let after = [];
let sources = [];
let openPage;
/** Counts the lookups, so that a slow answer does not replace a newer one. */
let turn = 0;
/** How many sentences are being opened. They draw the page themselves. */
let opening = 0;
/** Whether the word and the entries on the page are those of `view`. */
let isDrawn = false;
let isSaving = false;
/** Whether the word on the page makes a card. */
let canSave = false;
/** The word on the page, for messages that come after the reader has gone on. */
let shownWord = '';

const hasWord = () => view.place != null || view.text != null;
const target = () => view.text != null
  ? { text: view.text, place: null, reading: view.reading ?? null }
  : { text: view.sentence.text, place: view.place, reading: view.reading ?? null };

export function leaveForStart(open) { openPage = open; }

/** Says what is missing before the first lookup, or how to begin. Returns whether words can be taken apart. */
async function showStart() {
  const status = await ask('status');
  const isEmpty = !opening && !view.sentence && view.text == null;
  const missing = !status.has_database
    ? ['Download the Arabic database first', 'Mujam needs it to take words apart. It is downloaded once and then works offline.']
    : !status.dictionaries
      ? ['Add your dictionaries', 'Download a free one, or choose a folder with StarDict, DSL or MDX files. Without them you only see the dictionary form, the root and a short meaning.']
      : null;
  const parts = missing || (isEmpty && ['Look up a sentence', 'Type or paste Arabic text above and press Enter. Then click a word to see its entries.']);
  find('start').hidden = !parts;
  find('start-mark').hidden = !isEmpty;
  find('start-button').hidden = !missing;
  if (parts) ['start-title', 'start-text'].forEach((id, i) => { find(id).textContent = parts[i]; });
  if (status.settings_error) show('problem', asSentence(status.settings_error));
  return status.has_database;
}
find('start-button').addEventListener('click', () => openPage('dictionaries'));

/** Draws the page again, after the dictionaries or the colours have changed. */
export async function refresh() {
  const mine = turn;
  allowMoving();
  await showStart();
  if (opening || (!view.sentence && view.text == null)) return;
  const sentence = view.sentence && await ask('read_sentence', { text: view.sentence.text });
  if (opening || mine !== turn) return;
  view.sentence = sentence;
  await draw({ isSame: true });
}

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
  const mine = ++turn;
  opening += 1;
  closeSuggestions();
  show('problem', '');
  // It stays there when the lookup fails, so it can be tried again.
  field.value = text;
  try {
    const sentence = await ask('read_sentence', { text });
    if (mine !== turn) return;
    if (!sentence.text) return;
    field.value = sentence.text;
    setView(firstView(sentence));
    rememberInput(view.input);
    await draw();
    field.select();
  } catch (error) {
    // Without the database the page says already what to do.
    if (await showStart() && mine === turn) show('problem', asSentence(error));
  } finally {
    opening -= 1;
  }
}

function go(change) {
  setView({ ...view, text: undefined, reading: undefined, root: undefined, ...change });
  return draw({ isNew: true });
}

/**
 * Looks up a word of an entry. When it is the root or the dictionary form of the word on the page, only the
 * entries change, so that the card keeps its sentence.
 */
async function lookUp(text) {
  const mine = turn;
  const belongs = view.place != null && view.text == null
    && await ask('belongs', { target: target(), text }).catch(() => false);
  if (mine !== turn) return;
  await go(belongs ? { reading: view.reading, root: text } : { place: null, text });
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

/** Opens a sentence of the history, and the word that was clicked in it. */
async function openPast(input, word) {
  if (find('look-up').hidden) openPage('look-up');
  const mine = ++turn;
  opening += 1;
  try {
    const sentence = await ask('read_sentence', { text: input });
    if (mine !== turn) return;
    const first = firstView(sentence);
    setView(word
      ? { input: first.input, sentence: first.sentence, place: word.place, text: word.text, reading: word.reading }
      : first);
    field.value = input;
    await draw();
  } catch (error) {
    if (await showStart() && mine === turn) show('problem', asSentence(error));
  } finally {
    opening -= 1;
  }
}
openPastWith(openPast);

function drawSentence() {
  find('panel').hidden = !view.sentence;
  if (!view.sentence) return;
  const button = (piece, place) => make('button', {
    type: 'button',
    class: piece.has_entry ? 'has-entry' : null,
    'aria-pressed': String(view.place === place),
    onclick: () => go({ place }),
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

function drawWord(word, hasEntries) {
  const reading = word?.readings[word.active];
  const shown = reading ? reading.lemma : word?.text ?? view.text;
  shownWord = shown;
  // The entries are those of the word as it was written. This leads to those of its dictionary form.
  const isLink = reading && view.text != null && view.reading == null;
  const line = [make('h1', { class: 'lemma', dir: 'auto' }, isLink
    ? make('button', { type: 'button', onclick: () => go({ text: view.text, reading: reading.id }) }, shown)
    : shown)];
  if (reading?.roots.length) {
    const roots = reading.roots.flatMap(root => [' ', make('button', { type: 'button', onclick: () => go({ text: view.text, reading: view.reading, root }) }, root)]);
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
    ...others.map(other => make('button', {
      type: 'button',
      title: other.gloss,
      onclick: () => go({ text: view.text, reading: other.id }),
    }, other.lemma, ' ', make('small', { dir: 'ltr', lang: 'en' }, other.label))),
  ] : []));
}

function setSources(list) {
  sources = list;
  listFound(Array.from(new Map(list.map(source => [source.section(), source.name]))));
}

/** Draws the view. `isNew` puts its word under the sentence in the history, and `isSame` stays where the reader is on the page. */
async function draw({ isNew = false, isSame = false } = {}) {
  const mine = ++turn;
  drawSentence();
  allowMoving();
  if (!isSame) find('pages').scrollTop = 0;
  const entries = find('entries');
  // New frames have no height until they are loaded. Without this the page would be too short for the place of the reader.
  entries.style.minHeight = isSame ? `${entries.offsetHeight}px` : '';
  isDrawn = false;
  // Without a button it only says how to begin.
  if (find('start-button').hidden) find('start').hidden = true;
  find('start-mark').hidden = true;
  show('hint', hasWord() ? '' : 'Click a word to see its entries.');
  if (!isSaving) find('saved').replaceChildren();
  show('problem', '');
  if (!hasWord()) {
    find('word').hidden = true;
    find('word-note').textContent = '';
    find('entries').replaceChildren();
    setSources([]);
    markPast(view.input);
    return;
  }
  try {
    const isPlain = view.text != null && view.reading == null;
    const [found, list, ofRoot] = await Promise.all([
      isPlain ? ask('search', { text: view.text }) : ask('look_up_word', { target: target() }),
      ask('dictionaries'),
      view.root && ask('search', { text: view.root }),
    ]);
    if (mine !== turn) return;
    if (ofRoot?.entries.length) found.entries = ofRoot.entries;
    const names = new Map(list.dictionaries.map(one => [one.id, one.name]));
    drawWord(found.word, found.entries.length > 0);
    // A phrase or a word of another language has no form, root or readings. It is only a heading over the entries.
    find('word').classList.toggle('is-text', !found.word);
    find('word').hidden = false;
    // The entries of a root belong to a word that is in the history already.
    if (isNew && !view.root && (found.word || found.entries.length)) {
      const { place, text, reading } = view;
      rememberWord(view.input, { label: shownWord, place, text, reading });
    }
    markPast(view.input, shownWord);
    // A phrase or a word of another language makes no card of its own.
    canSave = Boolean(found.word);
    setSources(showEntries(find('entries'), found.entries, { names, style: list.style }, {
      lookUp, save: source => save(source, source.selected()), key: shortcuts, problem: error => show('problem', asSentence(error)),
    }));
    if (!canSave) for (const button of find('entries').querySelectorAll('.save')) button.hidden = true;
    find('save-plain').hidden = !canSave;
    isDrawn = true;
    allowSaving();
    if (!isSame) return;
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
  } else if (event.key === 'PageDown' || event.key === 'PageUp') {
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
  if (withControl && event.code === 'KeyS' && !find('look-up').hidden) {
    event.preventDefault();
    save(favourite(), selectedText());
  } else if (withControl && event.code === 'KeyL') {
    event.preventDefault();
    field.focus();
    field.select();
  } else if (event.altKey && event.key === 'ArrowLeft') {
    event.preventDefault();
    back();
  } else if (event.altKey && event.key === 'ArrowRight') {
    event.preventDefault();
    forward();
  }
}
document.addEventListener('keydown', shortcuts);
document.addEventListener('mouseup', event => {
  if (event.button === 3) back();
  else if (event.button === 4) forward();
});
