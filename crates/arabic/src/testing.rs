// SPDX-License-Identifier: GPL-3.0-or-later

//! What the tests need: a small morphology database, and the place of the real one. Integration tests
//! include this file as a module of their own.

// The tests that include this file do not all need everything in it.
#![allow(
    dead_code,
    clippy::allow_attributes,
    clippy::unwrap_used,
    reason = "this is only for tests, and `expect` would complain in a file that needs everything"
)]

use std::path::PathBuf;

/// The lines of the prefixes, suffixes and stems: match key, category and features. A TAB is written
/// as `\t`, because the line of the empty prefix begins and ends with one, and an editor could remove
/// it there.
const PREFIXES: &str = "\
\tP-any\t
و\tP-any\tdiac:وَ bw:وَ/CONJ gloss:and prc2:wa_conj d3tok:وَ+_
ف\tP-any\tdiac:فَ bw:فَ/CONJ gloss:so prc2:fa_conj d3tok:فَ+_
ب\tP-preposition\tdiac:بِ bw:بِ/PREP gloss:with prc1:bi_prep d3tok:بِ+_
ل\tP-preposition\tdiac:لِ bw:لِ/PREP gloss:for prc1:li_prep d3tok:لِ+_
ال\tP-article\tdiac:ال bw:ال/DET gloss:the prc0:Al_det stt:d d3tok:ال+_
وال\tP-article\tdiac:وَال bw:وَ/CONJ+ال/DET gloss:and_+_the prc2:wa_conj prc0:Al_det stt:d d3tok:وَ+_ال+_
بال\tP-article\tdiac:بِال bw:بِ/PREP+ال/DET gloss:with_+_the prc1:bi_prep prc0:Al_det stt:d d3tok:بِ+_ال+_
ي\tP-person\tdiac:يَ bw:يَ/IV3MS gloss:he d3tok:يَ
سي\tP-person\tdiac:سَيَ bw:سَ/FUT_PART+يَ/IV3MS gloss:will_+_he prc1:sa_fut mod:i d3tok:سَ+_يَ
فسي\tP-person\tdiac:فَسَيَ bw:فَ/CONJ+سَ/FUT_PART+يَ/IV3MS gloss:so_+_will_+_he prc2:fa_conj prc1:sa_fut mod:i d3tok:فَ+_سَ+_يَ
ت\tP-person\tdiac:تَ bw:تَ/IV2MS gloss:you per:2 d3tok:تَ
ت\tP-person\tdiac:تَ bw:تَ/IV3FS gloss:she per:3 gen:f d3tok:تَ
وت\tP-person\tdiac:وَتَ bw:وَ/CONJ+تَ/IV2MS gloss:and_+_you prc2:wa_conj per:2 d3tok:وَ+_تَ
";

const SUFFIXES: &str = "\
\tS-none\t
ها\tS-possessive\tdiac:ها bw:ها/POSS_PRON_3FS gloss:her stt:c enc0:3fs_poss d3tok:_+ها
ها\tS-perfect-object\tdiac:ها bw:ها/PVSUFF_DO:3FS gloss:her enc0:3fs_dobj d3tok:_+ها
ها\tS-imperfect-object\tdiac:ها bw:ها/IVSUFF_DO:3FS gloss:her enc0:3fs_dobj d3tok:_+ها
ون\tS-they\tdiac:ُونَ bw:ُونَ/IVSUFF_SUBJ:MP_MOOD:I gloss:they mod:i num:p form_num:p d3tok:ُونَ
ونها\tS-they\tdiac:ُونَها bw:ُونَ/IVSUFF_SUBJ:MP_MOOD:I+ها/IVSUFF_DO:3FS gloss:they_+_her mod:i num:p form_num:p enc0:3fs_dobj d3tok:ُونَ_+ها
ي\tS-you\tdiac:ِي bw:ِي/IVSUFF_SUBJ:2FS_MOOD:SJ gloss:you gen:f d3tok:ِي
ا\tS-indefinite\tdiac:اً bw:اً/CASE_INDEF_ACC gloss:a_certain cas:a d3tok:اً
";

/// The stems with the features that are their own; `common_features` has the others.
const STEMS: &str = "\
كتاب\tnoun\tdiac:كِتاب lex:كِتاب_1 root:ك.ت.ب pattern:1ِ2ا3 gloss:book pos_lex_logprob:-3.9
كتب\tplural\tdiac:كُتُب lex:كِتاب_1 root:ك.ت.ب pattern:1ُ2ُ3 gloss:books pos_lex_logprob:-3.9
كتب\tperfect\tdiac:كَتَب lex:كَتَب-u_1 root:ك.ت.ب pattern:1َ2َ3 gloss:wrote pos_lex_logprob:-4.2
كتب\tpassive\tdiac:كُتِب lex:كَتَب-u_1 root:ك.ت.ب pattern:1ُ2ِ3 gloss:be_written pos_lex_logprob:-4.2
كتب\timperfect\tdiac:كْتُب lex:كَتَب-u_1 root:ك.ت.ب pattern:1ْ2ُ3 gloss:write pos_lex_logprob:-4.2
مكتبه\tfeminine\tdiac:مَكْتَبَة lex:مَكْتَبَة_1 root:ك.ت.ب pattern:مَ1ْ2َ3َة gloss:library pos_lex_logprob:-4.7
طلاب\tplural\tdiac:طُلّاب lex:طالِب_1 root:ط.ل.ب pattern:1ُ2ّا3 gloss:students pos_lex_logprob:-4.4
طالب\tnoun\tdiac:طالِب lex:طالِب_1 root:ط.ل.ب pattern:1ا2ِ3 gloss:student pos_lex_logprob:-4.4
شمس\tfeminine\tdiac:شَمْس lex:شَمْس_1 root:ش.م.س pattern:1َ2ْ3 gloss:sun pos_lex_logprob:-4.6
هذا\tdemonstrative\tdiac:هٰذا lex:هٰذا_1 root:NTWS pattern:هٰذا gloss:this pos_lex_logprob:-2.2
داوود\tname\tdiac:داوُود lex:داوُود_1 root:NTWS pattern:داوُود gloss:David pos_lex_logprob:-4.9
امر\tnoun\tdiac:أَمْر lex:أَمْر_1 root:#.م.ر pattern:أَ2ْ3 gloss:matter pos_lex_logprob:-3.8
امر\tnoun\tdiac:أَمْر lex:أَمْر_2 root:#.م.ر pattern:أَ2ْ3 gloss:order pos_lex_logprob:-4.1
علم\tnoun\tdiac:عَلَم lex:عَلَم_1 root:ع.ل.م pattern:1َ2َ3 gloss:flag pos_lex_logprob:-5.1
علم\tnoun\tdiac:عِلْم lex:عِلْم_1 root:ع.ل.م pattern:1ِ2ْ3 gloss:science pos_lex_logprob:-4.0
علم\tperfect\tdiac:عَلِم lex:عَلِم-a_1 root:ع.ل.م pattern:1َ2ِ3 gloss:knew pos_lex_logprob:-4.5
ان\tpseudo-verb\tdiac:إِنَّ lex:إِنَّ_1 root:#.ن.ن pattern:إِ2ّ gloss:indeed pos_lex_logprob:-2.7
ان\tconjunction\tdiac:أَنَّ lex:أَنَّ_1 root:#.ن.ن pattern:أَ2ّ gloss:that pos_lex_logprob:-2.1
الي\tpreposition\tdiac:إِلَى lex:إِلَى_1 root:#.ل.# pattern:إِ2َى gloss:to pos_lex_logprob:-2.0
ليس\tperfect\tdiac:لَيْس lex:لَيْسَ_1 root:ل.#.س pattern:1َيْ3 gloss:be_not
قال\tperfect\tdiac:قال lex:قال-u_1 root:ق.#.ل pattern:1ا3 gloss:said pos_lex_logprob:-2.3
قول\timperfect\tdiac:قُول lex:قال-u_1 root:ق.#.ل pattern:1ُو3 gloss:say pos_lex_logprob:-2.3
باع\tperfect\tdiac:باع lex:باع-i_1 root:ب.#.ع pattern:1ا3 gloss:sold pos_lex_logprob:-4.8
بيع\timperfect\tdiac:بِيع lex:باع-i_1 root:ب.#.ع pattern:1ِي3 gloss:sell pos_lex_logprob:-4.8
باع\tnoun\tdiac:باع lex:باع_1 root:ب.#.ع pattern:1ا3 gloss:fathom pos_lex_logprob:-5.9
ابواع\tplural\tdiac:أَبْواع lex:باع_1 root:ب.#.ع pattern:أَ1ْوا3 gloss:fathoms pos_lex_logprob:-5.9
جاء\tperfect\tdiac:جاء lex:جاء_1 root:ج.#.# pattern:1اء gloss:came pos_lex_logprob:-3.2
استطاع\tperfect\tdiac:ٱِسْتَطاع lex:ٱِسْتَطاع_1 root:ط.#.ع pattern:ٱِسْتَ1ا3 gloss:could pos_lex_logprob:-3.7
تلفاز\tnoun\tdiac:تِلْفاز lex:تِلْفاز_1 root:NTWS pattern:تِلْفاز gloss:television pos_lex_logprob:-5.0
";

/// The categories of prefix and stem, of stem and suffix, and of prefix and suffix that can stand
/// together.
const TABLE_AB: &str = "\
P-any noun
P-any plural
P-any feminine
P-any perfect
P-any passive
P-any preposition
P-any conjunction
P-any pseudo-verb
P-any demonstrative
P-any adverb
P-any name
P-preposition noun
P-preposition plural
P-preposition feminine
P-article noun
P-article plural
P-article feminine
P-person imperfect
";

const TABLE_BC: &str = "\
noun S-none
noun S-possessive
noun S-indefinite
plural S-none
plural S-possessive
feminine S-none
perfect S-none
perfect S-perfect-object
passive S-none
imperfect S-none
imperfect S-imperfect-object
imperfect S-they
imperfect S-you
preposition S-none
conjunction S-none
pseudo-verb S-none
demonstrative S-none
adverb S-none
name S-none
";

const TABLE_AC: &str = "\
P-any S-none
P-any S-possessive
P-any S-perfect-object
P-any S-indefinite
P-preposition S-none
P-preposition S-possessive
P-article S-none
P-person S-none
P-person S-imperfect-object
P-person S-they
P-person S-you
";

/// What all stems of a category have in common: the tag behind the stem in `bw`, and the features.
fn common_features(cat: &str) -> (&'static str, String) {
    let nominal = |pos, gen, num| {
        format!(
            "pos:{pos} prc0:0 per:na asp:na vox:na mod:na gen:- num:- stt:i cas:u \
             form_gen:{gen} form_num:{num} rat:i"
        )
    };
    let verb = |asp, vox| {
        format!(
            "pos:verb prc0:0 per:3 asp:{asp} vox:{vox} mod:i gen:m num:s stt:na cas:na \
             form_gen:m form_num:s rat:n"
        )
    };
    let particle = |pos| {
        format!(
            "pos:{pos} prc0:na per:na asp:na vox:na mod:na gen:na num:na stt:na cas:na \
             form_gen:na form_num:na rat:na"
        )
    };
    match cat {
        "noun" => ("NOUN", nominal("noun", "m", "s")),
        "plural" => ("NOUN", nominal("noun", "m", "p")),
        "feminine" => ("NOUN", nominal("noun", "f", "s")),
        "name" => ("NOUN_PROP", nominal("noun_prop", "m", "s")),
        "perfect" => ("PV", verb("p", "a")),
        "passive" => ("PV_PASS", verb("p", "p")),
        "imperfect" => ("IV", verb("i", "a")),
        "preposition" => ("PREP", particle("prep")),
        "conjunction" => ("SUB_CONJ", particle("conj_sub")),
        "pseudo-verb" => ("PSEUDO_VERB", particle("verb_pseudo")),
        "demonstrative" => ("DEM_PRON_MS", particle("pron_dem")),
        "adverb" => ("ADV", particle("adv")),
        _ => panic!("no stem category {cat}"),
    }
}

/// A morphology database with a few words, as text. The words are real, but all lines were written
/// by hand for these tests; with the real database they have only the format in common.
pub fn mini_db() -> String {
    mini_db_with("")
}

/// The same with more stems. They are written like those above.
pub fn mini_db_with(stems: &str) -> String {
    let stems = STEMS.lines().chain(stems.lines()).map(|line| {
        let cat = line.split('\t').nth(1).unwrap();
        let (_, diac) = line.split_once("diac:").unwrap();
        let (diac, _) = diac.split_once(' ').unwrap();
        let (tag, features) = common_features(cat);
        format!(
            "{line} bw:{diac}/{tag} d3tok:{diac} prc3:0 prc2:0 prc1:0 enc0:0 source:lex {features}\n"
        )
    });
    // The first five sections describe the features. The program has no use for them.
    [
        "###DEFINES###\nDEFINE pos pos:noun pos:verb pos:prep\n",
        "###DEFAULTS###\nDEFAULT pos:noun prc3:0 prc2:0\n",
        "###ORDER###\nORDER diac lex gloss pos\n",
        "###TOKENIZATIONS###\nTOKENIZATION d3tok\n",
        "###STEMBACKOFF###\nSTEMBACKOFF ALL noun\n",
        "###PREFIXES###\n",
        PREFIXES,
        "###SUFFIXES###\n",
        SUFFIXES,
        "###STEMS###\n",
        &stems.collect::<String>(),
        "###TABLE AB###\n",
        TABLE_AB,
        "###TABLE BC###\n",
        TABLE_BC,
        "###TABLE AC###\n",
        TABLE_AC,
    ]
    .concat()
}

/// The data folder with the real morphology database. Its path is absolute, because a test makes a
/// symbolic link to a file in it from a folder of its own, where a relative path would lead nowhere.
pub fn real_data() -> Option<PathBuf> {
    let folder: PathBuf = match std::env::var_os("MUJAM_TEST_DATA") {
        Some(folder) => folder.into(),
        None => std::env::home_dir()?.join(".local/share/mujam"),
    };
    // An empty path has no absolute form. It names no folder either, so there is no data.
    std::path::absolute(folder).ok()
}
