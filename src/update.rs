//! New releases of the app: finding them on GitHub, fetching and installing them.
//!
//! Nothing is sent but the request itself. What is fetched must come from the app's
//! own release page and match the checksum GitHub gives for it.

use crate::lang::tr;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub const REPO: &str = "EMs1-Dev/Mass-Move";
const API: &str = "https://api.github.com/repos";
/// Far more than a release needs; anything bigger is not one.
const MOST: u64 = 200 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub page: String,
    /// The package for this computer, if the release has one.
    pub package: Option<Package>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

pub fn releases_page() -> String {
    format!("https://github.com/{REPO}/releases/latest")
}

fn agent(https_only: bool) -> ureq::Agent {
    // ring is marked as old because it has no post-quantum keys, but it is secure and,
    // unlike the default, builds for Windows from Linux without further tools.
    #[allow(deprecated)]
    let crypto = rustls::crypto::ring::default_provider();
    ureq::Agent::config_builder()
        .user_agent(concat!("mass-move/", env!("CARGO_PKG_VERSION")))
        .https_only(https_only)
        .tls_config(ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(Arc::new(crypto)).build())
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(20 * 60)))
        .build()
        .into()
}

fn latest_json(api: &str, repo: &str) -> Result<serde_json::Value, String> {
    let url = format!("{api}/{repo}/releases/latest");
    let mut answer = agent(api.starts_with("https:")).get(&url).header("Accept", "application/vnd.github+json").call().map_err(|e| e.to_string())?;
    let text = answer.body_mut().with_config().limit(4 << 20).read_to_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// "v1.2" and "1.2.0" are the same release.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut out = [0; 3];
    let mut parts = version.trim().trim_start_matches('v').split('.');
    for (i, n) in out.iter_mut().enumerate() {
        match parts.next() {
            Some(p) => *n = p.parse().ok()?,
            None if i > 0 => {}
            None => return None,
        }
    }
    parts.next().is_none().then_some(out)
}

pub fn is_newer(version: &str, than: &str) -> bool {
    matches!((numbers(version), numbers(than)), (Some(a), Some(b)) if a > b)
}

/// How the name of this computer's package ends.
fn ending() -> Option<&'static str> {
    if !cfg!(target_arch = "x86_64") {
        None
    } else if cfg!(windows) {
        Some("windows-x86_64.zip")
    } else if cfg!(target_os = "linux") {
        Some("linux-x86_64.tar.gz")
    } else {
        None
    }
}

fn read_release(j: &serde_json::Value, ending: Option<&str>, files: &str) -> Option<Release> {
    let package = j["assets"].as_array().into_iter().flatten().find_map(|a| {
        let url = a["browser_download_url"].as_str()?;
        (a["name"].as_str()?.ends_with(ending?) && url.starts_with(files)).then_some(())?;
        Some(Package { url: url.into(), size: a["size"].as_u64()?, sha256: a["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase() })
    });
    let version = j["tag_name"].as_str()?.trim_start_matches('v').to_owned();
    numbers(&version)?;
    Some(Release { page: format!("https://github.com/{REPO}/releases/tag/v{version}"), version, package })
}

/// The latest release, when it is newer than this program.
pub fn look() -> Result<Option<Release>, String> {
    let files = format!("https://github.com/{REPO}/releases/download/");
    let r = read_release(&latest_json(API, REPO)?, ending(), &files).ok_or("unexpected answer")?;
    Ok(is_newer(&r.version, env!("CARGO_PKG_VERSION")).then_some(r))
}

/// Fetches the package and puts the new program in the place of `program`.
pub fn install(p: &Package, program: &Path, progress: impl Fn(f32)) -> Result<(), String> {
    let bytes = fetch(p, progress)?;
    let new = unpack(&bytes, p.url.ends_with(".zip"))?;
    replace(program, &new).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => tr("L'app non può scrivere nella propria cartella.", "The app may not write in its own folder.").into(),
        _ => format!("{}: {e}.", tr("Non riesco a salvare la nuova versione", "The new version could not be saved")),
    })
}

fn fetch(p: &Package, progress: impl Fn(f32)) -> Result<Vec<u8>, String> {
    if p.size > MOST {
        return Err(tr("Il file da scaricare è troppo grande.", "The download is far too big.").into());
    }
    let broken = |e: &dyn std::fmt::Display| format!("{}: {e}.", tr("Il download si è interrotto", "The download stopped"));
    let answer = agent(p.url.starts_with("https:")).get(&p.url).call().map_err(|e| broken(&e))?;
    let mut body = answer.into_body().into_with_config().limit(p.size + 1).reader();
    let mut bytes = Vec::with_capacity(p.size as usize);
    let mut part = vec![0; 128 << 10];
    loop {
        match body.read(&mut part).map_err(|e| broken(&e))? {
            0 => break,
            n => bytes.extend_from_slice(&part[..n]),
        }
        progress(bytes.len() as f32 / p.size.max(1) as f32);
    }
    let sum: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if bytes.len() as u64 != p.size || sum != p.sha256 {
        return Err(tr("Il file scaricato è danneggiato, quindi non è stato installato.", "The download arrived damaged, so it was not installed.").into());
    }
    Ok(bytes)
}

/// The program inside a package.
fn unpack(bytes: &[u8], zip: bool) -> Result<Vec<u8>, String> {
    let wanted = if zip { "mass-move.exe" } else { "mass-move" };
    let is_it = |p: &Path| p.file_name().is_some_and(|n| n == wanted);
    let mut out = vec![];
    let mut read = || -> std::io::Result<()> {
        if zip {
            let mut z = zip::ZipArchive::new(Cursor::new(bytes))?;
            for i in 0..z.len() {
                let f = z.by_index(i)?;
                if f.is_file() && f.name().is_ok_and(|n| is_it(Path::new(&*n))) {
                    f.take(MOST).read_to_end(&mut out)?;
                    break;
                }
            }
        } else {
            let mut t = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
            for f in t.entries()? {
                let f = f?;
                if f.header().entry_type().is_file() && is_it(&f.path()?) {
                    f.take(MOST).read_to_end(&mut out)?;
                    break;
                }
            }
        }
        Ok(())
    };
    read().map_err(|e| format!("{}: {e}.", tr("Non riesco ad aprire il pacchetto", "The package could not be opened")))?;
    if out.is_empty() { Err(tr("Il pacchetto non contiene il programma.", "The package does not hold the program.").into()) } else { Ok(out) }
}

fn beside(program: &Path, ending: &str) -> PathBuf {
    let mut name = program.file_stem().unwrap_or_default().to_owned();
    name.push(ending);
    program.with_file_name(name)
}

/// Windows cannot write over a running program, but it can move it out of the way.
fn replace(program: &Path, new: &[u8]) -> std::io::Result<()> {
    let (fresh, old) = (beside(program, ".new"), beside(program, ".old"));
    let done = (|| {
        fs::write(&fresh, new)?;
        fs::set_permissions(&fresh, fs::metadata(program)?.permissions())?;
        if cfg!(windows) {
            let _ = fs::remove_file(&old);
            fs::rename(program, &old)?;
            fs::rename(&fresh, program).inspect_err(|_| {
                let _ = fs::rename(&old, program);
            })
        } else {
            fs::rename(&fresh, program)
        }
    })();
    if done.is_err() {
        let _ = fs::remove_file(&fresh);
    }
    done
}

/// Clears what the last update left behind: on Windows the old program, which was still running.
pub fn tidy(program: &Path) {
    if cfg!(windows) {
        let _ = fs::remove_file(beside(program, ".old"));
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write;

    pub fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut t = tar::Builder::new(flate2::write::GzEncoder::new(vec![], flate2::Compression::fast()));
        for (name, bytes) in files {
            let mut h = tar::Header::new_gnu();
            h.set_size(bytes.len() as u64);
            h.set_mode(0o755);
            h.set_cksum();
            t.append_data(&mut h, name, *bytes).unwrap();
        }
        t.into_inner().unwrap().finish().unwrap()
    }

    /// Answers one request with these bytes and gives the address.
    pub fn serve(bytes: Vec<u8>, name: &str) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/{name}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let _ = s.read(&mut [0; 4096]);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len());
            let _ = s.write_all(&bytes);
        });
        url
    }

    pub fn sum(b: &[u8]) -> String {
        Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mass-move-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn versions_are_compared_by_number() {
        assert!(is_newer("v1.10", "1.9.0") && is_newer("1.1.1", "1.1.0") && is_newer("2", "1.9.9"));
        assert!(!is_newer("v1.1", "1.1.0") && !is_newer("1.0", "1.1.0"));
        assert!(!is_newer("nightly", "1.1.0") && !is_newer("1.2.3.4", "1.1.0") && !is_newer("", "1.1.0"));
    }

    #[test]
    fn a_release_is_read_and_strange_files_are_refused() {
        let j = |url: &str| {
            serde_json::json!({ "tag_name": "v1.2", "assets": [
                { "name": "notes.txt", "browser_download_url": "https://good/notes.txt", "size": 1, "digest": "sha256:00" },
                { "name": "mass-move-1.2.0-linux-x86_64.tar.gz", "browser_download_url": url, "size": 5, "digest": "sha256:AB" },
            ]})
        };
        let end = Some("linux-x86_64.tar.gz");
        let r = read_release(&j("https://good/x"), end, "https://good/").unwrap();
        assert_eq!((r.version.as_str(), r.package.unwrap().sha256.as_str()), ("1.2", "ab"));
        assert_eq!(read_release(&j("https://bad/x"), end, "https://good/").unwrap().package, None);
        assert_eq!(read_release(&j("https://good/x"), None, "https://good/").unwrap().package, None);
        assert_eq!(read_release(&serde_json::json!({ "message": "Not Found" }), end, ""), None);
    }

    #[test]
    fn a_new_version_takes_the_place_of_the_old_one() {
        let d = folder("good");
        let program = d.join("mass-move");
        fs::write(&program, "old").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let pack = tar_gz(&[("v/LEGGIMI.txt", b"words"), ("v/mass-move", b"new program")]);
        let p = Package { size: pack.len() as u64, sha256: sum(&pack), url: serve(pack, "x.tar.gz") };
        let last = std::cell::Cell::new(0.0);
        install(&p, &program, |t| last.set(t)).unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"new program");
        assert_eq!(last.get(), 1.0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&program).unwrap().permissions().mode() & 0o777, 0o755, "it can still be started");
        }
        assert!(!d.join("mass-move.new").exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_damaged_download_changes_nothing() {
        let d = folder("bad");
        let program = d.join("mass-move");
        fs::write(&program, "old").unwrap();
        let pack = tar_gz(&[("v/mass-move", b"new program")]);
        for (size, sha256) in [(pack.len() as u64, sum(b"else")), (pack.len() as u64 - 3, sum(&pack)), (pack.len() as u64 + 3, sum(&pack))] {
            let p = Package { size, sha256, url: serve(pack.clone(), "x.tar.gz") };
            assert!(install(&p, &program, |_| {}).is_err());
        }
        let other = tar_gz(&[("v/LEGGIMI.txt", b"words")]);
        let p = Package { size: other.len() as u64, sha256: sum(&other), url: serve(other, "x.tar.gz") };
        assert!(install(&p, &program, |_| {}).is_err());
        assert_eq!(fs::read(&program).unwrap(), b"old");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "nothing is left behind");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn windows_packages_open_too() {
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        let how = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in [("v/LEGGIMI.txt", b"words".as_slice()), ("v/mass-move.exe", b"new program")] {
            z.start_file(name, how).unwrap();
            z.write_all(bytes).unwrap();
        }
        assert_eq!(unpack(&z.finish().unwrap().into_inner(), true).unwrap(), b"new program");
    }

    /// Needs the internet: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn the_real_release_installs() {
        let files = format!("https://github.com/{REPO}/releases/download/");
        let j = latest_json(API, REPO).unwrap();
        for (end, magic) in [("linux-x86_64.tar.gz", b"\x7fELF".as_slice()), ("windows-x86_64.zip", b"MZ")] {
            let r = read_release(&j, Some(end), &files).unwrap();
            let d = folder(end);
            let program = d.join("mass-move");
            fs::write(&program, "old").unwrap();
            install(&r.package.unwrap(), &program, |_| {}).unwrap();
            assert!(fs::read(&program).unwrap().starts_with(magic));
            fs::remove_dir_all(d).unwrap();
        }
    }
}
