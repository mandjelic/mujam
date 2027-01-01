// The Arabic database and the list of dictionaries.

import { ask, busy, find, listen, make, sentence } from './backend.js';

const number = new Intl.NumberFormat('en-GB');

/** Shows a progress bar: `done` and `total` are equal units, and `total` can be unknown. */
function progress(id, { done, total }) {
  const bar = find(id);
  bar.hidden = false;
  if (total) bar.value = done / total;
  else bar.removeAttribute('value');
}

export async function openDictionaries() {
  const [status] = await Promise.all([ask('status'), drawList(), drawStarters()]);
  find('database-state').textContent = status.has_database
    ? 'The Arabic database is ready.'
    : 'The Arabic database is missing. Mujam needs it to take words apart. The download comes from GitHub and is under its own licence, GPL version 2.';
  find('download').hidden = status.has_database;
}

async function drawList() {
  ask('settings').then(({ lookup }) => { find('include-root').checked = lookup.include_root; }, () => {});
  const { dictionaries, folders } = await ask('dictionaries');
  const move = async (from, to) => {
    const order = dictionaries.map(one => one.id);
    order.splice(to, 0, ...order.splice(from, 1));
    await change('set_order', { ids: order });
    // At an end of the list only the other arrow can be pressed.
    const row = find('dictionary-list').children[to];
    (row?.querySelector(to < from ? '.up:enabled' : '.down:enabled') || row?.querySelector(':is(.up, .down):enabled'))?.focus();
  };
  find('dictionary-list').replaceChildren(...dictionaries.map((one, at) => {
    const detail = one.error
      ? make('small', { class: 'problem' }, sentence(one.error))
      : make('small', {}, `${one.format}, ${number.format(one.headwords)} ${one.headwords === 1 ? 'headword' : 'headwords'}`);
    const arrow = (sign, label, to) => make('button', {
      type: 'button', class: `button button-quiet ${to < at ? 'up' : 'down'}`,
      'aria-label': `${label}: ${one.name}`, disabled: to < 0 || to >= dictionaries.length,
      onclick: () => move(at, to),
    }, sign);
    const box = make('input', {
      type: 'checkbox', id: `dictionary-${at}`,
      onchange: event => change('set_enabled', { id: one.id, enabled: event.target.checked }),
    });
    box.checked = one.enabled;
    return make('li', {}, arrow('↑', 'Move up', at - 1), arrow('↓', 'Move down', at + 1), box,
      make('label', { class: 'name', for: box.id }, one.name, detail));
  }));
  find('folder-title').hidden = !folders.length;
  find('folder-list').replaceChildren(...folders.map(path => make('li', {},
    make('span', { class: 'name' }, path),
    make('button', {
      type: 'button', class: 'button button-quiet', 'aria-label': `Remove ${path} from the list`,
      onclick: event => read(event.currentTarget, 'remove_folder', { path }),
    }, 'Remove'))));
}

/** The free dictionaries. `downloading` is the id of the one that is on its way. */
let downloading = null;
async function drawStarters() {
  const sets = await ask('starter_sets');
  find('starter-list').replaceChildren(...sets.map((set, at) => make('li', {},
    make('span', { class: 'name' }, set.name,
      make('small', {}, set.about),
      ...set.files.map(file => make('small', {}, `${file.name}, by ${file.makers}. Licence: ${file.licence}.`))),
    set.is_there
      ? make('span', { class: 'mark' }, 'Ready')
      : make('button', {
        type: 'button', class: at ? 'button' : 'button button-main', disabled: downloading != null, 'aria-label': `Download ${set.name}`,
        onclick: () => downloadStarter(set),
      }, `Download (${Math.ceil(set.size / 1e6)} MB)`))));
}

async function downloadStarter(set) {
  const note = find('starter-note');
  downloading = set.id;
  note.textContent = 'Downloading…';
  await drawStarters();
  try {
    say(await ask('download_starter_set', { id: set.id }));
    note.textContent = '';
  } catch (error) {
    note.textContent = sentence(error);
  }
  downloading = null;
  find('starter-progress').hidden = true;
  find('scan-progress').hidden = true;
  await Promise.all([drawList(), drawStarters()]);
}
listen('starter-progress', step => progress('starter-progress', step));

const say = text => { find('scan-note').textContent = text; };

async function change(command, details) {
  try {
    await ask(command, details);
    say('');
  } catch (error) {
    say(sentence(error));
  }
  await drawList();
}

async function read(button, command, details) {
  await busy(button, async () => {
    try {
      const report = await ask(command, details);
      // The reader has closed the dialog without a folder.
      if (report) say(report);
    } catch (error) {
      say(sentence(error));
    }
    find('scan-progress').hidden = true;
  });
  await Promise.all([drawList(), drawStarters()]);
}
find('include-root').addEventListener('change', event => change('set_include_root', { include: event.target.checked }));
find('add-folder').addEventListener('click', event => read(event.currentTarget, 'add_folder'));
find('scan').addEventListener('click', event => read(event.currentTarget, 'scan'));
listen('scan-progress', step => {
  if (downloading != null) {
    find('starter-note').textContent = 'Reading the new dictionaries…';
  }
  progress(downloading != null ? 'starter-progress' : 'scan-progress', step);
  say(`Reading ${step.name}…`);
});

find('download').addEventListener('click', event => busy(event.currentTarget, async () => {
  const note = find('download-note');
  try {
    await ask('download_database');
    note.textContent = '';
  } catch (error) {
    note.textContent = sentence(error);
  }
  find('download-progress').hidden = true;
  await openDictionaries();
}));
listen('download-progress', step => {
  progress('download-progress', step);
  find('download-note').textContent = step.step === 'download' ? 'Downloading…' : 'Preparing the database…';
});
listen('dictionaries-changed', () => { if (!find('dictionaries').hidden) drawList(); });
