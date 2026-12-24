//! The window: presets on the left, the choices on the right, the move at the bottom.

mod updater;

use crate::{
    formats::{self, Filter},
    icons,
    lang::{files, folders, size, tr},
    motion::{EFFECTS, lerp, spring, spring_bool},
    mover::{self, Found, Problem, Progress, Report},
    store::{Job, Preset, Store, folder_name},
    theme::{self, Colors, alpha, body, display, label, mix, th},
    widgets::{
        Look, button, button_width, chip, chip_width, dialog, fill, focus_ring, hit, icon, icon_button, paragraph, snackbar, state_layer,
        text, width,
    },
};
use updater::Updater;
use eframe::egui::{
    self, Align2, Color32, Context, CornerRadius, Frame, Id, Key, Painter, Rect, Role, ScrollArea, Sense, Stroke, TextEdit, TextureHandle,
    Ui, UiBuilder, ViewportCommand, WidgetInfo, pos2, vec2,
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, TryRecvError, channel},
    },
    thread,
    time::{Duration, Instant},
};

/// 0.1.0 is shown as 0.1.
const VERSION: &str = match env!("CARGO_PKG_VERSION").as_bytes() {
    [short @ .., b'.', b'0'] => match std::str::from_utf8(short) {
        Ok(s) => s,
        Err(_) => unreachable!(),
    },
    _ => env!("CARGO_PKG_VERSION"),
};

const SIDEBAR: f32 = 288.0;
const FOOTER: f32 = 72.0;
const BAR: f32 = 92.0;
const PAD: f32 = 28.0;

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Source,
    Destination,
}

/// What the preview at the bottom knows.
enum Preview {
    /// Something is still missing.
    Idle,
    /// Waits a moment, in case the person is still typing.
    Soon(f64),
    Searching(Arc<AtomicBool>, Receiver<Result<Found, Problem>>),
    Ready(Found),
    Wrong(Problem),
}

struct Running {
    progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
    rx: Receiver<Result<Report, Problem>>,
    destination: PathBuf,
}

enum Sheet {
    /// Asks the name of a new preset.
    Name(String, Job),
    Failures,
    /// A new version, or how its installation went.
    Update,
}

type Wanted = (Option<PathBuf>, Option<PathBuf>, Option<Filter>);

pub struct App {
    store: Store,
    source: Option<PathBuf>,
    destination: Option<PathBuf>,
    extension: Option<String>,
    /// What is written in the field for other extensions.
    typed: String,
    /// What is written in the field for the name.
    word: String,
    case_sensitive: bool,
    wanted: Wanted,
    preview: Preview,
    running: Option<Running>,
    report: Option<(Report, PathBuf)>,
    sheet: Option<(Sheet, f64)>,
    snack: (String, f64),
    /// A deleted preset and where it was, for "Undo".
    deleted: Option<(usize, Preset)>,
    picking: Option<Side>,
    picked: (Sender<Option<PathBuf>>, Receiver<Option<PathBuf>>),
    closing: bool,
    updater: Updater,
    dark: bool,
    dark_rx: Option<Receiver<bool>>,
    light_colors: Colors,
    dark_colors: Colors,
    logo: TextureHandle,
}

impl App {
    /// The real thing: remembers presets and follows the system's light or dark theme.
    pub fn start(ctx: &Context) -> Self {
        let mut app = Self::new(ctx, Store::load());
        let (tx, rx) = channel();
        let (ctx, update_ctx) = (ctx.clone(), ctx.clone());
        thread::spawn(move || {
            let mut last = None;
            loop {
                let dark = matches!(dark_light::detect(), Ok(dark_light::Mode::Dark));
                if last != Some(dark) {
                    last = Some(dark);
                    if tx.send(dark).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
                thread::sleep(Duration::from_secs(5));
            }
        });
        app.dark_rx = Some(rx);
        app.first_look(&update_ctx);
        app
    }

    fn new(ctx: &Context, store: Store) -> Self {
        ctx.set_fonts(theme::fonts());
        ctx.all_styles_mut(|s| {
            s.interaction.selectable_labels = false;
            s.interaction.tooltip_delay = 0.5;
            s.spacing.item_spacing = vec2(0.0, 0.0);
            s.spacing.scroll = egui::style::ScrollStyle::floating();
        });
        let logo = crate::app_icon();
        let logo = egui::ColorImage::from_rgba_unmultiplied([logo.width() as usize, logo.height() as usize], &logo);
        Self {
            store,
            source: None,
            destination: None,
            extension: None,
            typed: String::new(),
            word: String::new(),
            case_sensitive: false,
            wanted: Wanted::default(),
            preview: Preview::Idle,
            running: None,
            report: None,
            sheet: None,
            snack: (String::new(), f64::NEG_INFINITY),
            deleted: None,
            picking: None,
            picked: channel(),
            closing: false,
            updater: Updater::new(),
            dark: false,
            dark_rx: None,
            light_colors: theme::palette(false),
            dark_colors: theme::palette(true),
            logo: ctx.load_texture("logo", logo, egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))),
        }
    }

    // ---- what happens ----

    /// None while there is nothing to look for, and while the format being typed is not valid:
    /// without it the word alone would take files of every type.
    fn filter(&self) -> Option<Filter> {
        let word = self.word.trim();
        if self.extension.is_none() && (word.is_empty() || !self.typed.trim().is_empty()) {
            return None;
        }
        Some(Filter { extension: self.extension.clone(), word: word.to_owned(), case_sensitive: self.case_sensitive && !word.is_empty() })
    }

    fn job(&self) -> Option<Job> {
        Some(Job { source: self.source.clone()?, destination: self.destination.clone()?, filter: self.filter()? })
    }

    fn apply(&mut self, job: Job) {
        let Filter { extension, word, case_sensitive } = job.filter;
        self.typed = extension.clone().filter(|e| !formats::is_listed(e)).unwrap_or_default();
        self.extension = extension;
        self.word = word;
        self.case_sensitive = case_sensitive;
        self.source = Some(job.source);
        self.destination = Some(job.destination);
    }

    fn say(&mut self, ctx: &Context, message: impl Into<String>) {
        self.snack = (message.into(), ctx.input(|i| i.time) + 4.0);
        self.deleted = None;
        ctx.request_repaint_after_secs(4.1);
    }

    fn save(&mut self, ctx: &Context) -> bool {
        match self.store.save() {
            Ok(()) => true,
            Err(e) => {
                self.say(ctx, format!("{}: {e}", tr("Non riesco a salvare i preset", "The presets could not be saved")));
                false
            }
        }
    }

    /// Opens the system's folder picker without stopping the window.
    fn pick(&mut self, ctx: &Context, side: Side) {
        if self.picking.is_some() {
            return;
        }
        self.picking = Some(side);
        let (title, now) = match side {
            Side::Source => (tr("Cartella sorgente", "Source folder"), &self.source),
            Side::Destination => (tr("Cartella di destinazione", "Destination folder"), &self.destination),
        };
        let (now, tx, ctx) = (now.clone(), self.picked.0.clone(), ctx.clone());
        thread::spawn(move || {
            let mut d = rfd::FileDialog::new().set_title(title);
            if let Some(dir) = now.filter(|d| d.is_dir()) {
                d = d.set_directory(dir);
            }
            let _ = tx.send(d.pick_folder());
            ctx.request_repaint();
        });
    }

    fn begin(&mut self, ctx: &Context) {
        let Some(job) = self.job().filter(|_| self.running.is_none()) else { return };
        self.store.last = Some(job.clone());
        self.save(ctx);
        let progress = Arc::new(Mutex::new(Progress::default()));
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let destination = job.destination.clone();
        {
            let (progress, cancel, ctx) = (progress.clone(), cancel.clone(), ctx.clone());
            thread::spawn(move || {
                let mut shown: Option<Instant> = None;
                let report = mover::run(&job.source, &job.destination, &job.filter, &cancel, |p| {
                    if p.done == p.total || shown.is_none_or(|t| t.elapsed() > Duration::from_millis(40)) {
                        shown = Some(Instant::now());
                        *progress.lock().unwrap_or_else(PoisonError::into_inner) = p.clone();
                        ctx.request_repaint();
                    }
                });
                let _ = tx.send(report);
                ctx.request_repaint();
            });
        }
        self.running = Some(Running { progress, cancel, rx, destination });
    }

    fn receive(&mut self, ctx: &Context) {
        if let Some(dark) = self.dark_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.dark = dark;
        }
        if let Ok(folder) = self.picked.1.try_recv() {
            match (self.picking.take(), folder) {
                (Some(Side::Source), Some(f)) => self.source = Some(f),
                (Some(Side::Destination), Some(f)) => self.destination = Some(f),
                _ => {}
            }
        }
        if let Some(r) = &self.running {
            let done = match r.rx.try_recv() {
                Ok(Ok(report)) => {
                    self.report = Some((report, r.destination.clone()));
                    true
                }
                Ok(Err(_)) => true, // the new preview tells what is wrong
                Err(TryRecvError::Empty) => false,
                Err(TryRecvError::Disconnected) => {
                    self.say(ctx, tr("Lo spostamento si è interrotto per un errore", "The move stopped because of an error"));
                    true
                }
            };
            if done {
                self.running = None;
                self.preview = Preview::Soon(0.0);
            }
        }
        if ctx.input(|i| i.viewport().close_requested())
            && let Some(r) = &self.running
        {
            // Finish tidily: a half-copied file is removed before leaving.
            r.cancel.store(true, Ordering::Relaxed);
            self.closing = true;
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        if self.closing && self.running.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        self.look(ctx);
        self.update_news(ctx);
    }

    /// Keeps the preview in step with the choices.
    fn look(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        let wanted = (self.source.clone(), self.destination.clone(), self.filter());
        if wanted != self.wanted {
            let enough = wanted.0.is_some() && wanted.2.is_some();
            self.wanted = wanted;
            self.report = None;
            if let Preview::Searching(cancel, _) = &self.preview {
                cancel.store(true, Ordering::Relaxed);
            }
            self.preview = if enough { Preview::Soon(now + 0.2) } else { Preview::Idle };
        }
        match &self.preview {
            Preview::Soon(at) if now >= *at && self.running.is_none() => {
                let (Some(source), destination, Some(filter)) = self.wanted.clone() else {
                    self.preview = Preview::Idle;
                    return;
                };
                let cancel = Arc::new(AtomicBool::new(false));
                let (tx, rx) = channel();
                let (stop, ctx) = (cancel.clone(), ctx.clone());
                thread::spawn(move || {
                    if let Some(found) = mover::scan(&source, destination.as_deref(), &filter, &stop) {
                        let _ = tx.send(found);
                        ctx.request_repaint();
                    }
                });
                self.preview = Preview::Searching(cancel, rx);
            }
            Preview::Soon(at) => ctx.request_repaint_after_secs((at - now).max(0.0) as f32 + 0.01),
            Preview::Searching(_, rx) => match rx.try_recv() {
                Ok(Ok(found)) => self.preview = Preview::Ready(found),
                Ok(Err(p)) => self.preview = Preview::Wrong(p),
                Err(_) => {}
            },
            _ => {}
        }
    }

    // ---- what is seen ----

    fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        let t = spring_bool(&ctx, Id::unique("dark"), self.dark, EFFECTS);
        let c = Colors::mix(&self.light_colors, &self.dark_colors, t);
        theme::set(c);
        ctx.global_style_mut(|s| {
            let v = &mut s.visuals;
            v.override_text_color = Some(c.inverse_on_surface);
            v.window_fill = c.inverse_surface;
            v.window_stroke = Stroke::NONE;
            v.popup_shadow = egui::Shadow::NONE;
            v.menu_corner_radius = CornerRadius::same(8);
            v.selection.bg_fill = alpha(c.primary, 0.35);
            v.selection.stroke = Stroke::new(1.0, c.on_surface);
            v.text_cursor.stroke = Stroke::new(2.0, c.primary);
            s.spacing.menu_margin = egui::Margin::symmetric(10, 6);
        });

        let all = ctx.content_rect();
        ui.painter().rect_filled(all, 0.0, c.surface_container);
        let (left, right) = all.split_left_right_at_x(all.left() + SIDEBAR);
        self.sidebar(ui, left);
        let pane = Rect::from_min_max(right.min + vec2(0.0, 10.0), right.max - vec2(10.0, 10.0));
        fill(ui.painter(), pane, 28.0, c.surface);
        let (top, bar) = pane.split_top_bottom_at_y(pane.bottom() - BAR);
        self.choices(ui, top);
        self.bar(ui, bar);

        self.sheets(&ctx);
        let shown = ctx.input(|i| i.time) < self.snack.1;
        let action = self.deleted.as_ref().map(|_| tr("Annulla", "Undo"));
        if snackbar(&ctx, Id::unique("snack"), shown, &self.snack.0, action, BAR + 22.0)
            && let Some((at, preset)) = self.deleted.take()
        {
            self.store.presets.insert(at.min(self.store.presets.len()), preset);
            self.snack.1 = f64::NEG_INFINITY;
            self.save(&ctx);
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, area: Rect) {
        let c = th();
        let (left, w) = (area.left() + 16.0, area.width() - 32.0);
        let head = Rect::from_min_size(area.min + vec2(20.0, 22.0), vec2(38.0, 38.0));
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(self.logo.id(), head, whole, Color32::WHITE);
        let name = text(ui.painter(), pos2(head.right() + 12.0, head.center().y), Align2::LEFT_CENTER, "Mass Move", display(21.0), c.on_surface, w);
        text(ui.painter(), pos2(name.right() + 8.0, name.bottom() - 3.0), Align2::LEFT_BOTTOM, VERSION, body(12.5), c.on_surface_variant, 60.0);

        let list = Rect::from_min_max(pos2(area.left(), head.bottom() + 14.0), area.max - vec2(0.0, FOOTER));
        let current = self.job();
        let mut inner = ui.new_child(UiBuilder::new().max_rect(list).id_salt("presets"));
        let (mut open, mut delete) = (None, None);
        ScrollArea::vertical().id_salt("presets").auto_shrink(false).show(&mut inner, |ui| {
            if let Some(last) = &self.store.last {
                heading(ui, left, w, tr("Ultima operazione", "Last operation"));
                let same = current.as_ref() == Some(last);
                if self.card(ui, left, w, Id::unique("last"), None, last, same).0 {
                    open = Some(last.clone());
                }
            }
            heading(ui, left, w, tr("Preset", "Presets"));
            for (i, p) in self.store.presets.iter().enumerate() {
                let same = current.as_ref() == Some(&p.job);
                let (clicked, remove) = self.card(ui, left, w, Id::unique(("preset", i)), Some(&p.name), &p.job, same);
                if remove {
                    delete = Some(i);
                } else if clicked {
                    open = Some(p.job.clone());
                }
            }
            if self.store.presets.is_empty() {
                let (r, _) = ui.allocate_exact_size(vec2(area.width(), 96.0), Sense::hover());
                let words = tr(
                    "Scegli le cartelle e quali file spostare, poi «Salva preset»: la prossima volta basterà un clic qui.",
                    "Choose the folders and which files to move, then “Save preset”: next time one click here is enough.",
                );
                paragraph(ui.painter(), pos2(left + 6.0, r.top() + 2.0), Align2::LEFT_TOP, words, body(14.0), c.on_surface_variant, w - 12.0, 5);
            }
            ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
        });
        self.update_button(ui, Rect::from_min_size(pos2(left, area.bottom() - FOOTER + 10.0), vec2(w, 44.0)));
        if self.running.is_some() {
            return;
        }
        if let Some(job) = open {
            self.report = None;
            self.apply(job);
        }
        if let Some(i) = delete {
            let p = self.store.presets.remove(i);
            let ctx = ui.ctx().clone();
            if self.save(&ctx) {
                self.say(&ctx, format!("{} «{}»", tr("Eliminato", "Deleted"), p.name));
                self.snack.1 += 2.0; // a little longer, to leave time for "Undo"
            }
            self.deleted = Some((i, p));
        }
    }

    /// A saved operation. Returns whether it was clicked, and whether its delete button was.
    #[allow(clippy::too_many_arguments)]
    fn card(&self, ui: &mut Ui, left: f32, w: f32, id: Id, name: Option<&str>, job: &Job, same: bool) -> (bool, bool) {
        let c = th();
        let (row, _) = ui.allocate_exact_size(vec2(w, 74.0), Sense::hover());
        let rect = Rect::from_min_size(pos2(left, row.top()), vec2(w, 68.0));
        let route = job.route();
        let what = job.filter.short();
        let spoken = match name {
            Some(n) => n.to_owned(),
            None => format!("{}: {what}, {route}", tr("Ultima operazione", "Last operation")),
        };
        let h = hit(ui, rect, id, &spoken);
        let on = spring_bool(ui.ctx(), id.with("on"), same, EFFECTS);
        let (bg, fg) = (mix(c.surface_container_high, c.secondary_container, on), mix(c.on_surface, c.on_secondary_container, on));
        let soft = mix(c.on_surface_variant, c.on_secondary_container, on);
        fill(ui.painter(), rect, lerp(18.0, 12.0, h.press), state_layer(bg, fg, &h));
        focus_ring(ui, &h.r, rect.shrink(3.0), 15.0);
        let p = ui.painter();
        icon(p, pos2(rect.left() + 26.0, rect.center().y), if name.is_some() { icons::BOOKMARK } else { icons::HISTORY }, 22.0, same, soft);
        let x = rect.left() + 50.0;
        let room = rect.right() - x - if name.is_some() { 44.0 } else { 14.0 };
        let (title, below) = match name {
            Some(n) => (n.to_owned(), format!("{what} · {route}")),
            None => (route, what),
        };
        text(p, pos2(x, rect.top() + 24.0), Align2::LEFT_CENTER, &title, label(15.0), fg, room);
        text(p, pos2(x, rect.top() + 45.0), Align2::LEFT_CENTER, &below, body(13.0), soft, room);
        let mut remove = false;
        if name.is_some() {
            let b = Rect::from_center_size(pos2(rect.right() - 24.0, rect.center().y), vec2(34.0, 34.0));
            remove = icon_button(ui, b, id.with("delete"), icons::DELETE, &format!("{} «{spoken}»", tr("Elimina", "Delete")), Look::Plain);
        }
        let clicked = h.r.clicked();
        let case = if job.filter.case_sensitive { tr(" (maiuscole distinte)", " (case-sensitive)") } else { "" };
        h.r.on_hover_text(format!("{}{case}\n{}\n→ {}", job.filter.shown(), job.source.display(), job.destination.display()));
        (clicked, remove)
    }

    fn choices(&mut self, ui: &mut Ui, area: Rect) {
        let c = th();
        let area = area.shrink2(vec2(0.0, 6.0));
        let w = (area.width() - PAD * 2.0).min(860.0);
        let left = area.center().x - w / 2.0;
        let mut inner = ui.new_child(UiBuilder::new().max_rect(area).id_salt("choices"));
        ScrollArea::vertical().id_salt("choices").auto_shrink(false).show(&mut inner, |ui| {
            let (row, _) = ui.allocate_exact_size(vec2(area.width(), 54.0), Sense::hover());
            text(ui.painter(), pos2(left, row.bottom() - 12.0), Align2::LEFT_BOTTOM, tr("Cartelle", "Folders"), display(20.0), c.on_surface, w);

            let (row, _) = ui.allocate_exact_size(vec2(area.width(), 116.0), Sense::hover());
            let gap = 52.0;
            let cell = vec2((w - gap) / 2.0, row.height());
            let from = Rect::from_min_size(pos2(left, row.top()), cell);
            let to = Rect::from_min_size(pos2(left + cell.x + gap, row.top()), cell);
            icon(ui.painter(), pos2(from.right() + gap / 2.0, row.center().y), icons::ARROW_FORWARD, 28.0, false, c.primary);
            self.folder(ui, from, Side::Source);
            self.folder(ui, to, Side::Destination);

            let (row, _) = ui.allocate_exact_size(vec2(area.width(), 62.0), Sense::hover());
            text(ui.painter(), pos2(left, row.bottom() - 12.0), Align2::LEFT_BOTTOM, tr("Quali file", "Which files"), display(20.0), c.on_surface, w);
            self.types(ui, left, w);
            ui.allocate_exact_size(vec2(10.0, 8.0), Sense::hover());
        });
    }

    fn folder(&mut self, ui: &mut Ui, rect: Rect, side: Side) {
        let c = th();
        let (name, path, glyph, problem) = match side {
            Side::Source => (tr("Da", "From"), &self.source, icons::FOLDER_OPEN, Problem::NoSource),
            Side::Destination => (tr("A", "To"), &self.destination, icons::DRIVE_FILE_MOVE, Problem::NoDestination),
        };
        let wrong = matches!(&self.preview, Preview::Wrong(p) if *p == problem);
        let id = Id::unique(("folder", name));
        let spoken = match side {
            Side::Source => tr("Scegli la cartella sorgente", "Choose the source folder"),
            Side::Destination => tr("Scegli la cartella di destinazione", "Choose the destination folder"),
        };
        let h = hit(ui, rect, id, spoken);
        let chosen = path.is_some();
        let on = spring_bool(ui.ctx(), id.with("on"), chosen, EFFECTS);
        let (bg, fg) = if wrong {
            (c.error_container, c.on_error_container)
        } else {
            (mix(c.surface_container, c.primary_container, on), mix(c.on_surface, c.on_primary_container, on))
        };
        let soft = alpha(fg, 0.78);
        let corner = lerp(24.0, 16.0, h.press);
        fill(ui.painter(), rect, corner, state_layer(bg, fg, &h));
        focus_ring(ui, &h.r, rect, corner);
        let p = ui.painter();
        let x = rect.left() + 20.0;
        let room = rect.width() - 40.0;
        icon(p, pos2(x + 11.0, rect.top() + 29.0), glyph, 22.0, chosen, soft);
        text(p, pos2(x + 30.0, rect.top() + 29.0), Align2::LEFT_CENTER, name, label(14.5), soft, room - 30.0);
        match path {
            Some(path) => {
                text(p, pos2(x, rect.top() + 63.0), Align2::LEFT_CENTER, &folder_name(path), display(19.0), fg, room);
                let below = if wrong { tr("Cartella non trovata", "Folder not found").to_owned() } else { keep_end(p, &path.to_string_lossy(), 13.0, room) };
                text(p, pos2(x, rect.top() + 89.0), Align2::LEFT_CENTER, &below, body(13.0), soft, room);
            }
            None => {
                text(p, pos2(x, rect.top() + 63.0), Align2::LEFT_CENTER, tr("Scegli cartella", "Choose folder"), display(19.0), fg, room);
                let below = match side {
                    Side::Source => tr("Comprese le sottocartelle", "Subfolders included"),
                    Side::Destination => tr("Dove finiranno i file", "Where the files will go"),
                };
                text(p, pos2(x, rect.top() + 89.0), Align2::LEFT_CENTER, below, body(13.0), soft, room);
            }
        }
        let clicked = h.r.clicked();
        if let Some(path) = path {
            h.r.on_hover_text(path.to_string_lossy());
        }
        if clicked && self.running.is_none() {
            let ctx = ui.ctx().clone();
            self.pick(&ctx, side);
        }
    }

    fn types(&mut self, ui: &mut Ui, left: f32, w: f32) {
        let c = th();
        let (tall, gap) = (36.0, 6.0);
        let names = 128.0;
        let busy = self.running.is_some();
        let label_at = |ui: &Ui, y: f32, glyph: &str, name: &str| {
            icon(ui.painter(), pos2(left + 11.0, y), glyph, 21.0, false, c.on_surface_variant);
            text(ui.painter(), pos2(left + 32.0, y), Align2::LEFT_CENTER, name, label(14.5), c.on_surface_variant, names - 36.0);
        };

        // The name first, with the switch for the case beside it, or below it in a small window.
        let case = tr("Distingui maiuscole", "Match case");
        let cw = chip_width(ui, case);
        let beside = w - names - gap - cw >= 200.0;
        let (row, _) = ui.allocate_exact_size(vec2(w, if beside { 48.0 } else { 48.0 + tall + gap }), Sense::hover());
        label_at(ui, row.top() + 21.0, icons::SEARCH, tr("Nome", "Name"));
        let room = if beside { (w - names - gap - cw).min(320.0) } else { w - names };
        let field = Rect::from_min_size(pos2(left + names, row.top()), vec2(room, 42.0));
        let used = !self.word.trim().is_empty();
        let (bg, fg) = if used { (c.primary_container, c.on_primary_container) } else { (c.surface_container_highest, c.on_surface) };
        let hint = tr("Contiene la parola, es. ricevuta", "Contains the word, e.g. receipt");
        edit(ui, field, Id::unique("word"), &mut self.word, hint, tr("Parola nel nome", "Word in the name"), bg, fg, !busy);
        let at = if beside { pos2(field.right() + gap, row.top() + 3.0) } else { pos2(field.left(), field.bottom() + gap) };
        let r = chip(ui, Rect::from_min_size(at, vec2(cw, tall)), Id::unique("case"), case, Role::CheckBox, self.case_sensitive);
        if r.clicked() && !busy {
            self.case_sensitive = !self.case_sensitive;
        }
        r.on_hover_text(if self.case_sensitive {
            tr("«Ricevuta» trova solo «Ricevuta»", "“Receipt” finds only “Receipt”")
        } else {
            tr("«Ricevuta» trova anche «ricevuta» e «RICEVUTA»", "“Receipt” also finds “receipt” and “RECEIPT”")
        });

        for g in formats::groups() {
            // First where each chip goes, then the row as tall as it takes.
            let mut spots = vec![];
            let (mut x, mut line) = (0.0, 0.0);
            for f in g.formats {
                let cw = chip_width(ui, &f.to_uppercase()).max(56.0);
                if x > 0.0 && x + cw > w - names {
                    (x, line) = (0.0, line + 1.0);
                }
                spots.push((vec2(x, line * (tall + gap)), cw));
                x += cw + gap;
            }
            let (row, _) = ui.allocate_exact_size(vec2(w, (line + 1.0) * (tall + gap) + 6.0), Sense::hover());
            label_at(ui, row.top() + tall / 2.0, g.glyph, g.name);
            for (f, (at, cw)) in g.formats.iter().zip(spots) {
                let rect = Rect::from_min_size(pos2(left + names, row.top()) + at, vec2(cw, tall));
                let chosen = self.extension.as_deref() == Some(*f);
                let r = chip(ui, rect, Id::unique(("format", *f)), &f.to_uppercase(), Role::CheckBox, chosen);
                if r.clicked() && !busy {
                    // A second click takes the choice back, to look for a word in files of every type.
                    self.extension = (!chosen).then(|| (*f).to_owned());
                    self.typed.clear();
                }
                if chosen {
                    r.on_hover_text(tr("Clicca di nuovo per togliere il formato", "Click again to remove the type"));
                }
            }
        }

        let (row, _) = ui.allocate_exact_size(vec2(w, 46.0), Sense::hover());
        label_at(ui, row.top() + 21.0, icons::EDIT, tr("Altro", "Other"));
        let field = Rect::from_min_size(pos2(left + names, row.top()), vec2(230.0f32.min(w - names), 42.0));
        let id = Id::unique("other");
        let used = !self.typed.trim().is_empty();
        let valid = formats::clean(&self.typed);
        let bg = if used && valid.is_some() { c.primary_container } else { c.surface_container_highest };
        let fg = if used && valid.is_some() { c.on_primary_container } else { c.on_surface };
        let hint = tr("Scrivi un formato, es. .gcode", "Type a format, e.g. .gcode");
        let name = tr("Altro formato", "Other format");
        if edit(ui, field, id, &mut self.typed, hint, name, bg, fg, !busy) {
            self.extension = formats::clean(&self.typed);
        }
        if used && valid.is_none() {
            let words = tr("Non è un formato valido", "Not a valid format");
            let x = field.right() + 14.0;
            text(ui.painter(), pos2(x, field.center().y), Align2::LEFT_CENTER, words, body(13.5), c.error, left + w - x);
        }
    }

    fn bar(&mut self, ui: &mut Ui, area: Rect) {
        let c = th();
        let ctx = ui.ctx().clone();
        let w = (area.width() - PAD * 2.0).min(860.0);
        let left = area.center().x - w / 2.0;
        ui.painter().hline(left..=left + w, area.top(), Stroke::new(1.0, c.outline_variant));
        let mid = area.top() + area.height() / 2.0;
        // Buttons are placed from the right; what is left of them goes to the words.
        let mut right = left + w;
        let mut place = |wide: f32| {
            let r = Rect::from_min_max(pos2(right - wide, mid - 24.0), pos2(right, mid + 24.0));
            right -= wide + 8.0;
            r
        };

        if let Some(run) = &self.running {
            let p = run.progress.lock().unwrap_or_else(PoisonError::into_inner).clone();
            let stopping = run.cancel.load(Ordering::Relaxed);
            let stop = tr("Interrompi", "Stop");
            if button(ui, place(button_width(ui, stop, true)), Id::unique("stop"), Some(icons::STOP), stop, Look::Tonal, !stopping) {
                run.cancel.store(true, Ordering::Relaxed);
            }
            let room = right - left - 16.0;
            // By size when the files are copied to another disk, by number when they are only renamed.
            let part = if p.total_bytes > 0 { p.bytes as f32 / p.total_bytes as f32 } else { p.done as f32 / p.total.max(1) as f32 };
            let part = spring(&ctx, Id::unique("part"), part.clamp(0.0, 1.0), EFFECTS);
            let words = if p.total == 0 {
                tr("Cerco i file…", "Looking for the files…").to_owned()
            } else {
                format!("{} {} {}", crate::lang::number((p.done + 1).min(p.total)), tr("di", "of"), files(p.total))
            };
            text(ui.painter(), pos2(left, mid - 20.0), Align2::LEFT_CENTER, &words, label(15.0), c.on_surface, room);
            let track = Rect::from_min_size(pos2(left, mid - 5.0), vec2(room, 8.0));
            fill(ui.painter(), track, 4.0, c.secondary_container);
            fill(ui.painter(), Rect::from_min_size(track.min, vec2((track.width() * part).max(8.0), 8.0)), 4.0, c.primary);
            text(ui.painter(), pos2(left, mid + 20.0), Align2::LEFT_CENTER, &p.name, body(13.0), c.on_surface_variant, room);
            return;
        }

        if let Some((report, folder)) = &self.report {
            let ok = tr("Fatto", "Done");
            let closed = button(ui, place(button_width(ui, ok, false)), Id::unique("done"), None, ok, Look::Filled, true);
            if report.moved > 0 {
                let open = tr("Apri cartella", "Open folder");
                if button(ui, place(button_width(ui, open, true)), Id::unique("open"), Some(icons::OPEN_IN_NEW), open, Look::Tonal, true) {
                    let _ = open::that_detached(folder);
                }
            }
            if !report.failed.is_empty() {
                let details = tr("Dettagli", "Details");
                if button(ui, place(button_width(ui, details, false) - 12.0), Id::unique("details"), None, details, Look::Plain, true) {
                    self.sheet = Some((Sheet::Failures, ctx.input(|i| i.time)));
                }
            }
            let bad = !report.failed.is_empty();
            let glyph = if bad { icons::ERROR } else { icons::CHECK_CIRCLE };
            icon(ui.painter(), pos2(left + 16.0, mid), glyph, 32.0, true, if bad { c.error } else { c.primary });
            let (title, below) = summary(report);
            two_lines(ui, left + 44.0, mid, right - left - 52.0, &title, &below, c.on_surface);
            if closed {
                self.report = None;
            }
            return;
        }

        let job = self.job();
        let count = match &self.preview {
            Preview::Ready(f) if job.is_some() => f.files.len(),
            _ => 0,
        };
        let go = if count > 0 { format!("{} {}", tr("Sposta", "Move"), files(count)) } else { tr("Sposta", "Move").to_owned() };
        let go_rect = place(button_width(ui, &go, true));
        let start = button(ui, go_rect, Id::unique("go"), Some(icons::DRIVE_FILE_MOVE), &go, Look::Filled, count > 0);
        if let Some(job) = &job
            && !self.store.presets.iter().any(|p| p.job == *job)
        {
            let keep = tr("Salva preset", "Save preset");
            let id = Id::unique("keep");
            // In a small window the words go to the tooltip.
            let clicked = if w < 520.0 {
                icon_button(ui, place(48.0), id, icons::BOOKMARK_ADD, keep, Look::Tonal)
            } else {
                button(ui, place(button_width(ui, keep, true)), id, Some(icons::BOOKMARK_ADD), keep, Look::Tonal, true)
            };
            if clicked {
                let name = format!("{} {}", job.filter.title(), job.route());
                self.sheet = Some((Sheet::Name(name, job.clone()), ctx.input(|i| i.time)));
            }
        }
        let what = self.filter().map(|f| f.shown()).unwrap_or_default();
        let mut color = c.on_surface;
        let (title, below) = match &self.preview {
            Preview::Idle => {
                let next = match (&self.source, &self.destination) {
                    (None, _) => tr("Scegli la cartella sorgente", "Choose the source folder"),
                    (_, None) => tr("Scegli la cartella di destinazione", "Choose the destination folder"),
                    _ if !self.typed.trim().is_empty() => tr("Correggi il formato", "Correct the type"),
                    _ => tr("Scegli un formato o scrivi una parola", "Choose a type or write a word"),
                };
                (next.to_owned(), String::new())
            }
            Preview::Soon(_) | Preview::Searching(..) => (format!("{} {what}…", tr("Cerco i file", "Looking for")), String::new()),
            Preview::Wrong(p) => {
                color = c.error;
                let words = match p {
                    Problem::NoSource => tr("La cartella sorgente non esiste", "The source folder does not exist"),
                    Problem::NoDestination => tr("La cartella di destinazione non esiste", "The destination folder does not exist"),
                    Problem::SameFolder => tr("Sorgente e destinazione coincidono", "Source and destination are the same"),
                };
                (words.to_owned(), tr("Scegli un'altra cartella", "Choose another folder").to_owned())
            }
            Preview::Ready(f) => {
                let mut below = if f.files.is_empty() { String::new() } else { format!("{} {} {}", size(f.bytes), tr("in", "in"), folders(f.folders)) };
                if f.unreadable > 0 {
                    let words = format!("{} {}", folders(f.unreadable), if f.unreadable == 1 { tr("non leggibile", "not readable") } else { tr("non leggibili", "not readable") });
                    below = if below.is_empty() { words } else { format!("{below} · {words}") };
                }
                if f.files.is_empty() {
                    let none = if self.extension.is_some() { tr("Nessun file", "No files of type") } else { tr("Nessun file", "No files") };
                    (format!("{none} {what}"), below)
                } else if self.destination.is_none() {
                    (format!("{} {what}", files(f.files.len())), tr("Scegli la cartella di destinazione", "Choose the destination folder").to_owned())
                } else {
                    (format!("{} {what}", files(f.files.len())), below)
                }
            }
        };
        two_lines(ui, left, mid, right - left - 8.0, &title, &below, color);
        if start {
            self.begin(&ctx);
        }
    }

    fn sheets(&mut self, ctx: &Context) {
        let c = th();
        let Some((mut sheet, opened)) = self.sheet.take() else { return };
        let close;
        let id = Id::unique(("sheet", opened.to_bits()));
        match &mut sheet {
            Sheet::Name(name, job) => {
                let mut keep = false;
                let over = dialog(ctx, id, opened, vec2(460.0, 236.0), |ui, r| {
                    let r = r.shrink(28.0);
                    text(ui.painter(), r.min, Align2::LEFT_TOP, tr("Salva preset", "Save preset"), display(22.0), c.on_surface, r.width());
                    let field = Rect::from_min_size(pos2(r.left(), r.top() + 46.0), vec2(r.width(), 48.0));
                    let first = ui.data_mut(|d| !std::mem::replace(d.get_temp_mut_or_default::<bool>(id.with("focused")), true));
                    let words = tr("Nome del preset", "Name of the preset");
                    edit(ui, field, id.with("name"), name, words, words, c.surface_container_highest, c.on_surface, true);
                    if first {
                        ui.memory_mut(|m| m.request_focus(id.with("name")));
                    }
                    let taken = self.store.named(name.trim()).is_some();
                    if taken {
                        let words = tr("Esiste già: verrà sostituito", "It exists already and will be replaced");
                        text(ui.painter(), pos2(r.left() + 16.0, field.bottom() + 14.0), Align2::LEFT_CENTER, words, body(13.5), c.on_surface_variant, r.width());
                    }
                    let save = if taken { tr("Sostituisci", "Replace") } else { tr("Salva", "Save") };
                    let w = button_width(ui, save, false);
                    let b = Rect::from_min_max(pos2(r.right() - w, r.bottom() - 44.0), r.max);
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    keep = (button(ui, b, id.with("save"), None, save, Look::Filled, !name.trim().is_empty()) || enter) && !name.trim().is_empty();
                    let cancel = tr("Annulla", "Cancel");
                    let b = Rect::from_min_size(pos2(b.left() - 8.0 - button_width(ui, cancel, false), b.top()), vec2(button_width(ui, cancel, false), 44.0));
                    button(ui, b, id.with("cancel"), None, cancel, Look::Plain, true)
                });
                close = over || keep;
                if keep {
                    self.store.put(Preset { name: name.trim().to_owned(), job: job.clone() });
                    if self.save(ctx) {
                        self.say(ctx, tr("Preset salvato", "Preset saved"));
                    }
                }
            }
            Sheet::Update => close = self.update_sheet(ctx, id, opened),
            Sheet::Failures => {
                let Some((report, _)) = &self.report else { return };
                close = dialog(ctx, id, opened, vec2(600.0, 440.0), |ui, r| {
                    let r = r.shrink(28.0);
                    text(ui.painter(), r.min, Align2::LEFT_TOP, tr("File non spostati", "Files not moved"), display(22.0), c.on_surface, r.width());
                    let list = Rect::from_min_max(pos2(r.left(), r.top() + 44.0), pos2(r.right(), r.bottom() - 60.0));
                    let mut inner = ui.new_child(UiBuilder::new().max_rect(list).id_salt("failures"));
                    ScrollArea::vertical().auto_shrink(false).show_rows(&mut inner, 50.0, report.failed.len(), |ui, rows| {
                        for (file, why) in &report.failed[rows] {
                            let (row, _) = ui.allocate_exact_size(vec2(list.width(), 50.0), Sense::hover());
                            let p = ui.painter();
                            let path = keep_end(p, &file.to_string_lossy(), 14.0, row.width());
                            text(p, pos2(row.left(), row.top() + 14.0), Align2::LEFT_CENTER, &path, body(14.0), c.on_surface, row.width());
                            text(p, pos2(row.left(), row.top() + 33.0), Align2::LEFT_CENTER, why, body(13.0), c.error, row.width());
                        }
                    });
                    let ok = tr("Chiudi", "Close");
                    let b = Rect::from_min_max(pos2(r.right() - button_width(ui, ok, false), r.bottom() - 44.0), r.max);
                    button(ui, b, id.with("close"), None, ok, Look::Filled, true)
                });
            }
        }
        if !close {
            self.sheet = Some((sheet, opened));
        }
    }
}

fn heading(ui: &mut Ui, left: f32, w: f32, words: &str) {
    let (row, _) = ui.allocate_exact_size(vec2(w, 38.0), Sense::hover());
    text(ui.painter(), pos2(left + 6.0, row.bottom() - 9.0), Align2::LEFT_BOTTOM, words, label(14.0), th().on_surface_variant, w);
}

fn two_lines(ui: &Ui, x: f32, mid: f32, room: f32, title: &str, below: &str, color: Color32) {
    let p = ui.painter();
    if below.is_empty() {
        paragraph(p, pos2(x, mid), Align2::LEFT_CENTER, title, label(16.0), color, room, 2);
    } else {
        text(p, pos2(x, mid - 11.0), Align2::LEFT_CENTER, title, label(16.0), color, room);
        text(p, pos2(x, mid + 12.0), Align2::LEFT_CENTER, below, body(13.5), th().on_surface_variant, room);
    }
}

/// A one-line text field. True when the text changed.
#[allow(clippy::too_many_arguments)]
fn edit(ui: &mut Ui, rect: Rect, id: Id, value: &mut String, hint: &str, name: &str, bg: Color32, fg: Color32, enabled: bool) -> bool {
    let focused = ui.memory(|m| m.has_focus(id));
    let t = spring_bool(ui.ctx(), id.with("focus"), focused, EFFECTS);
    fill(ui.painter(), rect, 14.0, bg);
    if t > 0.01 {
        let ring = Stroke::new(2.0, alpha(th().primary, t));
        ui.painter().rect_stroke(rect, crate::widgets::radius(14.0), ring, egui::StrokeKind::Inside);
    }
    let field = rect.shrink2(vec2(16.0, 4.0));
    // In a space of its own, so that what comes next is not moved.
    let r = ui.new_child(UiBuilder::new().max_rect(field).id_salt(id)).add(
        TextEdit::singleline(value)
            .id(id)
            .interactive(enabled)
            .frame(Frame::NONE)
            .font(body(15.0))
            .text_color(fg)
            .align(Align2::LEFT_CENTER)
            .min_size(field.size())
            .desired_width(field.width()),
    );
    if value.is_empty() {
        text(ui.painter(), pos2(field.left() + 2.0, field.center().y), Align2::LEFT_CENTER, hint, body(15.0), alpha(fg, 0.7), field.width());
    }
    r.widget_info(|| WidgetInfo::labeled(Role::TextInput, enabled, name));
    r.changed()
}

/// Shortens a path from its beginning, because its end says more: "…/Images/Camera".
fn keep_end(p: &Painter, path: &str, font: f32, room: f32) -> String {
    if width(p, path, body(font)) <= room {
        return path.to_owned();
    }
    let starts: Vec<usize> = path.char_indices().map(|(i, _)| i).collect();
    let cut = starts.partition_point(|&i| width(p, &format!("…{}", &path[i..]), body(font)) > room);
    // Best from the beginning of a folder name, if one is near.
    let rest = &path[starts.get(cut).copied().unwrap_or(path.len())..];
    let at = rest.find(std::path::MAIN_SEPARATOR).filter(|&i| i < rest.len() / 2).unwrap_or(0);
    format!("…{}", &rest[at..])
}

/// The result in two lines.
fn summary(r: &Report) -> (String, String) {
    let one = r.moved == 1;
    let title = match r.moved {
        0 => tr("Nessun file spostato", "No files moved").to_owned(),
        n => format!("{} {}", files(n), if one { tr("spostato", "moved") } else { tr("spostati", "moved") }),
    };
    let mut notes = vec![];
    if r.disk_full {
        notes.push(tr("il disco è pieno", "the disk is full").to_owned());
    }
    if r.stopped {
        notes.push(tr("interrotto", "stopped").to_owned());
    }
    if r.left > 0 {
        notes.push(format!("{} {}", files(r.left), tr("da spostare", "left")));
    }
    if !r.failed.is_empty() {
        let n = r.failed.len();
        notes.push(format!("{} {}", files(n), if n == 1 { tr("non spostato", "not moved") } else { tr("non spostati", "not moved") }));
    }
    if r.renamed > 0 {
        let n = r.renamed;
        let words = if n == 1 { tr("rinominato", "renamed") } else { tr("rinominati", "renamed") };
        // Why, unless there is something more important to tell.
        let why = if notes.is_empty() { tr(" (nome già presente)", " (name already taken)") } else { "" };
        notes.push(format!("{n} {words}{why}"));
    }
    if r.unreadable > 0 {
        notes.push(format!("{} {}", folders(r.unreadable), tr("da controllare: accesso negato", "could not be opened")));
    }
    let below = notes.join(" · ");
    let mut letters = below.chars();
    let below = letters.next().map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect());
    (title, below)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.updater.start_again();
    }
}

#[cfg(test)]
mod tests;
