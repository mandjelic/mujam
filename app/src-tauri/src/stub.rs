use arabic::{headwords::Headwords, resolve::Word};
use std::path::{Path, PathBuf};
#[derive(Clone)]
pub struct Entry {
    pub dictionary: String,
    pub headword: String,
    pub html: String,
    pub matches: bool,
}
#[derive(Clone)]
pub struct Dictionary {
    pub id: String,
    pub name: String,
    pub format: String,
    pub entries: usize,
    pub enabled: bool,
    pub error: Option<String>,
}
pub struct Library {
    pub list: Vec<Dictionary>,
    pub folders: Vec<PathBuf>,
}
pub struct Resource {
    pub bytes: Vec<u8>,
    pub mime: String,
}
impl Library {
    pub fn open(_d: &Path) -> Result<Library, String> {
        Ok(Library {
            folders: vec!["/home/you/dictionaries".into()],
            list: ["Hans Wehr", "Lane's Lexicon"]
                .iter()
                .enumerate()
                .map(|(i, n)| Dictionary {
                    id: format!("d{i}"),
                    name: (*n).into(),
                    format: "StarDict".into(),
                    entries: 1234,
                    enabled: true,
                    error: None,
                })
                .collect(),
        })
    }
    pub fn headwords(&self) -> Headwords {
        Headwords::of(&[&["كتاب", "طالب", "طلب", "كتب", "مكتبة", "ذهب", "إلى"]])
    }
    pub fn list(&self) -> &[Dictionary] {
        &self.list
    }
    pub fn lookup(&self, w: &Word, r: usize) -> Vec<Entry> {
        self.search(&w.analyzed.readings[r].lemma)
    }
    pub fn search(&self, t: &str) -> Vec<Entry> {
        let mut v = vec![];
        for d in &self.list {
            for m in [true, false] {
                v.push(Entry{dictionary:d.id.clone(),headword:t.into(),matches:m,html:format!("<script>parent.document.body.style.background='red'</script><div onclick=\"parent.document.body.style.background='red'\"><b>{t}</b> <i>noun</i><p>one who <a id=l href=\"mujam://lookup/طلب\">seeks</a>; student <a id=s href=\"mujam://sound/d0/a.wav\">sound</a> <img onerror=\"parent.document.body.style.background='red'\" src=\"mujam://res/d0/a.png\" width=32><img onerror=\"parent.document.body.style.background='red'\" src=\"mujam://res/d0/none\"></p></div>")})
            }
        }
        v
    }
    pub fn resource(&self, _i: &str, p: &str) -> Option<Resource> {
        if p.ends_with("png") {
            Some(Resource {
                bytes: include_bytes!("../icons/32x32.png").to_vec(),
                mime: "image/png".into(),
            })
        } else if p.ends_with("wav") {
            Some(Resource {
                bytes: std::fs::read("/tmp/beep.wav").unwrap(),
                mime: "audio/wav".into(),
            })
        } else {
            None
        }
    }
}
