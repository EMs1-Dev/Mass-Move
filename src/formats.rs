//! The file types offered in the window, and how a file name is matched.

use crate::{icons, lang::tr};
use icu_normalizer::ComposingNormalizerBorrowed;
use serde::{Deserialize, Serialize};

/// Which files to move: those of one type, those with a word in the name, or both together.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Filter {
    /// Without the dot, in lower case. None for every type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension: Option<String>,
    /// Looked for anywhere in the name. Empty for every name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub word: String,
    /// Whether "Receipt" and "receipt" are different words.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub case_sensitive: bool,
}

impl Filter {
    /// A filter that asks for nothing matches nothing, so that a whole folder is never moved by mistake.
    pub fn matches(&self, name: &str) -> bool {
        (self.extension.is_some() || !self.word.is_empty())
            && self.extension.as_deref().is_none_or(|e| split(name, e).is_some())
            && (self.word.is_empty() || self.comparable(name).contains(&self.comparable(&self.word)))
    }

    /// An accented letter may be written as one character or, by a Mac, as two: here they become the same.
    fn comparable(&self, s: &str) -> String {
        let s = ComposingNormalizerBorrowed::new_nfc().normalize(s);
        if self.case_sensitive { s.into_owned() } else { s.chars().flat_map(char::to_lowercase).collect() }
    }

    /// Where the number goes in a name that is already taken: "clip" and ".mp4".
    pub fn parts<'a>(&self, name: &'a str) -> (&'a str, &'a str) {
        self.extension.as_deref().and_then(|e| split(name, e)).unwrap_or_else(|| ending(name))
    }

    /// ".jpg / .jpeg con «mare»"
    pub fn shown(&self) -> String {
        self.with_word(self.extension.as_deref().map(shown))
    }

    /// ".jpg con «mare»"
    pub fn short(&self) -> String {
        self.with_word(self.extension.as_ref().map(|e| format!(".{e}")))
    }

    fn with_word(&self, ext: Option<String>) -> String {
        let word = (!self.word.is_empty()).then(|| format!("{}{}{}", tr("con «", "with “"), self.word, tr("»", "”")));
        ext.into_iter().chain(word).collect::<Vec<_>>().join(" ")
    }

    /// "JPG mare", to begin the name of a preset.
    pub fn title(&self) -> String {
        let ext = self.extension.as_ref().map(|e| e.to_uppercase());
        ext.into_iter().chain((!self.word.is_empty()).then(|| self.word.clone())).collect::<Vec<_>>().join(" ")
    }
}

pub struct Group {
    pub glyph: &'static str,
    pub name: &'static str,
    pub formats: &'static [&'static str],
}

pub fn groups() -> [Group; 5] {
    [
        Group { glyph: icons::MOVIE, name: tr("Video", "Video"), formats: &["mp4", "mov", "mkv", "avi", "webm", "wmv", "m4v"] },
        Group { glyph: icons::IMAGE, name: tr("Immagini", "Images"), formats: &["jpg", "png", "heic", "webp", "gif", "tiff", "dng"] },
        Group { glyph: icons::MUSIC_NOTE, name: tr("Audio", "Audio"), formats: &["mp3", "wav", "flac", "m4a", "aac", "ogg"] },
        Group { glyph: icons::DESCRIPTION, name: tr("Documenti", "Documents"), formats: &["pdf", "docx", "xlsx", "pptx", "txt", "csv"] },
        Group { glyph: icons::FOLDER_ZIP, name: tr("Archivi", "Archives"), formats: &["zip", "rar", "7z", "tar", "gz", "iso"] },
    ]
}

/// Two spellings of the same format.
const SAME: [&[&str]; 3] = [&["jpg", "jpeg"], &["tiff", "tif"], &["mpg", "mpeg"]];

pub fn is_listed(ext: &str) -> bool {
    groups().iter().any(|g| g.formats.contains(&ext))
}

/// Every extension that counts as `ext`: ".jpg" also finds ".jpeg".
pub fn spellings(ext: &str) -> Vec<&str> {
    SAME.iter().find(|s| s.contains(&ext)).map_or_else(|| vec![ext], |s| s.to_vec())
}

/// ".jpg / .jpeg"
pub fn shown(ext: &str) -> String {
    spellings(ext).iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" / ")
}

/// Turns what the person typed ("*.MP4", ".mp4", "mp4") into "mp4". None when it cannot be an extension.
pub fn clean(typed: &str) -> Option<String> {
    let t = typed.trim();
    let t = t.strip_prefix('*').unwrap_or(t).trim_start_matches('.').to_lowercase();
    let bad = |c: char| c.is_control() || c.is_whitespace() || "/\\:*?\"<>|,;".contains(c);
    (!t.is_empty() && !t.ends_with('.') && !t.contains(bad)).then_some(t)
}

/// Splits "Holiday.MP4" into ("Holiday", ".MP4") when it is of type `ext`, whatever the case.
pub fn split<'a>(name: &'a str, ext: &str) -> Option<(&'a str, &'a str)> {
    spellings(ext).into_iter().find_map(|e| {
        // Compared from the end, one letter at a time, so that accents never cut a letter in half.
        let mut at = name.len();
        let mut letters = name.char_indices().rev();
        for want in e.chars().rev() {
            let (i, have) = letters.next()?;
            if !have.to_lowercase().eq(want.to_lowercase()) {
                return None;
            }
            at = i;
        }
        let (stem, dot) = (name.get(..at)?.strip_suffix('.')?, at - 1);
        (!stem.is_empty()).then(|| (stem, &name[dot..]))
    })
}

/// Splits a name of any type: "clip.mp4", "backup.tar.gz". What follows the last dot
/// is not an extension when it has spaces: "Invoice no.12 paid".
fn ending(name: &str) -> (&str, &str) {
    let Some(dot) = name.rfind('.').filter(|&i| i > 0) else { return (name, "") };
    let ext = &name[dot + 1..];
    if ext.is_empty() || ext.contains(char::is_whitespace) {
        return (name, "");
    }
    let dot = split(&name[..dot], "tar").map_or(dot, |(stem, _)| stem.len());
    name.split_at(dot)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(ext: &str, word: &str, case_sensitive: bool) -> Filter {
        Filter { extension: (!ext.is_empty()).then(|| ext.into()), word: word.into(), case_sensitive }
    }

    #[test]
    fn files_are_chosen_by_type_by_word_or_by_both() {
        let names = ["ricevuta.pdf", "La mia Ricevuta 3.PDF", "RICEVUTA.jpg", "altro.pdf", "ricevuta"];
        let chosen = |f: Filter| names.iter().copied().filter(|n| f.matches(n)).collect::<Vec<_>>();
        assert_eq!(chosen(filter("pdf", "", false)), ["ricevuta.pdf", "La mia Ricevuta 3.PDF", "altro.pdf"]);
        assert_eq!(chosen(filter("", "Ricevuta", false)), ["ricevuta.pdf", "La mia Ricevuta 3.PDF", "RICEVUTA.jpg", "ricevuta"]);
        assert_eq!(chosen(filter("", "Ricevuta", true)), ["La mia Ricevuta 3.PDF"]);
        assert_eq!(chosen(filter("pdf", "ricevuta", false)), ["ricevuta.pdf", "La mia Ricevuta 3.PDF"]);
        assert_eq!(chosen(filter("pdf", "ricevuta", true)), ["ricevuta.pdf"]);
        assert!(chosen(Filter::default()).is_empty());
    }

    #[test]
    fn accents_match_however_they_are_written() {
        assert!(filter("", "PERCHÉ", false).matches("perche\u{301}.txt"));
        assert!(filter("", "perche\u{301}", true).matches("perché.txt"));
        assert!(!filter("", "perche", false).matches("perché.txt"));
    }

    #[test]
    fn numbers_go_before_the_ending() {
        for (name, want) in [
            ("clip.mp4", ("clip", ".mp4")),
            ("backup.TAR.gz", ("backup", ".TAR.gz")),
            ("tar.gz", ("tar", ".gz")),
            ("Fattura n.12 pagata", ("Fattura n.12 pagata", "")),
            ("LEGGIMI", ("LEGGIMI", "")),
            ("fine.", ("fine.", "")),
        ] {
            assert_eq!(filter("", "x", false).parts(name), want);
        }
    }

    #[test]
    fn filters_are_told_in_words() {
        assert_eq!(filter("jpg", "mare", false).shown(), ".jpg / .jpeg con «mare»");
        assert_eq!(filter("jpg", "", false).short(), ".jpg");
        assert_eq!(filter("", "mare", false).short(), "con «mare»");
        assert_eq!(filter("jpg", "mare", false).title(), "JPG mare");
    }

    #[test]
    fn typed_extensions_are_cleaned() {
        for (typed, want) in [("mp4", "mp4"), (".MP4", "mp4"), (" *.Mp4 ", "mp4"), ("tar.gz", "tar.gz"), ("..gcode", "gcode")] {
            assert_eq!(clean(typed).as_deref(), Some(want), "{typed}");
        }
        for typed in ["", ".", "*", "*.*", "a/b", "mp 4", "mp4,mkv", "mp4."] {
            assert_eq!(clean(typed), None, "{typed}");
        }
    }

    #[test]
    fn names_are_matched_by_their_ending() {
        assert_eq!(split("Clip.MP4", "mp4"), Some(("Clip", ".MP4")));
        assert_eq!(split("a.b.jpeg", "jpg"), Some(("a.b", ".jpeg")));
        assert_eq!(split("backup.tar.gz", "tar.gz"), Some(("backup", ".tar.gz")));
        assert_eq!(split("perché.txt", "txt"), Some(("perché", ".txt")));
        for name in ["mp4", ".mp4", "clipmp4", "clip.mp4.part", "clip.amp4", "è"] {
            assert_eq!(split(name, "mp4"), None, "{name}");
        }
    }

    #[test]
    fn listed_formats_are_already_clean() {
        for g in groups() {
            for f in g.formats {
                assert_eq!(clean(f).as_deref(), Some(*f));
            }
        }
    }
}
