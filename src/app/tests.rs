//! The whole window, driven by clicks as a person would, on temporary folders.

use super::{updater::Stage, *};
use crate::update::{Package, Release, tests::{serve, sum, tar_gz}};
use egui_kittest::{Harness, kittest::{NodeT, Queryable}};
use std::{fs, path::Path};
use tempfile::TempDir;

type Window<'a> = Harness<'a, App>;

fn open(store: Store, dark: bool) -> Window<'static> {
    let ctx_app = move |ctx: &Context| {
        let mut app = App::new(ctx, store);
        app.dark = dark;
        app
    };
    let mut h = Harness::builder().with_size([1020.0, 700.0]).with_step_dt(1.0 / 30.0).build_eframe(|cc| ctx_app(&cc.egui_ctx));
    h.run_steps(3);
    h
}

/// Lets time pass until `done`, and fails when it never comes.
fn wait(h: &mut Window, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..500 {
        h.step();
        if done(h.state()) {
            h.run_steps(25);
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!("never happened: {what}");
}

fn click(h: &mut Window, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(25);
}

fn ready(h: &mut Window) {
    wait(h, "preview", |a| matches!(a.preview, Preview::Ready(_) | Preview::Wrong(_)));
}

fn folders_with(files: &[&str]) -> (TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let (from, to) = (tmp.path().join("Camera"), tmp.path().join("Video"));
    fs::create_dir_all(&to).unwrap();
    for f in files {
        let f = from.join(f);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, "content").unwrap();
    }
    (tmp, from, to)
}

fn job(source: &Path, destination: &Path, extension: &str) -> Job {
    Job { source: source.into(), destination: destination.into(), filter: Filter { extension: Some(extension.into()), ..Default::default() } }
}

fn write(h: &mut Window, field: &str, words: &str) {
    h.get_by_label(field).focus();
    h.step();
    h.get_by_label(field).type_text(words);
    h.run_steps(3);
}

#[test]
fn a_move_from_beginning_to_end() {
    let (tmp, from, to) = folders_with(&["a.mp4", "2024/b.MP4", "2025/a.mp4", "2025/foto.jpg"]);
    let mut h = open(Store::load_from(tmp.path().join("presets.json")), false);
    h.get_by_label("Scegli la cartella sorgente");
    // The system's folder picker is not part of the window: its answers are put in directly.
    h.state_mut().source = Some(from.clone());
    h.state_mut().destination = Some(to.clone());
    click(&mut h, "MP4");
    ready(&mut h);
    click(&mut h, "Sposta 3 file");
    wait(&mut h, "report", |a| a.report.is_some());
    let r = &h.state().report.as_ref().unwrap().0;
    assert_eq!((r.moved, r.renamed), (3, 1));
    assert!(to.join("a (1).mp4").exists() && to.join("b.MP4").exists() && from.join("2025/foto.jpg").exists());

    // The operation was never saved as a preset, and yet it is remembered.
    let back = Store::load_from(tmp.path().join("presets.json"));
    assert_eq!(back.last, Some(job(&from, &to, "mp4")));
    assert!(back.presets.is_empty());

    click(&mut h, "Fatto");
    assert!(h.state().report.is_none());
}

#[test]
fn presets_are_saved_used_deleted_and_brought_back() {
    let (tmp, from, to) = folders_with(&["disegno.gcode", "a.mp4"]);
    let file = tmp.path().join("presets.json");
    let mut h = open(Store::load_from(file.clone()), false);
    h.state_mut().source = Some(from.clone());
    h.state_mut().destination = Some(to.clone());
    h.get_by_label("Altro formato").focus();
    h.step();
    h.get_by_label("Altro formato").type_text("*.GCODE");
    ready(&mut h);
    h.get_by_label("Sposta 1 file");
    click(&mut h, "Salva preset");
    click(&mut h, "Salva");
    let name = "GCODE Camera → Video";
    assert_eq!(Store::load_from(file.clone()).presets, [Preset { name: name.into(), job: job(&from, &to, "gcode") }]);
    assert!(h.query_by_label("Salva preset").is_none(), "already saved");

    click(&mut h, "MP4");
    assert_eq!(h.state().extension.as_deref(), Some("mp4"));
    assert!(h.state().typed.is_empty());
    click(&mut h, name);
    assert_eq!(h.state().job(), Some(job(&from, &to, "gcode")));
    assert_eq!(h.state().typed, "gcode");

    click(&mut h, &format!("Elimina «{name}»"));
    assert!(Store::load_from(file.clone()).presets.is_empty());
    click(&mut h, "Annulla");
    assert_eq!(Store::load_from(file).presets.len(), 1);
}

#[test]
fn files_can_be_chosen_by_a_word_with_or_without_a_type() {
    let (tmp, from, to) = folders_with(&["Ricevuta 1.pdf", "x/ricevuta 2.pdf", "x/RICEVUTA 3.jpg", "altro.pdf"]);
    let file = tmp.path().join("presets.json");
    let mut h = open(Store::load_from(file.clone()), false);
    h.state_mut().source = Some(from.clone());
    h.state_mut().destination = Some(to.clone());
    write(&mut h, "Parola nel nome", " Ricevuta ");
    ready(&mut h);
    h.get_by_label("Sposta 3 file");
    click(&mut h, "PDF");
    ready(&mut h);
    h.get_by_label("Sposta 2 file");
    click(&mut h, "Distingui maiuscole");
    ready(&mut h);
    h.get_by_label("Sposta 1 file");

    // A preset brings back the word and the case too.
    click(&mut h, "Salva preset");
    click(&mut h, "Salva");
    let name = "PDF Ricevuta Camera → Video";
    let filter = Filter { extension: Some("pdf".into()), word: "Ricevuta".into(), case_sensitive: true };
    let saved = Job { source: from.clone(), destination: to.clone(), filter };
    assert_eq!(Store::load_from(file).presets, [Preset { name: name.into(), job: saved.clone() }]);
    click(&mut h, "Distingui maiuscole");
    click(&mut h, "PDF"); // chosen already: any type again
    ready(&mut h);
    h.get_by_label("Sposta 3 file");
    click(&mut h, name);
    assert_eq!(h.state().job(), Some(saved));

    ready(&mut h);
    click(&mut h, "Sposta 1 file");
    wait(&mut h, "report", |a| a.report.is_some());
    assert!(to.join("Ricevuta 1.pdf").exists() && from.join("x/ricevuta 2.pdf").exists() && from.join("altro.pdf").exists());
}

#[test]
fn a_wrong_format_never_widens_the_search() {
    let (_tmp, from, to) = folders_with(&["ricevuta.pdf"]);
    let mut h = open(Store::default(), false);
    h.state_mut().source = Some(from);
    h.state_mut().destination = Some(to);
    write(&mut h, "Parola nel nome", "ricevuta");
    ready(&mut h);
    h.get_by_label("Sposta 1 file");
    write(&mut h, "Altro formato", "pdf,jpg");
    h.run_steps(25);
    assert!(matches!(h.state().preview, Preview::Idle));
    assert!(h.get_by_label("Sposta").accesskit_node().is_disabled());
}

#[test]
fn the_last_operation_can_be_repeated() {
    let (_tmp, from, to) = folders_with(&["a.mp4"]);
    let mut h = open(Store { last: Some(job(&from, &to, "mp4")), ..Default::default() }, false);
    click(&mut h, "Ultima operazione: .mp4, Camera → Video");
    ready(&mut h);
    click(&mut h, "Sposta 1 file");
    wait(&mut h, "report", |a| a.report.is_some());
    assert!(to.join("a.mp4").exists());
}

#[test]
fn nothing_can_start_when_something_is_wrong() {
    let (tmp, from, to) = folders_with(&["a.mp4"]);
    let off = |h: &Window| h.get_by_label("Sposta").accesskit_node().is_disabled();
    let mut h = open(Store::default(), false);
    assert!(off(&h));
    for bad in [job(&tmp.path().join("gone"), &to, "mp4"), job(&from, &tmp.path().join("gone"), "mp4"), job(&from, &from, "mp4")] {
        h.state_mut().apply(bad);
        h.step();
        ready(&mut h);
        assert!(matches!(h.state().preview, Preview::Wrong(_)));
        assert!(off(&h));
    }
    h.state_mut().apply(job(&from, &to, "pdf"));
    h.step();
    ready(&mut h);
    assert!(off(&h));
    assert!(from.join("a.mp4").exists());
}

fn release(package: Option<Package>) -> Release {
    Release { version: "9.0".into(), page: String::new(), package }
}

#[test]
fn looking_for_updates_tells_what_came_out() {
    let mut h = open(Store::default(), false);
    for (ask, words) in [
        ((|| Ok(None)) as fn() -> _, "Hai già l'ultima versione"),
        (|| Err("offline".into()), "Ricerca non riuscita: GitHub non risponde"),
    ] {
        h.state_mut().updater.ask = ask;
        h.state_mut().snack.0.clear();
        click(&mut h, "Cerca aggiornamenti");
        wait(&mut h, words, |a| a.snack.0 == words);
        h.get_by_label("Cerca aggiornamenti");
    }
}

#[test]
fn a_notice_put_off_leaves_the_button() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("presets.json");
    let found = || Ok(Some(release(Some(Package { url: String::new(), size: 0, sha256: String::new() }))));
    let mut h = open(Store::load_from(file.clone()), false);
    h.state_mut().updater.ask = found;
    let ctx = h.ctx.clone();
    h.state_mut().look_for_update(&ctx, false);
    wait(&mut h, "notice", |a| a.sheet.is_some());
    h.get_by_label("Installa");
    click(&mut h, "Più tardi");
    assert!(h.state().sheet.is_none());
    h.get_by_label("Installa la versione 9.0");

    // The next start: no notice for the same version, but the button is there.
    let mut h = open(Store::load_from(file), false);
    h.state_mut().updater.ask = found;
    let ctx = h.ctx.clone();
    h.state_mut().look_for_update(&ctx, false);
    wait(&mut h, "found", |a| matches!(a.updater.stage, Stage::Found(_)));
    assert!(h.state().sheet.is_none());
    h.get_by_label("Installa la versione 9.0");
}

#[test]
fn the_button_installs_and_a_bad_download_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let program = tmp.path().join("mass-move");
    fs::write(&program, "old").unwrap();
    let pack = tar_gz(&[("v/mass-move", b"new program")]);
    let mut h = open(Store::default(), false);
    h.state_mut().updater.program = Some(program.clone());
    let fetch = |h: &mut Window, sha256: String| {
        let package = Package { size: pack.len() as u64, sha256, url: serve(pack.clone(), "x.tar.gz") };
        h.state_mut().updater.stage = Stage::Found(release(Some(package)));
        h.run_steps(5);
        click(h, "Installa la versione 9.0");
    };
    fetch(&mut h, sum(b"something else"));
    wait(&mut h, "failure", |a| matches!(a.updater.stage, Stage::Failed(_)) && a.sheet.is_some());
    assert_eq!(fs::read(&program).unwrap(), b"old");
    click(&mut h, "Chiudi");

    fetch(&mut h, sum(&pack));
    wait(&mut h, "installed", |a| matches!(a.updater.stage, Stage::Installed) && a.sheet.is_some());
    assert_eq!(fs::read(&program).unwrap(), b"new program");
    click(&mut h, "Più tardi");
    h.get_by_label("Riavvia per aggiornare");
}

/// Draws the window into a folder, for the README and to look at it:
/// MASS_MOVE_SHOTS=docs cargo test pictures -- --ignored
#[test]
#[ignore = "needs a graphics driver"]
fn pictures() {
    let dir = PathBuf::from(std::env::var("MASS_MOVE_SHOTS").expect("MASS_MOVE_SHOTS says where"));
    fs::create_dir_all(&dir).unwrap();
    let names: Vec<String> = (0..128).map(|i| format!("{}/clip {i}.mp4", 2015 + i % 12)).collect();
    let (_tmp, from, to) = folders_with(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let home = Path::new("/home/anna");
    let preset = |name: &str, a: &str, b: &str, e: &str| Preset { name: name.into(), job: job(&home.join(a), &home.join(b), e) };
    let mut receipts = preset("Ricevute", "Download", "Documenti/Ricevute", "pdf");
    receipts.job.filter.word = "ricevuta".into();
    let store = Store {
        presets: vec![
            preset("Video della fotocamera", "Immagini/Camera", "Video/Fotocamera", "mp4"),
            receipts,
            preset("Stampa 3D", "Download", "Progetti/Stampa 3D", "gcode"),
        ],
        last: Some(job(&home.join("Immagini/Camera"), &home.join("Video/Camera"), "mov")),
        ..Default::default()
    };
    let shot = |h: &mut Window, name: &str| {
        h.run_steps(30);
        h.render().unwrap().save(dir.join(format!("{name}.png"))).unwrap();
    };
    for (dark, theme) in [(false, "light"), (true, "dark")] {
        let mut h = open(store.clone(), dark);
        shot(&mut h, &format!("{theme}-start"));
        click(&mut h, "Ricevute");
        ready(&mut h);
        // Those folders do not exist: what the preview would say if they did.
        h.state_mut().preview = Preview::Ready(Found { files: vec![Default::default(); 128], bytes: 38_400_000, folders: 12, unreadable: 0 });
        h.remove_cursor();
        shot(&mut h, &format!("{theme}-ready"));
    }
    let mut h = open(Store::default(), false);
    h.set_size(egui::vec2(780.0, 520.0));
    h.state_mut().apply(job(&from, &to, "mp4"));
    h.step();
    ready(&mut h);
    shot(&mut h, "small");
    h.set_size(egui::vec2(1020.0, 700.0));
    h.run_steps(5);
    click(&mut h, "Salva preset");
    shot(&mut h, "name");
    click(&mut h, "Annulla");
    let progress = Progress { done: 41, total: 128, bytes: 40, total_bytes: 100, name: "clip 41.mp4".into() };
    let (tx, rx) = channel();
    h.state_mut().running =
        Some(Running { progress: Arc::new(Mutex::new(progress)), cancel: Arc::default(), rx, destination: to.clone() });
    shot(&mut h, "moving");
    drop(tx);
    h.run_steps(5);
    ready(&mut h);
    let failed = vec![(from.join("2019/una cartella dal nome piuttosto lungo/clip.mp4"), "Permission denied (os error 13)".to_owned())];
    h.state_mut().report = Some((Report { moved: 127, renamed: 3, failed, ..Default::default() }, to.clone()));
    h.state_mut().snack.1 = 0.0;
    shot(&mut h, "report");
    click(&mut h, "Dettagli");
    shot(&mut h, "failures");
    h.state_mut().sheet = None;
    h.state_mut().apply(job(Path::new("/media/anna/Disco esterno/Fotografie e video/Vacanze/Sicilia/Camera"), &to, "bad"));
    h.state_mut().typed = "b/ad".into();
    h.step();
    ready(&mut h);
    shot(&mut h, "wrong");
    let word = "una parola piuttosto lunga che non sta tutta nella finestra".into();
    h.state_mut().apply(Job { filter: Filter { extension: None, word, case_sensitive: true }, ..job(&from, &to, "") });
    h.set_size(egui::vec2(780.0, 520.0));
    h.step();
    ready(&mut h);
    shot(&mut h, "small-word");

    let mut h = open(store, false);
    let package = Some(Package { url: String::new(), size: 0, sha256: String::new() });
    h.state_mut().updater.stage = Stage::Found(release(package.clone()));
    h.state_mut().updater.notice = true;
    shot(&mut h, "update-notice");
    click(&mut h, "Più tardi");
    h.remove_cursor();
    shot(&mut h, "update-button");
    h.state_mut().updater.stage = Stage::Loading(release(package), 0.6);
    shot(&mut h, "update-loading");
    h.state_mut().updater.stage = Stage::Installed;
    shot(&mut h, "update-ready");
}
