# Words with the readings that should come first

`tests/readings.rs` checks with these lists that the engine puts the right reading of a word first.

| File | Words |
|---|---|
| `expected-first.tsv` | the 400 most frequent word forms of the list named below, without two single letters |
| `expected-held.tsv` | 110 rarer forms of that list: every 250th one from place 600 on |
| `expected-clitic.tsv` | 78 forms, chosen by hand, that can be one word or a word with something in front of it or behind it |
| `vocalised.tsv` | 80 forms with vowel marks, written by hand |

A line has three fields with a TAB between them: the form, the readings that are right for it, and a remark. A reading is
the name of a lexeme in the morphology database and its word class: `كِتاب_1|noun`. Where several are right, ` ; ` stands
between them. `none` means that the database has no right reading for this form. Lines that start with `#` are comments.

The expectations were written by hand, from lists of the possible readings in alphabetical order, so that nobody was led by
the order of the program. They are what one reader expected, so some of them can be argued about.

The forms of the first two files come from the list `ar_50k.txt` of
[FrequencyWords](https://github.com/hermitdave/FrequencyWords) (`content/2018/ar`), which was made from the film subtitles
of OpenSubtitles 2018. Its content is under the licence [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
Only the forms were taken from it, without their counts.
