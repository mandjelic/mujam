# CLAUDE.md

Mujam is an Arabic dictionary for Linux and Windows, written in Rust with a Tauri window. It replaces GoldenDict for
gd-arabic, from which the Arabic engine was copied.

## Commands

```sh
cargo test --locked -p arabic                    # one crate
cargo test --locked -p arabic --lib marks::      # unit tests of one module
cargo clippy --locked --all-targets && cargo fmt --check
cargo run -p mujam -- "ذهب الطلاب إلى المكتبة"   # the window, with a sentence
tailwindcss -i app/styles/app.css -o app/ui/app.css   # the styles, after a change in app/styles
```

On Linux the window needs `libwebkit2gtk-4.1-dev` to build. `MUJAM_DATA_DIR` and `MUJAM_CONFIG_DIR` start it with other
folders than the user's own. The page is part of the program, so build again after a change in `app/ui`.

The styles need the program of Tailwind CSS 4.3.5, `tailwindcss-linux-x64` from
https://github.com/tailwindlabs/tailwindcss/releases/tag/v4.3.5, and no Node. Commit `app/ui/app.css` too, and never change
it by hand. Nothing else needs Tailwind: `cargo` uses the finished file.

Tests with real words need the morphology database in `~/.local/share/mujam` or in the folder `MUJAM_TEST_DATA`:
`src/morphology.db` and `morph.idx`. `cargo run --release -p database --example install -- FOLDER` downloads and makes them.
**Without them these tests print `skipped: no morphology data` and still pass.**

To see what real dictionaries give for a word, with a data folder that has `morph.idx`:
`cargo run --release -p dictionaries --example check -- DATA FOLDER WORD…`

## Crates

- `crates/arabic`: the engine. `sentence::pieces` splits a text and analyses its words. `resolve::Word` has the readings of
  a word, their roots, and which of them a dictionary can answer. `headwords::Headwords` is what it knows about the
  dictionaries: one index file for each, asked together. `forms.rs` says under which headwords a reading can be found.
- `crates/dictionaries`: the user's dictionaries. `library.rs` finds them in folders, makes an index for each and keeps the
  user's settings; `lookup.rs` has the functions for the window. `stardict.rs`, `dsl/` and `mdict/` read the formats and give
  HTML, `html.rs` makes it safe and rewrites its addresses, and `fit.rs` chooses the articles that are about the clicked
  reading. The readers never write, and a broken dictionary must give an error, not a panic.
- `crates/database`: downloads the Arabic morphology database and compiles it with the engine.
- `crates/starter`: the free dictionaries that a beginner can download, in sets. It runs curl, checks the sha256 and unpacks
  into `starter/ID` of the data folder, which then is a folder of the library like any other. Only dictionaries whose licence
  allows copying belong there. `cargo test -p starter -- --ignored` downloads them all.
- `crates/anki`: makes a note out of a card and sends it to AnkiConnect, and creates the note type and the deck.
- `crates/mpv`: installs the mpv add-on mpvacious with a profile that sends subtitles to this program, and undoes that.
- `app/src-tauri`: the program `mujam`. `commands.rs` has all that the page can ask for, `state.rs` what stays open, and
  `view.rs` what the page is told about a word. `app/ui` is the page: plain HTML and JavaScript without a build step, and the
  styles that Tailwind makes from `app/styles/app.css`.

### The window

- Nothing is remembered between lookups on the Rust side. The page sends the sentence, the place of the word and the chosen
  reading each time, so the page and the card always agree about the word.
- The entries of a dictionary are foreign HTML. Each entry has a sandboxed frame, and its content policy forbids all
  scripts. WebKitGTK passes no clicks on without `allow-scripts` in the sandbox, so the policy is what stops scripts: keep it.
- A file of a dictionary has the address `mujam://res/ID/PATH`, and a sound `mujam://sound/ID/PATH`. `resources.rs` turns
  them into what the web view can load, which differs on Windows.
- All colours of the window are in `theme.css`, each with a light and a dark value. `set_theme` of Tauri chooses between
  them, or lets them follow the system. `colours.js` fits the colours of a dictionary to the dark theme.
- `window.rs` opens the window and reads its colours from `theme.css`, so that nothing flashes before the page is there. It
  also gives GTK's title bar the colours of the toolbar. GTK stays dark with a theme such as Adwaita-dark, so for light
  colours the window takes the light sister of that theme.
- The icons are drawn from `app/src-tauri/icons/icon.svg` with `packaging/icons.sh`.
- WebKitGTK ends the process of the page at some clicks in Arabic text while accessibility is on, and the window stays
  black. `web_process.rs` therefore turns accessibility off on Linux, and loads the page again when that process ends.
- WebKitGTK ignores the height at which a font places its marks, and the dots of Noto Naskh Arabic are marks. Mujam Naskh is
  that font with a copy of each mark for each height, made with `packaging/font/level-marks.py` and checked with
  `check-marks.py`. Look at words with vowel marks in WebKitGTK before you change the font.
- The history and the state of the side panel are in the `localStorage` of the web view.
- The page shows one tab. `leave` and `enter` in `lookup.js` say what the others keep: the view, the way back, the text of the
  field and the place on the page. The page is drawn again for a tab, as it is for Back. `tabs.js` has only the row.
- An element that is a word gets `wordEvents` of `menu.js`, so that the middle button and the menu open it in a new tab.
  In the frames `entries.js` does the same. Both keep the default of `mousedown` and of `mouseup` away from the middle
  button: after the first, Windows begins to scroll, and after the second, WebKitGTK pastes into the field with the focus.
- Texts from outside go into the page with `textContent` or `make` of `backend.js`, never as HTML.
- One window runs at a time. A second start hands its sentence over. mpv stops the programs it has started when it ends, so
  its profile uses `--detach`.

### Anki and mpv

- A card is sent once. When no answer comes, it may have been saved all the same, so it is not sent again by itself.
- Set-up never changes an existing note type, and it writes over no file of mpv that the user has changed.
- The note type in `crates/anki/assets` is the one of gd-arabic, so old and new cards are of one kind.

### Inside the engine

1. `text.rs` tokenizes and normalizes. It has its own character tables instead of `char` methods, and its functions must
   accept any string without panicking.
2. `morph/analyze.rs` reproduces the analyses and ranking of CAMeL Tools 1.6.0. Preferences of this program do not belong
   there.
3. `readings.rs` groups analyses into dictionary forms, using `marks.rs` (typed vowel marks as evidence) and `order.rs`
   (which reading comes first).
   For a word without any analysis `nisba.rs` tries an adjective in `ي` or `ية` and makes it of its noun.
4. `roots.rs` restores the و, ي and hamza that the database masks in roots. `morph/rootinfo.rs` gives the order to try them
   in, and the user's own headwords decide which root exists.
5. `resolve.rs` picks the dictionary form that some dictionary can answer.

Corrections of single words go in `morph/overrides.rs` (names and roots, applied when the database is compiled) or
`order_tables.rs` (order of readings). When the layout or the content of an index file changes, change its magic too, so
that old files are refused.

## Rules

- Changes to `main` go through a pull request that says what changed and which tests ran.
- A fix for a lookup needs a small Arabic example with the expected reading, dictionary form or root. Keep vowel marks when
  they affect the result.
- Never commit or package the morphology database, compiled indexes, dictionaries or anything from them, Anki collections
  or personal settings. The database is GPL-2.0-only, and what is compiled from it must not be distributed with the program.
- The program is under the AGPL v3. Files copied from gd-arabic keep their `GPL-3.0-or-later` line.
