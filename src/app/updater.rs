//! New versions of the app: the notice, and the button at the bottom left.

use super::*;
use crate::update::{self, Release};

/// How far an update has come.
pub enum Stage {
    Idle,
    Looking,
    Found(Release),
    Loading(Release, f32),
    Installed,
    Failed(String),
}

/// Answers from the background.
enum Told {
    /// Whether the person asked for the search, and what came out.
    Looked(bool, Result<Option<Release>, String>),
    Progress(f32),
    Installed(Result<(), String>),
}

pub struct Updater {
    pub stage: Stage,
    /// There is something to tell, as soon as nothing else is in the way.
    pub notice: bool,
    /// This program's own file, read before an update moves it.
    pub program: Option<PathBuf>,
    /// Asks GitHub; the tests put something else here.
    pub ask: fn() -> Result<Option<Release>, String>,
    restart: bool,
    tx: Sender<Told>,
    rx: Receiver<Told>,
}

impl Updater {
    pub fn new() -> Self {
        let (tx, rx) = channel();
        Self { stage: Stage::Idle, notice: false, program: std::env::current_exe().ok(), ask: update::look, restart: false, tx, rx }
    }

    /// Opens the new version when the window has closed for that.
    pub fn start_again(&self) {
        if let Some(p) = self.program.as_ref().filter(|_| self.restart)
            && let Err(e) = std::process::Command::new(p).spawn()
        {
            eprintln!("Could not start again: {e}");
        }
    }
}

impl App {
    /// Right after the window opens.
    pub fn first_look(&mut self, ctx: &Context) {
        if let Some(p) = &self.updater.program {
            update::tidy(p);
        }
        // A program under development must not be replaced by a release.
        if !cfg!(debug_assertions) {
            self.look_for_update(ctx, false);
        }
    }

    pub fn look_for_update(&mut self, ctx: &Context, asked: bool) {
        self.updater.stage = Stage::Looking;
        let (tx, ctx, ask) = (self.updater.tx.clone(), ctx.clone(), self.updater.ask);
        thread::spawn(move || {
            let _ = tx.send(Told::Looked(asked, ask()));
            ctx.request_repaint();
        });
    }

    fn install_update(&mut self, ctx: &Context, r: Release) {
        let (Some(package), Some(program)) = (r.package.clone(), self.updater.program.clone()) else {
            let _ = open::that_detached(&r.page);
            self.updater.stage = Stage::Found(r);
            return;
        };
        self.updater.stage = Stage::Loading(r, 0.0);
        let (tx, ctx) = (self.updater.tx.clone(), ctx.clone());
        thread::spawn(move || {
            let done = update::install(&package, &program, |t| {
                let _ = tx.send(Told::Progress(t));
                ctx.request_repaint();
            });
            let _ = tx.send(Told::Installed(done));
            ctx.request_repaint();
        });
    }

    fn restart(&mut self, ctx: &Context) {
        self.updater.restart = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Takes in what the background found, and shows the notice when it is time.
    pub fn update_news(&mut self, ctx: &Context) {
        while let Ok(told) = self.updater.rx.try_recv() {
            match told {
                Told::Looked(asked, Ok(Some(r))) => {
                    self.updater.notice = asked || self.store.skipped.as_ref() != Some(&r.version);
                    self.updater.stage = Stage::Found(r);
                }
                Told::Looked(asked, other) => {
                    self.updater.stage = Stage::Idle;
                    if let Err(e) = &other {
                        eprintln!("Could not look for updates: {e}");
                    }
                    if asked {
                        self.say(
                            ctx,
                            match other {
                                Ok(_) => tr("Hai già l'ultima versione", "You have the latest version"),
                                Err(_) => tr("Ricerca non riuscita: GitHub non risponde", "The search failed: GitHub does not answer"),
                            },
                        );
                    }
                }
                Told::Progress(t) => {
                    if let Stage::Loading(_, at) = &mut self.updater.stage {
                        *at = t;
                    }
                }
                Told::Installed(done) => {
                    self.updater.stage = match done {
                        Ok(()) => Stage::Installed,
                        Err(e) => Stage::Failed(e),
                    };
                    self.updater.notice = true;
                }
            }
        }
        if self.updater.notice && self.sheet.is_none() && self.running.is_none() {
            self.updater.notice = false;
            self.sheet = Some((Sheet::Update, ctx.input(|i| i.time)));
            ctx.request_repaint();
        }
    }

    /// Looks for a new version, installs the one found, or starts it: whatever comes next.
    pub fn update_button(&mut self, ui: &mut Ui, rect: Rect) {
        let c = th();
        let ctx = ui.ctx().clone();
        let id = Id::unique("update");
        let show = |glyph: &str, name: &str, look: Look, on: bool| button(ui, rect, id, Some(glyph), name, look, on);
        let look_for = tr("Cerca aggiornamenti", "Look for updates");
        match &self.updater.stage {
            Stage::Idle | Stage::Failed(_) => {
                if show(icons::UPDATE, look_for, Look::Plain, true) {
                    self.look_for_update(&ctx, true);
                }
            }
            Stage::Looking => {
                show(icons::UPDATE, tr("Cerco aggiornamenti…", "Looking for updates…"), Look::Plain, false);
            }
            Stage::Found(r) => {
                let word = if r.package.is_some() { tr("Installa la versione", "Install version") } else { tr("Scarica la versione", "Get version") };
                if show(icons::DOWNLOAD, &format!("{word} {}", r.version), Look::Tonal, true) {
                    let r = r.clone();
                    self.install_update(&ctx, r);
                }
            }
            Stage::Loading(r, t) => {
                let t = spring(&ctx, id.with("part"), t.clamp(0.0, 1.0), EFFECTS).clamp(0.0, 1.0);
                let name = format!("{} {}…", tr("Scarico la versione", "Fetching version"), r.version);
                let r = ui.interact(rect, id.with("loading"), Sense::hover());
                r.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, &name));
                let p = ui.painter();
                text(p, pos2(rect.left() + 6.0, rect.top() + 14.0), Align2::LEFT_CENTER, &name, label(14.0), c.on_surface_variant, rect.width());
                let track = Rect::from_min_size(pos2(rect.left() + 6.0, rect.top() + 30.0), vec2(rect.width() - 12.0, 8.0));
                fill(p, track, 4.0, c.secondary_container);
                fill(p, Rect::from_min_size(track.min, vec2((track.width() * t).max(8.0), 8.0)), 4.0, c.primary);
            }
            Stage::Installed => {
                // Starting again would stop a move halfway.
                let name = tr("Riavvia per aggiornare", "Restart to update");
                if show(icons::RESTART_ALT, name, Look::Filled, self.running.is_none()) {
                    self.restart(&ctx);
                }
            }
        }
    }

    /// The notice. True when it is over.
    pub fn update_sheet(&mut self, ctx: &Context, id: Id, opened: f64) -> bool {
        let c = th();
        let (later, page, news) = (tr("Più tardi", "Later"), tr("Apri la pagina", "Open the page"), tr("Novità", "What's new"));
        let (install, again, close) = (tr("Installa", "Install"), tr("Riavvia ora", "Restart now"), tr("Chiudi", "Close"));
        let (title, words, names) = match &self.updater.stage {
            Stage::Found(r) => {
                let title = format!("{} {}", tr("È uscita la versione", "Here is version"), r.version);
                let have = format!("{} {VERSION}.", tr("Hai la", "You have"));
                if r.package.is_some() {
                    let how = tr(
                        "L'app scarica la nuova da GitHub e la mette al suo posto. I preset restano come sono.",
                        "The app fetches the new one from GitHub and puts it in place. Your presets stay as they are.",
                    );
                    (title, format!("{have} {how}"), vec![later, news, install])
                } else {
                    let how = tr("Per questo computer la nuova va scaricata a mano.", "For this computer the new one has to be fetched by hand.");
                    (title, format!("{have} {how}"), vec![later, page])
                }
            }
            Stage::Installed => (
                tr("Aggiornamento pronto", "The update is ready").to_owned(),
                tr("La nuova versione si aprirà al prossimo avvio dell'app.", "The new version opens the next time the app starts.").to_owned(),
                vec![later, again],
            ),
            Stage::Failed(e) => (
                tr("Aggiornamento non riuscito", "The update did not work").to_owned(),
                format!("{e} {}", tr("Puoi scaricare la nuova versione a mano.", "You can fetch the new version by hand.")),
                vec![close, page],
            ),
            Stage::Idle | Stage::Looking | Stage::Loading(..) => return true,
        };
        let mut picked = None;
        let gone = dialog(ctx, id, opened, vec2(480.0, 226.0), |ui, r| {
            let r = r.shrink(28.0);
            text(ui.painter(), r.min, Align2::LEFT_TOP, &title, display(22.0), c.on_surface, r.width());
            paragraph(ui.painter(), pos2(r.left(), r.top() + 42.0), Align2::LEFT_TOP, &words, body(15.0), c.on_surface_variant, r.width(), 4);
            let mut right = r.right();
            for (i, name) in names.iter().enumerate().rev() {
                let w = button_width(ui, name, false);
                let look = if i + 1 == names.len() { Look::Filled } else if i == 0 { Look::Plain } else { Look::Tonal };
                let b = Rect::from_min_max(pos2(right - w, r.bottom() - 44.0), pos2(right, r.bottom()));
                if button(ui, b, id.with(i), None, name, look, true) {
                    picked = Some(*name);
                }
                right -= w + 8.0;
            }
            false
        });
        let found = match &self.updater.stage {
            Stage::Found(r) => Some(r.clone()),
            _ => None,
        };
        let address = found.as_ref().map_or_else(update::releases_page, |r| r.page.clone());
        match (picked, found) {
            (Some(p), Some(r)) if p == install => {
                self.install_update(ctx, r);
                return true;
            }
            (Some(p), _) if p == again => {
                self.restart(ctx);
                return true;
            }
            (Some(p), _) if p == news => {
                let _ = open::that_detached(address);
                return false;
            }
            (Some(p), found) => {
                if p == page {
                    let _ = open::that_detached(address);
                }
                self.put_off(ctx, found);
                return true;
            }
            (None, found) if gone => self.put_off(ctx, found),
            _ => {}
        }
        gone
    }

    /// From now on this version waits in the button, without a notice at every start.
    fn put_off(&mut self, ctx: &Context, found: Option<Release>) {
        if let Some(r) = found {
            self.store.skipped = Some(r.version);
            self.save(ctx);
        }
    }
}
