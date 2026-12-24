//! The file types offered in the window, and how a file name is matched.

use crate::{icons, lang::tr};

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

#[cfg(test)]
mod tests {
    use super::*;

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
