//! What the app remembers: the presets and the last operation.

use crate::formats::Filter;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Everything that has to be chosen for a move.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Job {
    pub source: PathBuf,
    pub destination: PathBuf,
    /// Written next to the folders, as "extension" was before there were words.
    #[serde(flatten)]
    pub filter: Filter,
}

impl Job {
    /// "Camera → Videos". When the two folders have the same name, their parents tell them apart.
    pub fn route(&self) -> String {
        let (mut a, mut b) = (folder_name(&self.source), folder_name(&self.destination));
        if a == b {
            let with_parent = |p: &Path, name: String| match p.parent().and_then(Path::file_name) {
                Some(parent) => Path::new(parent).join(&name).to_string_lossy().into_owned(),
                None => p.to_string_lossy().into_owned(),
            };
            (a, b) = (with_parent(&self.source, a), with_parent(&self.destination, b));
        }
        format!("{a} → {b}")
    }
}

/// The last part of a path, or all of it for "D:\" and "/".
pub fn folder_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    #[serde(flatten)]
    pub job: Job,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub presets: Vec<Preset>,
    pub last: Option<Job>,
    /// The new version whose notice was put off: from then on only the button tells of it.
    pub skipped: Option<String>,
    /// None in the tests: nothing is written.
    #[serde(skip)]
    pub file: Option<PathBuf>,
}

impl Store {
    pub fn load() -> Self {
        dirs::config_dir().map_or_else(Self::default, |d| Self::load_from(d.join("mass-move").join("presets.json")))
    }

    pub fn load_from(file: PathBuf) -> Self {
        let mut store = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                // Not readable: keep it aside instead of writing over the person's presets.
                eprintln!("{}: {e}", file.display());
                let _ = fs::rename(&file, file.with_extension("broken.json"));
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        store.file = Some(file);
        store
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else { return Ok(()) };
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = file.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, file)
    }

    pub fn named(&self, name: &str) -> Option<usize> {
        self.presets.iter().position(|p| p.name.to_lowercase() == name.to_lowercase())
    }

    /// Adds a preset, or replaces the one with the same name.
    pub fn put(&mut self, preset: Preset) {
        match self.named(&preset.name) {
            Some(i) => self.presets[i] = preset,
            None => self.presets.push(preset),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(a: &str, b: &str) -> Job {
        Job { source: a.into(), destination: b.into(), filter: Filter { extension: Some("mp4".into()), ..Default::default() } }
    }

    #[test]
    fn presets_and_last_operation_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("new").join("presets.json");
        let mut s = Store::load_from(file.clone());
        assert_eq!(s.presets.len(), 0);
        s.put(Preset { name: "Camera".into(), job: job("/a", "/b") });
        s.put(Preset { name: "camera".into(), job: job("/a", "/c") });
        s.last = Some(job("/x", "/y"));
        s.save().unwrap();
        let back = Store::load_from(file);
        assert_eq!(back, s);
        assert_eq!(back.presets.len(), 1);
        assert_eq!(back.presets[0].job.destination, PathBuf::from("/c"));
    }

    #[test]
    fn presets_of_the_first_versions_are_understood() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("presets.json");
        let old = r#"{"presets": [{"name": "Camera", "source": "/a", "destination": "/b", "extension": "mp4"}],
            "last": {"source": "/x", "destination": "/y", "extension": "mp4"}, "skipped": null}"#;
        fs::write(&file, old).unwrap();
        let mut s = Store::load_from(file.clone());
        assert_eq!(s.presets, [Preset { name: "Camera".into(), job: job("/a", "/b") }]);
        assert_eq!(s.last, Some(job("/x", "/y")));
        s.presets[0].job.filter = Filter { extension: None, word: "ricevuta".into(), case_sensitive: true };
        s.save().unwrap();
        assert_eq!(Store::load_from(file), s);
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("presets.json");
        fs::write(&file, "{ not json").unwrap();
        assert!(Store::load_from(file.clone()).presets.is_empty());
        assert_eq!(fs::read_to_string(dir.path().join("presets.broken.json")).unwrap(), "{ not json");
    }

    #[test]
    fn routes_tell_folders_apart() {
        assert_eq!(job("/d/Images", "/d/Videos").route(), "Images → Videos");
        let same = job("/d/Images/Camera", "/d/Videos/Camera").route();
        assert_eq!(same.replace('\\', "/"), "Images/Camera → Videos/Camera");
        assert_eq!(job("/", "/d/Videos").route(), "/ → Videos");
    }
}
