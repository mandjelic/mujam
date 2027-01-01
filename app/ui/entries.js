// The entries of the dictionaries. Each entry has a frame of its own, so its styles reach nothing else.

import { find, make } from './backend.js';
import { fitToDark } from './colours.js';

/** The content policy of a frame. The page has one as well, and both apply. No script of a dictionary runs. */
const POLICY = "script-src 'none'; object-src 'none'; frame-src 'none'; form-action 'none'";

const LOOK_UP = 'mujam://lookup/';
const isSound = address => /^(mujam:\/\/localhost|http:\/\/mujam\.localhost)\/sound\//.test(address);

let player;

/** Plays a recording. The web view of Linux cannot stream from an address of ours, so it is read first. */
export async function play(address) {
  const answer = await fetch(address);
  if (!answer.ok) throw new Error('the dictionary does not have this recording');
  const sound = await answer.blob();
  player?.pause();
  player = new Audio(await new Promise((done, failed) => {
    const reader = new FileReader();
    reader.onload = () => done(reader.result);
    reader.onerror = () => failed(reader.error);
    reader.readAsDataURL(sound);
  }));
  await player.play();
}

/** Waits for the stylesheets of a page. WebKitGTK can say that a frame has loaded before they are there. */
const styled = page => Promise.all(Array.from(page.querySelectorAll('link[rel~="stylesheet"]'), link =>
  link.sheet || new Promise(done => {
    link.addEventListener('load', done, { once: true });
    link.addEventListener('error', done, { once: true });
  })));

/** A double click selects a word, and this looks it up. */
function lookUpSelected(page, on) {
  const text = page.getSelection().toString().trim();
  if (text) on.lookUp(text);
}

/**
 * Some MDX files repeat the headword in a line of its own before the article. The line above the frame has it already, so
 * it is hidden here (entry.css), like the heading that StarDict and DSL entries get from this program. A card gets it all
 * the same. Anything more than the headword stays in view.
 */
function hideHeadword(article, headword) {
  const isHeadword = text => text.trim().normalize() === headword.normalize();
  const heading = article.querySelector(':scope > h3.headword:first-child');
  if (heading && !isHeadword(heading.textContent)) heading.classList.add('says-more');
  const text = article.firstChild;
  if (text?.nodeType !== Node.TEXT_NODE) return;
  const end = text.data.indexOf('\n') + 1;
  if (!end || !isHeadword(text.data.slice(0, end))) return;
  text.splitText(end);
  const line = make('span', { class: 'headword-again' });
  text.before(line);
  line.append(text);
}

/**
 * Shows an entry in a frame.
 * `on.lookUp(text)` is called for a link or a double click, `on.problem(error)` when a sound fails, and
 * `on.key(event)` for every key that is pressed in the frame.
 */
function frameOf(entry, title, style, on) {
  const frame = make('iframe', { title, sandbox: 'allow-same-origin allow-scripts' });
  const isDark = matchMedia('(prefers-color-scheme: dark)').matches;
  frame.srcdoc = `<!DOCTYPE html><html${isDark ? ' class="dark"' : ''}><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${POLICY}">
<meta http-equiv="x-dns-prefetch-control" content="off">
<style>${style}</style><link rel="stylesheet" href="entry.css"></head><body><article>${entry.html}</article></body></html>`;
  frame.addEventListener('load', () => {
    const inside = frame.contentDocument;
    hideHeadword(inside.querySelector('article'), entry.headword);
    if (isDark) styled(inside).then(() => fitToDark(inside.body));
    const fit = () => { frame.style.height = `${Math.ceil(inside.body.getBoundingClientRect().height)}px`; };
    new ResizeObserver(fit).observe(inside.body);
    fit();
    const follow = event => {
      const link = event.target.closest?.('a[href], area[href]');
      if (!link) return;
      const address = link.getAttribute('href');
      // A link to a place in the same entry needs the scroll bar of the page.
      if (address.startsWith('#')) {
        event.preventDefault();
        const name = decodeURIComponent(address.slice(1));
        (inside.getElementById(name) || inside.getElementsByName(name)[0])?.scrollIntoView();
        return;
      }
      event.preventDefault();
      if (event.type === 'auxclick' && event.button !== 1) return;
      if (address.startsWith(LOOK_UP)) on.lookUp(decodeURIComponent(address.slice(LOOK_UP.length)));
      else if (isSound(address)) play(address).catch(on.problem);
    };
    inside.addEventListener('click', follow);
    inside.addEventListener('auxclick', follow);
    inside.addEventListener('dblclick', () => lookUpSelected(inside, on));
    inside.addEventListener('keydown', on.key);
  }, { once: true });
  return frame;
}

/** The text of the frame as the reader sees it. */
const textOf = frame => frame?.contentDocument?.body.innerText || '';

/** The first recording in the frame. */
function soundOf(frame) {
  const links = frame?.contentDocument?.querySelectorAll('a[href]') || [];
  return Array.from(links, link => link.getAttribute('href')).find(isSound) || null;
}

/** What the reader has selected in one of these frames. */
const selectedIn = frames =>
  frames.map(frame => frame.contentWindow?.getSelection().toString().trim()).find(Boolean) || '';

/** What the reader has selected of one of these headwords, which stand above the frames. */
function selectedOf(words) {
  const selection = getSelection();
  const isIn = word => word.contains(selection.anchorNode) && word.contains(selection.focusNode);
  return words.some(isIn) ? selection.toString().trim() : '';
}

const all = selector => Array.from(document.querySelectorAll(selector));

/** What the reader has selected in any entry. */
export const selectedText = () => selectedIn(all('#entries iframe')) || selectedOf(all('#entries .entry-word'));

/**
 * Makes the sections of all dictionaries. `names` leads from an id to a name, and `style` is for the
 * entries of dictionaries that have no stylesheet. Each entry has a button that calls `on.save` with what a
 * card needs of it: its text, what is selected in it, and a recording.
 * Returns the same for all of them but those under "Other meanings", and whether each is about the word itself.
 */
export function showEntries(parent, entries, { names, style }, on) {
  const groups = Map.groupBy
    ? Map.groupBy(entries, entry => entry.dictionary)
    : entries.reduce((all, e) => all.set(e.dictionary, [...(all.get(e.dictionary) || []), e]), new Map());
  const shown = [];
  const sections = Array.from(groups, ([id, all]) => {
    const name = names.get(id) || id;
    let best = all.filter(entry => entry.matches);
    let others = all.filter(entry => !entry.matches);
    // When none of them fits better than the others, all are equal.
    if (!best.length) [best, others] = [all, []];

    /** An entry with its button. Its frame comes with `open`. */
    const part = (entry, ...title) => {
      let frame;
      const source = {
        name,
        section: () => element.closest('.dictionary'),
        fits: entry.matches && !entry.of_root,
        text: () => textOf(frame),
        selected: () => (frame ? selectedIn([frame]) : '') || selectedOf([word]),
        sound: () => soundOf(frame),
      };
      const save = make('button', {
        type: 'button', class: 'button button-small save', title: 'Save to Anki', 'aria-label': `Save to Anki: ${entry.headword}, ${name}`,
        // Without a headword it is a message: the dictionary could not be read.
        hidden: !entry.headword,
        // The button must not take the selection away before it is read.
        onmousedown: event => event.preventDefault(),
        onclick: () => on.save(source),
      }, find('save-icon').content.cloneNode(true));
      // The frame hides the same word above the text (entry.css), so that the text begins at once.
      const word = make('bdi', { class: 'entry-word', ondblclick: () => lookUpSelected(document, on) }, entry.headword);
      const element = make('div', { class: 'entry' }, make('header', {}, ...title, word, save));
      const open = () => {
        frame = frameOf(entry, name, style, on);
        element.append(frame);
      };
      return { element, open, source };
    };

    const parts = best.map((entry, at) => part(entry, ...(at ? [] : [make('h2', {}, name)])));
    parts.forEach((one, at) => {
      one.open();
      if (best[at].headword) shown.push(one.source);
    });
    const section = make('section', { class: 'dictionary', 'aria-label': name }, ...parts.map(one => one.element));
    if (others.length) {
      const more = others.map(entry => part(entry));
      const details = make('details', {}, make('summary', { class: 'caption' }, 'Other meanings'), ...more.map(one => one.element));
      details.addEventListener('toggle', () => { for (const one of more) one.open(); }, { once: true });
      section.append(details);
    }
    return section;
  });
  parent.replaceChildren(...sections);
  return shown;
}
