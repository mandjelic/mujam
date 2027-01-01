// The entries of the dictionaries. Each dictionary has a frame of its own, so its styles reach nothing else.

import { make } from './backend.js';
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

/**
 * Shows entries in a frame.
 * `on.lookUp(text)` is called for a link or a double click, `on.problem(error)` when a sound fails, and
 * `on.key(event)` for every key that is pressed in the frame.
 */
function frameOf(entries, title, style, on) {
  const frame = make('iframe', { title, sandbox: 'allow-same-origin allow-scripts' });
  const isDark = matchMedia('(prefers-color-scheme: dark)').matches;
  const articles = entries.map(entry => `<article>${entry.html}</article>`).join('\n');
  frame.srcdoc = `<!DOCTYPE html><html${isDark ? ' class="dark"' : ''}><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${POLICY}">
<style>${style}</style><link rel="stylesheet" href="entry.css"></head><body>${articles}</body></html>`;
  frame.addEventListener('load', () => {
    const inside = frame.contentDocument;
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
    inside.addEventListener('dblclick', () => {
      const text = inside.getSelection().toString().trim();
      if (text) on.lookUp(text);
    });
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

/** What the reader has selected in an entry. */
export function selectedText() {
  const frames = Array.from(document.querySelectorAll('#entries iframe'));
  return frames.map(frame => frame.contentWindow.getSelection().toString().trim()).find(Boolean) || '';
}

/**
 * Makes the sections of all dictionaries. `names` leads from an id to a name, and `style` is for the
 * entries of dictionaries that have no stylesheet.
 * Returns what a card needs of each: its text, a recording, and whether it is about the word itself.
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
    const fits = best.some(entry => !entry.of_root);
    // When none of them fits better than the others, all are equal.
    if (!best.length) [best, others] = [all, []];
    const frame = frameOf(best, name, style, on);
    const source = { name, fits, text: () => textOf(frame), sound: () => soundOf(frame) };
    // Without a headword it is a message: the dictionary could not be read.
    const isProblem = best.every(entry => !entry.headword);
    if (!isProblem) shown.push(source);
    const save = make('button', {
      type: 'button', class: 'button button-quiet', hidden: isProblem, onclick: () => on.save(source),
    }, 'Save with this entry');
    const section = make('section', { class: 'dictionary', 'aria-label': name },
      make('header', {}, make('h2', {}, name), save), frame);
    if (others.length) {
      const more = make('details', {}, make('summary', { class: 'caption' }, 'Other meanings'));
      more.addEventListener('toggle', () => more.append(frameOf(others, `${name}, other meanings`, style, on)), { once: true });
      section.append(more);
    }
    return section;
  });
  parent.replaceChildren(...sections);
  return shown;
}
