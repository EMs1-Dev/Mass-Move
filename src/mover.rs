//! Finding the files and moving them. Nothing here ever replaces an existing
//! file: a name that is already taken gets a number, "clip (1).mp4".

use crate::formats::Filter;
use std::{
    collections::HashSet,
    ffi::OsString,
    fs::{self, File, FileTimes},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use walkdir::{DirEntry, WalkDir};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    NoSource,
    NoDestination,
    SameFolder,
}

#[derive(Default, Debug)]
pub struct Found {
    /// Each file with its size.
    pub files: Vec<(PathBuf, u64)>,
    pub bytes: u64,
    /// How many different folders the files are in.
    pub folders: usize,
    /// Folders that could not be opened.
    pub unreadable: usize,
}

#[derive(Default, Clone, Debug)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub bytes: u64,
    pub total_bytes: u64,
    pub name: String,
}

#[derive(Default, Debug)]
pub struct Report {
    pub moved: usize,
    /// How many of them got a number because their name was taken.
    pub renamed: usize,
    pub failed: Vec<(PathBuf, String)>,
    /// Files that were not reached: stopped by the person, or the disk was full.
    pub left: usize,
    pub stopped: bool,
    pub disk_full: bool,
    pub unreadable: usize,
}

/// Hidden files and folders are left alone, so the trash and the insides of other programs are never touched.
fn hidden(e: &DirEntry) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if e.metadata().is_ok_and(|m| m.file_attributes() & 0x2 != 0) {
            return true;
        }
    }
    e.file_name().as_encoded_bytes().starts_with(b".")
}

/// Lists the files that `filter` wants in `source` and everything below it. What is already in
/// `destination` is left out, also when that folder is inside the source.
/// None when `cancel` was set meanwhile.
pub fn scan(source: &Path, destination: Option<&Path>, filter: &Filter, cancel: &AtomicBool) -> Option<Result<Found, Problem>> {
    if !source.is_dir() {
        return Some(Err(Problem::NoSource));
    }
    let mut skip = None;
    if let Some(d) = destination {
        if !d.is_dir() {
            return Some(Err(Problem::NoDestination));
        }
        if let (Ok(s), Ok(d)) = (source.canonicalize(), d.canonicalize()) {
            if s == d {
                return Some(Err(Problem::SameFolder));
            }
            skip = d.strip_prefix(&s).ok().map(|inside| source.join(inside));
        }
    }

    let mut found = Found::default();
    let mut folders = HashSet::new();
    let walk = WalkDir::new(source).sort_by_file_name().into_iter();
    for entry in walk.filter_entry(|e| e.depth() == 0 || !(hidden(e) || (e.file_type().is_dir() && skip.as_deref() == Some(e.path())))) {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let Ok(entry) = entry else {
            found.unreadable += 1;
            continue;
        };
        // Links are not files: moving them would break them.
        if !entry.file_type().is_file() || !filter.matches(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let size = entry.metadata().map_or(0, |m| m.len());
        found.bytes += size;
        if let Some(dir) = entry.path().parent()
            && !folders.contains(dir)
        {
            folders.insert(dir.to_owned());
        }
        found.files.push((entry.into_path(), size));
    }
    found.folders = folders.len();
    Some(Ok(found))
}

/// Moves everything `scan` finds, telling `on` how it goes.
pub fn run(source: &Path, destination: &Path, filter: &Filter, cancel: &AtomicBool, mut on: impl FnMut(&Progress)) -> Result<Report, Problem> {
    let mut report = Report::default();
    let Some(found) = scan(source, Some(destination), filter, cancel) else {
        report.stopped = true;
        return Ok(report);
    };
    let found = found?;
    report.unreadable = found.unreadable;
    let mut p = Progress { total: found.files.len(), total_bytes: found.bytes, ..Default::default() };

    for (file, size) in &found.files {
        if cancel.load(Ordering::Relaxed) {
            report.stopped = true;
            break;
        }
        p.name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        on(&p);
        let before = p.bytes;
        let result = move_file(file, destination, filter, cancel, &mut |n| {
            p.bytes += n;
            on(&p);
        });
        p.bytes = before + size;
        match result {
            Ok(renamed) => {
                report.moved += 1;
                report.renamed += usize::from(renamed);
            }
            Err(e) if e.kind() == ErrorKind::Interrupted && cancel.load(Ordering::Relaxed) => {
                report.stopped = true;
                break;
            }
            Err(e) => {
                let full = e.kind() == ErrorKind::StorageFull;
                report.failed.push((file.clone(), e.to_string()));
                if full {
                    report.disk_full = true;
                    break;
                }
            }
        }
        p.done += 1;
    }
    on(&p);
    report.left = found.files.len() - report.moved - report.failed.len();
    Ok(report)
}

/// Takes a free name in `dir` by creating an empty file there. True when it had to be numbered.
fn reserve(dir: &Path, file: &Path, filter: &Filter) -> io::Result<(PathBuf, bool)> {
    let name = file.file_name().ok_or(ErrorKind::InvalidInput)?;
    for n in 0u32.. {
        let numbered: OsString = if n == 0 {
            name.to_owned()
        } else {
            let text = name.to_string_lossy();
            let (stem, dot_ext) = filter.parts(&text);
            format!("{stem} ({n}){dot_ext}").into()
        };
        let target = dir.join(numbered);
        if target.symlink_metadata().is_ok() {
            continue;
        }
        match File::create_new(&target) {
            Ok(_) => return Ok((target, n > 0)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

fn move_file(file: &Path, dir: &Path, filter: &Filter, cancel: &AtomicBool, copied: &mut dyn FnMut(u64)) -> io::Result<bool> {
    // The file may have gone since it was found: then leave no trace of it.
    file.symlink_metadata()?;
    let (target, renamed) = reserve(dir, file, filter)?;
    let result = match fs::rename(file, &target) {
        Err(e) if e.kind() == ErrorKind::CrossesDevices => copy_over(file, &target, cancel, copied),
        other => other,
    };
    if result.is_err() {
        // A network disk may report an error for something it did. Never delete the only copy left.
        let gone = file.symlink_metadata().is_err_and(|e| e.kind() == ErrorKind::NotFound);
        if gone && target.metadata().is_ok_and(|m| m.len() > 0) {
            return Ok(renamed);
        }
        let _ = fs::remove_file(&target);
    }
    result.map(|()| renamed)
}

/// Another disk: copy, make sure it is written, and only then delete the original.
/// `target` is the empty file made by `reserve`; it is replaced when the copy is complete.
fn copy_over(file: &Path, target: &Path, cancel: &AtomicBool, copied: &mut dyn FnMut(u64)) -> io::Result<()> {
    let dir = target.parent().ok_or(ErrorKind::InvalidInput)?;
    let (part, out) = part_file(dir)?;
    let result = copy_into(file, out, &part, cancel, copied).and_then(|()| fs::rename(&part, target));
    if let Err(e) = result {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    // If the original cannot be deleted the caller removes the copy, so that there are never two.
    fs::remove_file(file)
}

fn part_file(dir: &Path) -> io::Result<(PathBuf, File)> {
    let mut n = 0u32;
    loop {
        let path = dir.join(format!(".mass-move-{}-{n}.part", std::process::id()));
        match File::create_new(&path) {
            Ok(f) => return Ok((path, f)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    }
}

fn copy_into(file: &Path, mut out: File, part: &Path, cancel: &AtomicBool, copied: &mut dyn FnMut(u64)) -> io::Result<()> {
    let mut input = File::open(file)?;
    let meta = input.metadata()?;
    let mut buffer = vec![0; 1 << 20];
    let mut written = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(ErrorKind::Interrupted.into());
        }
        let n = match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        out.write_all(&buffer[..n])?;
        written += n as u64;
        copied(n as u64);
    }
    if written != input.metadata()?.len() {
        return Err(io::Error::other("the file changed while it was being copied"));
    }

    // Photos and videos are sorted by date: keep it. Some disks cannot, and that is fine.
    let mut times = FileTimes::new();
    if let Ok(t) = meta.modified() {
        times = times.set_modified(t);
    }
    #[cfg(windows)]
    if let Ok(t) = meta.created() {
        use std::os::windows::fs::FileTimesExt;
        times = times.set_created(t);
    }
    let _ = out.set_times(times);
    out.sync_all()?;
    drop(out);
    let _ = fs::set_permissions(part, meta.permissions());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};
    use tempfile::TempDir;

    static GO: AtomicBool = AtomicBool::new(false);

    fn mp4() -> Filter {
        Filter { extension: Some("mp4".into()), ..Default::default() }
    }

    struct Place {
        _tmp: TempDir,
        from: PathBuf,
        to: PathBuf,
    }

    fn place(files: &[(&str, &str)]) -> Place {
        let tmp = tempfile::tempdir().unwrap();
        let (from, to) = (tmp.path().join("from"), tmp.path().join("to"));
        fs::create_dir_all(&from).unwrap();
        fs::create_dir_all(&to).unwrap();
        for (name, content) in files {
            put(&from.join(name), content);
        }
        Place { _tmp: tmp, from, to }
    }

    fn put(file: &Path, content: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, content).unwrap();
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    #[test]
    fn moves_one_type_from_every_subfolder() {
        let p = place(&[("a.mp4", "1"), ("x/b.MP4", "22"), ("x/y/z/c.mp4", "333"), ("x/photo.jpg", "4")]);
        let found = scan(&p.from, Some(&p.to), &mp4(), &GO).unwrap().unwrap();
        assert_eq!((found.files.len(), found.bytes, found.folders), (3, 6, 3));
        let mut last = Progress::default();
        let r = run(&p.from, &p.to, &mp4(), &GO, |p| last = p.clone()).unwrap();
        assert_eq!((r.moved, r.renamed, r.failed.len(), r.left), (3, 0, 0, 0));
        assert_eq!((last.done, last.total, last.bytes), (3, 3, 6));
        assert_eq!(names(&p.to), ["a.mp4", "b.MP4", "c.mp4"]);
        assert!(p.from.join("x/photo.jpg").exists());
        assert!(!p.from.join("a.mp4").exists());
    }

    #[test]
    fn never_replaces_a_file() {
        let p = place(&[("1/clip.mp4", "one"), ("2/clip.mp4", "two"), ("3/clip.mp4", "three")]);
        put(&p.to.join("clip.mp4"), "mine");
        fs::create_dir(p.to.join("clip (2).mp4")).unwrap();
        let r = run(&p.from, &p.to, &mp4(), &GO, |_| {}).unwrap();
        assert_eq!((r.moved, r.renamed), (3, 3));
        let read = |n: &str| fs::read_to_string(p.to.join(n)).unwrap();
        assert_eq!(read("clip.mp4"), "mine");
        assert_eq!(read("clip (1).mp4"), "one");
        assert_eq!(read("clip (3).mp4"), "two");
        assert_eq!(read("clip (4).mp4"), "three");
    }

    #[test]
    fn moves_by_word_whatever_the_type() {
        let p = place(&[("La Ricevuta.pdf", "1"), ("x/ricevuta.pdf", "2"), ("x/RICEVUTA", "3"), ("y/RICEVUTA", "4"), ("ricevute/altro.pdf", "5")]);
        put(&p.to.join("ricevuta.pdf"), "mine");
        let word = Filter { word: "ricevuta".into(), ..Default::default() };
        let exact = Filter { case_sensitive: true, ..word.clone() };
        assert_eq!(scan(&p.from, None, &exact, &GO).unwrap().unwrap().files.len(), 1);
        let r = run(&p.from, &p.to, &word, &GO, |_| {}).unwrap();
        assert_eq!((r.moved, r.failed.len()), (4, 0));
        assert_eq!(fs::read_to_string(p.to.join("ricevuta.pdf")).unwrap(), "mine");
        assert_eq!(fs::read_to_string(p.to.join("ricevuta (1).pdf")).unwrap(), "2");
        assert!(p.to.join("RICEVUTA (1)").exists());
        // The word counts in the names of the files, not in those of the folders.
        assert!(p.from.join("ricevute/altro.pdf").exists());
    }

    #[test]
    fn destination_inside_the_source_is_left_alone() {
        let p = place(&[("a.mp4", "1"), ("done/old.mp4", "2"), ("done/deep/older.mp4", "3")]);
        let to = p.from.join("done");
        let r = run(&p.from, &to, &mp4(), &GO, |_| {}).unwrap();
        assert_eq!(r.moved, 1);
        assert_eq!(names(&to), ["a.mp4", "deep", "old.mp4"]);
    }

    #[test]
    fn destination_above_the_source_works() {
        let p = place(&[("in/x/a.mp4", "1")]);
        assert_eq!(run(&p.from.join("in"), &p.from, &mp4(), &GO, |_| {}).unwrap().moved, 1);
        assert_eq!(names(&p.from), ["a.mp4", "in"]);
    }

    #[test]
    fn hidden_things_stay() {
        let p = place(&[(".Trash-1000/files/a.mp4", "1"), (".b.mp4", "2"), ("c.mp4", "3")]);
        assert_eq!(run(&p.from, &p.to, &mp4(), &GO, |_| {}).unwrap().moved, 1);
        assert_eq!(names(&p.to), ["c.mp4"]);
    }

    #[test]
    fn wrong_folders_are_reported() {
        let p = place(&[]);
        let none = p.from.join("none");
        let problem = |s: &Path, d: &Path| run(s, d, &mp4(), &GO, |_| {}).unwrap_err();
        assert_eq!(problem(&none, &p.to), Problem::NoSource);
        assert_eq!(problem(&p.from, &none), Problem::NoDestination);
        assert_eq!(problem(&p.from, &p.to.join("../from")), Problem::SameFolder);
        assert!(!none.exists());
    }

    #[test]
    fn stopping_leaves_the_rest() {
        let p = place(&[("a.mp4", "1"), ("b.mp4", "2"), ("c.mp4", "3")]);
        let stop = AtomicBool::new(false);
        let r = run(&p.from, &p.to, &mp4(), &stop, |p| stop.store(p.done == 1, Ordering::Relaxed)).unwrap();
        assert!(r.stopped);
        assert_eq!(r.moved + r.left, 3);
        assert_eq!(names(&p.from).len(), r.left);
        assert_eq!(names(&p.to).len(), r.moved);
    }

    #[test]
    fn copy_to_another_disk_keeps_content_and_date() {
        let p = place(&[("a.mp4", "")]);
        let (file, target) = (p.from.join("a.mp4"), p.to.join("a.mp4"));
        let content: Vec<u8> = (0..3_000_000u32).map(|i| i as u8).collect();
        fs::write(&file, &content).unwrap();
        let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
        File::options().write(true).open(&file).unwrap().set_modified(old).unwrap();
        File::create_new(&target).unwrap();
        let mut bytes = 0;
        copy_over(&file, &target, &GO, &mut |n| bytes += n).unwrap();
        assert_eq!(bytes, 3_000_000);
        assert!(fs::read(&target).unwrap() == content);
        assert_eq!(target.metadata().unwrap().modified().unwrap(), old);
        assert!(!file.exists());
        assert_eq!(names(&p.to), ["a.mp4"]);
    }

    #[test]
    fn a_stopped_copy_leaves_no_trace() {
        let p = place(&[("a.mp4", "")]);
        let file = p.from.join("a.mp4");
        fs::write(&file, vec![7; 3_000_000]).unwrap();
        let target = p.to.join("a.mp4");
        File::create_new(&target).unwrap();
        let stop = AtomicBool::new(false);
        let e = copy_over(&file, &target, &stop, &mut |_| stop.store(true, Ordering::Relaxed)).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::Interrupted);
        assert_eq!(names(&p.to), ["a.mp4"]); // the reserved name, which move_file removes
        assert_eq!(file.metadata().unwrap().len(), 3_000_000);
    }

    /// Really crosses two disks: /dev/shm is always one of its own.
    #[cfg(target_os = "linux")]
    #[test]
    fn moves_between_disks() {
        let Ok(shm) = tempfile::tempdir_in("/dev/shm") else { return };
        let here = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        put(&here.path().join("a/clip.mp4"), "one");
        put(&here.path().join("b/clip.mp4"), "two");
        let r = run(here.path(), shm.path(), &mp4(), &GO, |_| {}).unwrap();
        assert_eq!((r.moved, r.renamed), (2, 1));
        assert_eq!(names(shm.path()), ["clip (1).mp4", "clip.mp4"]);
        assert_eq!(fs::read_to_string(shm.path().join("clip.mp4")).unwrap(), "one");
        assert!(!here.path().join("a/clip.mp4").exists());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        let p = place(&[("a.mp4", "1")]);
        std::os::unix::fs::symlink(p.from.join("a.mp4"), p.from.join("link.mp4")).unwrap();
        std::os::unix::fs::symlink(&p.from, p.from.join("loop")).unwrap();
        assert_eq!(run(&p.from, &p.to, &mp4(), &GO, |_| {}).unwrap().moved, 1);
        assert!(p.from.join("link.mp4").symlink_metadata().is_ok());
    }
}
