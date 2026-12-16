//! The widget window: a clock, the two actions, and an inline settings form.
//!
//! Presentation only. *What* happens is decided by `domain`/`ports`; this
//! module decides *where to draw it* and forwards clicks.

use std::path::Path;
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate, NaiveTime, TimeDelta, Timelike};
use eframe::egui;

use crate::domain::config::{AppConfig, WindowPosition};
use crate::domain::schedule::{Schedule, Slot, SlotStatus, TaskKind};
use crate::icons::{self, Icon};
use crate::platform::WidgetWindow;
use crate::ports::{ConfigStore, Notifier, Reminder, Tray, TrayCommand, UrlOpener};

/// Window width in points; every row is laid out inside this.
const WIDTH: f32 = 296.0;
const PADDING: i8 = 14;
const PADDING_F: f32 = PADDING as f32;
const TIME_FIELD_WIDTH: f32 = 62.0;
const ROW_HEIGHT: f32 = 22.0;
/// The clock only needs to be right to the second; anything faster burns battery.
const TICK: Duration = Duration::from_secs(1);
/// How long a manually raised widget stays above other windows before it goes
/// back to the desktop layer (or until the user focuses it).
const RAISE_HOLD: Duration = Duration::from_secs(8);
/// How long the window must stop moving before its position is worth saving.
const SETTLE: Duration = Duration::from_millis(500);
/// Gap to the right edge of the screen, as a fraction of its width.
const START_MARGIN_RIGHT: f32 = 0.05;
/// Gap to the top edge of the screen, as a fraction of its height.
const START_MARGIN_TOP: f32 = 0.10;
/// How long after its scheduled time a slot may still trigger a reminder. Wide
/// enough to cover a widget started a few minutes late, short enough that a
/// restart hours later does not nag about the morning.
const REMINDER_GRACE_MINUTES: i64 = 15;
/// Corner used only when the work area cannot be read; a small, safe inset.
const FALLBACK_MARGIN: f32 = 16.0;

const BACKGROUND: egui::Color32 = egui::Color32::from_rgb(20, 22, 28);
/// Panel corner radius in points; also shapes the window region.
const PANEL_RADIUS: f32 = PADDING as f32;
const TEXT: egui::Color32 = egui::Color32::from_rgb(232, 236, 244);
const MUTED: egui::Color32 = egui::Color32::from_rgb(148, 156, 170);
const WARN: egui::Color32 = egui::Color32::from_rgb(255, 138, 128);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(46, 96, 190);
const SURFACE: egui::Color32 = egui::Color32::from_rgb(48, 54, 66);

/// How the widget was started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launch {
    /// Started by Windows at sign-in: always in the default corner, on the
    /// desktop layer.
    AutoStart,
    /// Started by the user: where they left it, raised so it is visible.
    Manual,
}

pub struct AttendanceApp<O: UrlOpener, S: ConfigStore> {
    opener: O,
    store: S,
    /// `None` when the notification area is unavailable; the widget still works.
    tray: Option<Box<dyn Tray>>,
    /// `None` when system notifications are unavailable.
    notifier: Option<Box<dyn Notifier>>,
    /// Day each slot last reminded, so a reminder fires at most once a day.
    reminded: [Option<NaiveDate>; 2],
    /// What the widget is actually using.
    config: AppConfig,
    /// Edit buffer, only meaningful while the settings panel is open.
    draft: AppConfig,
    settings_open: bool,
    notice: Option<String>,
    widget: Option<WidgetWindow>,
    /// Position from the config file, used when the window is first placed.
    stored_position: Option<egui::Pos2>,
    /// Set once the window has been given its starting position.
    placed: bool,
    /// Last known focus state, to repaint when winit rewrites the styles.
    focused: Option<bool>,
    /// Last position already on disk, so unchanged moves are not rewritten.
    saved_position: Option<egui::Pos2>,
    /// Most recent position seen and when it last changed.
    observed_position: Option<(egui::Pos2, Instant)>,
    /// Off after a failed load: an unreadable file must not be overwritten by
    /// background bookkeeping such as window moves.
    autosave: bool,
    /// Raise the window on the first frame (manual launch, not auto-start).
    raise_on_start: bool,
    /// While set, the window is kept above other windows instead of being
    /// demoted to the desktop layer.
    raised_until: Option<Instant>,
    /// Last seen config timestamp, to notice edits made outside the widget.
    fingerprint: Option<std::time::SystemTime>,
}

impl<O: UrlOpener, S: ConfigStore> AttendanceApp<O, S> {
    pub fn new(
        opener: O,
        store: S,
        tray: Option<Box<dyn Tray>>,
        notifier: Option<Box<dyn Notifier>>,
    ) -> Self {
        let (config, notice) = match store.load() {
            Ok(config) => (config, None),
            // Never overwrite a file we could not read; show defaults and let the
            // user decide via an explicit Save.
            Err(err) => (
                AppConfig::default(),
                Some(format!("Settings could not be loaded: {err}")),
            ),
        };

        let saved_position = config
            .window_position
            .map(|position| egui::pos2(position.x, position.y));

        let fingerprint = store.fingerprint();

        Self {
            opener,
            store,
            tray,
            notifier,
            reminded: [None; 2],
            draft: config.clone(),
            settings_open: notice.is_some(),
            autosave: notice.is_none(),
            raise_on_start: false,
            raised_until: None,
            fingerprint,
            config,
            notice,
            widget: None,
            stored_position: saved_position,
            placed: false,
            focused: None,
            saved_position,
            observed_position: None,
        }
    }

    /// Applies the start-up rules for a launch.
    ///
    /// A manual start restores the remembered spot and raises the window, since
    /// the user just asked for it. A start at sign-in always uses the default
    /// corner instead: the remembered spot belongs to the previous session, and
    /// after a reboot the desktop should look the same as the first time.
    pub fn launch(mut self, launch: Launch) -> Self {
        match launch {
            Launch::AutoStart => {
                self.stored_position = None;
                self.saved_position = None;
                self.raise_on_start = false;
            }
            Launch::Manual => self.raise_on_start = true,
        }
        self
    }

    fn content(&mut self, ui: &mut egui::Ui) {
        let now = Local::now();
        let minute = NaiveTime::from_hms_opt(now.hour(), now.minute(), 0).unwrap_or(now.time());

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(now.format("%H:%M:%S").to_string())
                    .size(34.0)
                    .strong()
                    .color(TEXT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (icon, tooltip) = if self.settings_open {
                    (Icon::Close, "Close settings")
                } else {
                    (Icon::Settings, "Settings")
                };
                if icon_button(ui, icon, tooltip).clicked() {
                    self.toggle_settings();
                }
            });
        });

        ui.label(
            egui::RichText::new(now.format("%a, %d %b %Y").to_string())
                .size(11.5)
                .color(MUTED),
        );

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);

        self.slot_rows(ui, minute, now.date_naive());
        self.notice_label(ui);

        if self.settings_open {
            self.settings_form(ui);
        }
    }

    fn slot_rows(&mut self, ui: &mut egui::Ui, now: NaiveTime, today: NaiveDate) {
        match Schedule::from_config(&self.config) {
            Ok(schedule) => {
                for slot in schedule.slots() {
                    self.slot_row(ui, slot, now, today);
                    ui.add_space(4.0);
                }
            }
            Err(err) => {
                ui.label(
                    egui::RichText::new(format!("Schedule needs attention: {err}"))
                        .size(11.5)
                        .color(WARN),
                );
            }
        }
    }

    fn slot_row(&mut self, ui: &mut egui::Ui, slot: &Slot, now: NaiveTime, today: NaiveDate) {
        let done = slot.is_done_on(today);
        let status = slot.status(now);
        let actionable = slot.is_actionable() && !done;
        let due = status.is_due() && actionable;

        // The whole row is the button: a bigger target than a small text button,
        // and it keeps the icon, label and hint on one line.
        let sense = if actionable {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_HEIGHT * 1.6), sense);
        let response = if done {
            response.on_hover_text("Already completed today")
        } else if actionable {
            response.on_hover_text("Open the attendance form")
        } else {
            response.on_hover_text("Add the form URL in Settings first")
        };

        if ui.is_rect_visible(rect) {
            let visuals = ui.style().interact(&response);
            let fill = match (done, due, actionable, response.hovered()) {
                (true, ..) => SURFACE.gamma_multiply(0.55),
                (false, true, _, _) => {
                    ACCENT.gamma_multiply(if response.hovered() { 1.2 } else { 1.0 })
                }
                (false, false, true, true) => SURFACE.gamma_multiply(1.3),
                (false, false, true, false) => SURFACE,
                (false, false, false, _) => SURFACE.gamma_multiply(0.6),
            };

            let painter = ui.painter();
            painter.rect(
                rect,
                egui::CornerRadius::same(8),
                fill,
                visuals.bg_stroke,
                egui::StrokeKind::Inside,
            );

            // A completed row shows a check and when it happened; there is no
            // second submission to make that day.
            let (icon, hint) = if done {
                let at = slot
                    .completed
                    .map(|at| at.format("%H:%M").to_string())
                    .unwrap_or_default();
                (Icon::Check, format!("done {at}"))
            } else {
                let icon = match slot.kind {
                    TaskKind::ClockIn => Icon::LogIn,
                    TaskKind::ClockOut => Icon::LogOut,
                };
                (
                    icon,
                    format!("{} · {}", slot.time.format("%H:%M"), describe(status)),
                )
            };

            let text_colour = if actionable { TEXT } else { MUTED };

            paint_icon(
                painter,
                rect.left_center() + egui::vec2(20.0, 0.0),
                16.0,
                icon,
                text_colour,
            );
            painter.text(
                rect.left_center() + egui::vec2(38.0, 0.0),
                egui::Align2::LEFT_CENTER,
                slot.kind.label(),
                egui::FontId::proportional(12.5),
                text_colour,
            );
            painter.text(
                rect.right_center() - egui::vec2(10.0, 0.0),
                egui::Align2::RIGHT_CENTER,
                hint,
                egui::FontId::proportional(11.0),
                if status.is_due() && !done {
                    text_colour
                } else {
                    MUTED
                },
            );
        }

        if response.clicked() {
            self.trigger(slot);
        }
    }

    fn notice_label(&mut self, ui: &mut egui::Ui) {
        let Some(notice) = &self.notice else {
            return;
        };
        ui.add_space(6.0);
        ui.label(egui::RichText::new(notice).size(11.0).color(WARN));
    }

    fn settings_form(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);

        for kind in TaskKind::ALL {
            self.slot_editor(ui, kind);
            ui.add_space(8.0);
        }

        ui.checkbox(
            &mut self.draft.always_on_top,
            egui::RichText::new("Always on top").size(11.5),
        );
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            if icon_button(ui, Icon::Check, "Save").clicked() {
                self.save_draft();
            }
            if icon_button(ui, Icon::Close, "Cancel").clicked() {
                self.cancel_settings();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Icon::Power, "Quit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });

        ui.add_space(6.0);
        let location = self.store.location();
        ui.label(
            egui::RichText::new(display_path(location))
                .size(9.0)
                .color(MUTED),
        )
        .on_hover_text(location.display().to_string());
    }

    fn slot_editor(&mut self, ui: &mut egui::Ui, kind: TaskKind) {
        let slot = draft_slot(&mut self.draft, kind);

        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(kind.label()).size(11.5).color(MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_sized(
                    [TIME_FIELD_WIDTH, ROW_HEIGHT],
                    egui::TextEdit::singleline(&mut slot.time).hint_text("HH:MM"),
                );
            });
        });

        ui.add_sized(
            [ui.available_width(), ROW_HEIGHT],
            egui::TextEdit::singleline(&mut slot.url).hint_text("https://forms.gle/…"),
        );
    }

    fn trigger(&mut self, slot: &Slot) {
        match self.opener.open(&slot.url) {
            Ok(()) => {
                self.notice = None;
                self.complete(slot.kind);
            }
            Err(err) => self.notice = Some(format!("{}: {err}", slot.kind.label())),
        }
    }

    /// Records that the action is done for today and persists it, so the row is
    /// marked done here and in every other instance reading the same config.
    fn complete(&mut self, kind: TaskKind) {
        kind.set_completed(&mut self.config.completed, Some(Local::now().naive_local()));
        self.draft.completed = self.config.completed.clone();
        self.save();
    }

    /// Brings the widget above other windows for a moment, without changing the
    /// configured z-order.
    fn raise(&mut self) {
        if let Some(widget) = self.widget.as_ref() {
            widget.bring_to_front();
        }
        self.raised_until = Some(Instant::now() + RAISE_HOLD);
    }

    /// Persists the current config, unless a failed load forbids writing.
    fn save(&mut self) {
        if !self.autosave {
            return;
        }

        match self.store.save(&self.config) {
            Ok(()) => self.fingerprint = self.store.fingerprint(),
            Err(err) => self.notice = Some(format!("Could not save settings: {err}")),
        }
    }

    /// Picks up changes made outside the widget: a hand-edited file, or a
    /// completion written by a reminder activation in another process.
    fn reload_if_changed(&mut self) {
        // The settings panel owns the config while it is open.
        if self.settings_open {
            return;
        }

        let fingerprint = self.store.fingerprint();
        if fingerprint == self.fingerprint {
            return;
        }

        match self.store.load() {
            Ok(config) => {
                self.config = config;
                self.draft = self.config.clone();
            }
            Err(err) => self.notice = Some(format!("Could not reload settings: {err}")),
        }

        self.fingerprint = fingerprint;
    }

    fn toggle_settings(&mut self) {
        self.settings_open = !self.settings_open;
        if self.settings_open {
            // Re-open from the saved state so abandoned edits never linger.
            self.draft = self.config.clone();
        }
    }

    fn cancel_settings(&mut self) {
        self.settings_open = false;
        self.draft = self.config.clone();
    }

    fn save_draft(&mut self) {
        // The window may have moved and actions may have been completed while the
        // panel was open; those are owned by the tracker and the rows, never by
        // the edit buffer.
        self.draft.window_position = self.config.window_position;
        self.draft.completed = self.config.completed.clone();

        // Save runs the same validation the widget runs, so it cannot accept a
        // schedule the clock would later reject.
        if let Err(err) = Schedule::from_config(&self.draft) {
            self.notice = Some(format!("Not saved: {err}"));
            return;
        }

        match self.store.save(&self.draft) {
            Ok(()) => {
                self.config = self.draft.clone();
                self.settings_open = false;
                self.notice = None;
                // The file on disk is known-good again, so bookkeeping may resume.
                self.autosave = true;
                self.fingerprint = self.store.fingerprint();
            }
            Err(err) => self.notice = Some(format!("Not saved: {err}")),
        }
    }

    /// Grows/shrinks the window to exactly fit the panel, so the transparent
    /// area around the widget never steals clicks from the desktop.
    ///
    /// The *actual* viewport size is compared, not the last requested one: the OS
    /// can resize the window behind our back, and a stale "already requested"
    /// value would then leave the widget collapsed instead of healing it.
    fn sync_window_size(&self, ui: &egui::Ui, panel_height: f32) {
        let wanted = egui::vec2(WIDTH, panel_height);
        let actual = ui
            .ctx()
            .input(|input| input.viewport().inner_rect.map(|rect| rect.size()));

        // A one-point tolerance absorbs the OS rounding points to whole pixels.
        if let Some(actual) = actual
            && (actual - wanted).abs().max_elem() <= 1.0
        {
            return;
        }

        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::InnerSize(wanted));
    }

    /// Places the window on the first frame, then remembers wherever the user
    /// drags it.
    fn track_position(&mut self, ctx: &egui::Context) {
        if !self.placed {
            self.placed = true;

            let scale = ctx
                .input(|input| input.viewport().native_pixels_per_point)
                .unwrap_or_else(|| ctx.pixels_per_point());
            let work_area = crate::platform::work_area(scale);
            let monitor = ctx.input(|input| input.viewport().monitor_size);
            let position = starting_position(work_area, monitor, self.stored_position);

            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(position));
            return;
        }

        let Some(current) = ctx.input(|input| input.viewport().outer_rect.map(|rect| rect.min))
        else {
            return;
        };

        match self.observed_position {
            Some((seen, since)) if seen == current => {
                let settled = since.elapsed() >= SETTLE;
                let released = ctx.input(|input| !input.pointer.any_down());
                if settled && released {
                    self.persist_position(current);
                }
            }
            _ => self.observed_position = Some((current, Instant::now())),
        }
    }

    fn persist_position(&mut self, position: egui::Pos2) {
        if self.saved_position == Some(position) {
            return;
        }

        self.saved_position = Some(position);
        self.config.window_position = Some(WindowPosition {
            x: position.x,
            y: position.y,
        });

        self.save();
    }

    /// Fires one reminder per slot per day, from the scheduled minute until the
    /// grace window closes.
    fn remind_due_slots(&mut self, now: NaiveTime, today: NaiveDate) {
        let Ok(schedule) = Schedule::from_config(&self.config) else {
            return;
        };
        let Some(notifier) = self.notifier.as_ref() else {
            return;
        };

        let grace = TimeDelta::minutes(REMINDER_GRACE_MINUTES);

        for slot in schedule.slots() {
            let index = slot.kind.index();
            if self.reminded[index] == Some(today)
                || slot.is_done_on(today)
                || !slot.is_due_within(now, grace)
            {
                continue;
            }

            // Mark first: a failing notifier must not retry on every repaint.
            self.reminded[index] = Some(today);

            let action = if slot.is_actionable() {
                format!(
                    "Open the form to {}.",
                    if slot.kind == TaskKind::ClockIn {
                        "clock in"
                    } else {
                        "clock out"
                    }
                )
            } else {
                "Add the form URL in the settings.".to_owned()
            };
            let body = format!("It's {}. {action}", slot.time.format("%H:%M"));

            let reminder = Reminder {
                kind: slot.kind,
                title: slot.kind.label(),
                body: &body,
                opens_form: slot.is_actionable(),
            };

            if let Err(err) = notifier.notify(&reminder) {
                self.notice = Some(err.to_string());
            }
        }
    }

    /// Translates a tray menu choice into something `ui` can act on.
    fn drain_tray(&mut self) -> Option<TrayAction> {
        match self.tray.as_ref()?.next_command()? {
            TrayCommand::Open => Some(TrayAction::BringToFront),
            TrayCommand::Exit => Some(TrayAction::Quit),
        }
    }
}

/// What the tray asked for, in UI terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrayAction {
    BringToFront,
    Quit,
}

impl<O: UrlOpener, S: ConfigStore> eframe::App for AttendanceApp<O, S> {
    #[cfg(target_os = "macos")]
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // A desktop-layer widget is reported as occluded whenever a normal
        // window covers it. eframe skips `ui` for occluded windows, which would
        // stop reminders, tray commands and window enforcement; ask for a
        // painted frame and keep the one-second tick alive.
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        ctx.request_repaint();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // The window is opaque; its rounded shape comes from the window region.
        BACKGROUND.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        ui.ctx().request_repaint_after(TICK);

        // One-time: turn the eframe window into a desktop widget.
        if self.widget.is_none() {
            self.widget = frame
                .winit_window()
                .and_then(|window| WidgetWindow::attach(window.as_ref()));
        }
        let keep_raised = self
            .raised_until
            .is_some_and(|until| Instant::now() < until);
        if !keep_raised {
            self.raised_until = None;
        }

        if let Some(widget) = self.widget.as_ref() {
            let radius = (PANEL_RADIUS * ui.ctx().pixels_per_point()).round() as i32;
            widget.enforce(self.config.always_on_top, radius, keep_raised);
        }

        if self.raise_on_start {
            self.raise_on_start = false;
            self.raise();
        }

        self.reload_if_changed();

        let now = Local::now();
        self.remind_due_slots(now.time(), now.date_naive());

        // Focus changes make winit rewrite the decorated window styles; repaint
        // right away so the platform layer can strip the frame again.
        let focused = ui.ctx().input(|input| input.viewport().focused);
        if focused != self.focused {
            self.focused = focused;
            ui.ctx().request_repaint();
        }

        match self.drain_tray() {
            Some(TrayAction::BringToFront) => self.raise(),
            Some(TrayAction::Quit) => {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }

        self.track_position(ui.ctx());

        // Background drag handle; widgets added afterwards sit on top of it.
        let handle = ui.interact(
            ui.max_rect(),
            ui.scope_id().with("drag-handle"),
            egui::Sense::drag(),
        );
        if handle.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        // The panel is the only visible thing; its height decides the window height.
        let panel = egui::Frame::new()
            .fill(BACKGROUND)
            .corner_radius(egui::CornerRadius::same(PANEL_RADIUS as u8))
            .inner_margin(egui::Margin::same(PADDING))
            .show(ui, |ui| {
                ui.set_width(WIDTH - 2.0 * PADDING_F);
                self.content(ui);
            });

        self.sync_window_size(ui, panel.response.rect.height());
    }
}

/// A borderless icon button that follows egui's hover/press styling.
fn icon_button(ui: &mut egui::Ui, icon: Icon, tooltip: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(26.0, 20.0), egui::Sense::click());

    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        ui.painter().rect(
            rect,
            egui::CornerRadius::same(6),
            visuals.weak_bg_fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
        paint_icon(
            ui.painter(),
            rect.center(),
            14.0,
            icon,
            visuals.fg_stroke.color,
        );
    }

    response.on_hover_text(tooltip)
}

/// Strokes one Feather icon, centred on `center`.
fn paint_icon(
    painter: &egui::Painter,
    center: egui::Pos2,
    size: f32,
    icon: Icon,
    colour: egui::Color32,
) {
    let scale = size / icons::VIEWBOX;
    let origin = center - egui::vec2(size / 2.0, size / 2.0);
    let stroke = egui::Stroke::new(icons::STROKE_WIDTH * scale, colour);

    for polyline in icons::polylines(icon) {
        let points = polyline
            .iter()
            .map(|point| origin + egui::vec2(point[0] * scale, point[1] * scale))
            .collect();
        painter.add(egui::Shape::line(points, stroke));
    }
}

/// Where the window goes the first time it is placed.
///
/// A stored position is honoured while it is still on screen; anything else —
/// first run, resolution change, monitor unplugged — falls back to the top-right
/// corner, inset by a fraction of the screen instead of a fixed pixel offset, so
/// the same relative spot is kept at any resolution.
fn starting_position(
    work_area: Option<crate::platform::WorkArea>,
    monitor: Option<egui::Vec2>,
    stored: Option<egui::Pos2>,
) -> egui::Pos2 {
    let on_screen = |position: egui::Pos2| match monitor {
        Some(monitor) => {
            position.x >= 0.0
                && position.y >= 0.0
                && position.x < monitor.x
                && position.y < monitor.y
        }
        // Without a monitor size there is nothing to check against.
        None => true,
    };

    match stored.filter(|position| on_screen(*position)) {
        Some(position) => position,
        None => top_right_corner(work_area),
    }
}

/// Top-right of the usable screen, inset by [`START_MARGIN_RIGHT`] and
/// [`START_MARGIN_TOP`].
fn top_right_corner(work_area: Option<crate::platform::WorkArea>) -> egui::Pos2 {
    match work_area {
        Some(work_area) => egui::pos2(
            work_area.right() - WIDTH - work_area.width * START_MARGIN_RIGHT,
            work_area.top + work_area.height * START_MARGIN_TOP,
        ),
        None => egui::pos2(FALLBACK_MARGIN, FALLBACK_MARGIN),
    }
}

/// Shortens `%APPDATA%\...` so the full path fits inside the widget.
fn display_path(path: &Path) -> String {
    let full = path.display().to_string();
    match std::env::var("APPDATA") {
        Ok(appdata) if !appdata.is_empty() => match full.strip_prefix(&appdata) {
            Some(rest) => format!("%APPDATA%{rest}"),
            None => full,
        },
        _ => full,
    }
}

/// The edit buffer for one kind, mirroring [`TaskKind::config`].
fn draft_slot(draft: &mut AppConfig, kind: TaskKind) -> &mut crate::domain::config::SlotConfig {
    match kind {
        TaskKind::ClockIn => &mut draft.clock_in,
        TaskKind::ClockOut => &mut draft.clock_out,
    }
}

/// Human wording for a slot's relation to the current minute.
fn describe(status: SlotStatus) -> String {
    match status {
        SlotStatus::Upcoming(delta) => format!("in {}", humanize(delta)),
        SlotStatus::Due => "due now".to_owned(),
        SlotStatus::Overdue(delta) => format!("{} overdue", humanize(delta)),
    }
}

fn humanize(delta: TimeDelta) -> String {
    let minutes = delta.num_minutes().max(0);
    let (hours, minutes) = (minutes / 60, minutes % 60);
    match (hours, minutes) {
        (0, 0) => "under a minute".to_owned(),
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::config::SlotConfig;
    use crate::ports::{NotifyError, OpenError, StoreError};
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::path::Path;
    use std::rc::Rc;

    #[test]
    fn humanizes_minutes_hours_and_sub_minute_deltas() {
        assert_eq!(humanize(TimeDelta::seconds(30)), "under a minute");
        assert_eq!(humanize(TimeDelta::minutes(1)), "1m");
        assert_eq!(humanize(TimeDelta::minutes(59)), "59m");
        assert_eq!(humanize(TimeDelta::hours(2)), "2h");
        assert_eq!(humanize(TimeDelta::minutes(130)), "2h 10m");
    }

    #[test]
    fn describes_each_status() {
        assert_eq!(describe(SlotStatus::Due), "due now");
        assert_eq!(
            describe(SlotStatus::Upcoming(TimeDelta::minutes(90))),
            "in 1h 30m"
        );
        assert_eq!(
            describe(SlotStatus::Overdue(TimeDelta::minutes(45))),
            "45m overdue"
        );
    }

    struct FakeOpener {
        opened: RefCell<Vec<String>>,
        result: Result<(), OpenError>,
    }

    impl FakeOpener {
        fn working() -> Self {
            Self {
                opened: RefCell::default(),
                result: Ok(()),
            }
        }
    }

    impl UrlOpener for FakeOpener {
        fn open(&self, url: &str) -> Result<(), OpenError> {
            self.opened.borrow_mut().push(url.to_owned());
            self.result.clone()
        }
    }

    #[derive(Default)]
    struct FakeStore {
        on_disk: RefCell<Option<AppConfig>>,
        saved: RefCell<Vec<AppConfig>>,
        fail_load: bool,
        fingerprint: RefCell<Option<std::time::SystemTime>>,
    }

    impl ConfigStore for FakeStore {
        fn load(&self) -> Result<AppConfig, StoreError> {
            if self.fail_load {
                return Err(StoreError::Parse("config.json: broken".to_owned()));
            }
            Ok(self.on_disk.borrow().clone().unwrap_or_default())
        }

        fn save(&self, config: &AppConfig) -> Result<(), StoreError> {
            self.saved.borrow_mut().push(config.clone());
            Ok(())
        }

        fn location(&self) -> &Path {
            Path::new("C:\\fake\\config.json")
        }

        fn fingerprint(&self) -> Option<std::time::SystemTime> {
            *self.fingerprint.borrow()
        }
    }

    fn configured() -> AppConfig {
        AppConfig {
            clock_in: SlotConfig::new("09:00", "https://forms.gle/in"),
            clock_out: SlotConfig::new("18:00", "https://forms.gle/out"),
            ..AppConfig::default()
        }
    }

    fn app_with(config: AppConfig) -> AttendanceApp<FakeOpener, FakeStore> {
        AttendanceApp::new(
            FakeOpener::working(),
            FakeStore {
                on_disk: RefCell::new(Some(config)),
                ..FakeStore::default()
            },
            None,
            None,
        )
    }

    /// One reminder as the notifier saw it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Sent {
        kind: TaskKind,
        title: String,
        body: String,
        opens_form: bool,
    }

    /// Notifier stand-in that records what would have been shown.
    struct FakeNotifier {
        sent: Rc<RefCell<Vec<Sent>>>,
        fails: bool,
    }

    impl Notifier for FakeNotifier {
        fn notify(&self, reminder: &Reminder<'_>) -> Result<(), NotifyError> {
            self.sent.borrow_mut().push(Sent {
                kind: reminder.kind,
                title: reminder.title.to_owned(),
                body: reminder.body.to_owned(),
                opens_form: reminder.opens_form,
            });
            if self.fails {
                Err(NotifyError("no toast for you".to_owned()))
            } else {
                Ok(())
            }
        }
    }

    fn with_notifier(
        app: &mut AttendanceApp<FakeOpener, FakeStore>,
        fails: bool,
    ) -> Rc<RefCell<Vec<Sent>>> {
        let sent = Rc::new(RefCell::new(Vec::new()));
        app.notifier = Some(Box::new(FakeNotifier {
            sent: Rc::clone(&sent),
            fails,
        }));
        sent
    }

    fn date(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, day).expect("valid date")
    }

    fn time(hours: u32, minutes: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(hours, minutes, 0).expect("valid time")
    }

    /// Records a completion on the given day and time.
    fn completed_at(config: &mut AppConfig, kind: TaskKind, day: &str, time: &str) {
        let at =
            chrono::NaiveDateTime::parse_from_str(&format!("{day}T{time}:00"), "%Y-%m-%dT%H:%M:%S")
                .expect("valid timestamp");
        kind.set_completed(&mut config.completed, Some(at));
    }

    #[test]
    fn clock_in_reminds_once_when_its_time_arrives() {
        let mut app = app_with(configured());
        let sent = with_notifier(&mut app, false);

        app.remind_due_slots(time(9, 0), date(10));

        let sent = sent.borrow();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].kind, TaskKind::ClockIn);
        assert_eq!(sent[0].title, "Clock In");
        assert_eq!(sent[0].body, "It's 09:00. Open the form to clock in.");
        assert!(sent[0].opens_form);
    }

    #[test]
    fn a_reminder_without_a_url_asks_for_one() {
        let mut config = configured();
        config.clock_in.url.clear();
        let mut app = app_with(config);
        let sent = with_notifier(&mut app, false);

        app.remind_due_slots(time(9, 0), date(10));

        let sent = sent.borrow();
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].body,
            "It's 09:00. Add the form URL in the settings."
        );
        assert!(!sent[0].opens_form, "no form to open");
    }

    #[test]
    fn a_completed_slot_is_not_reminded() {
        let mut config = configured();
        completed_at(&mut config, TaskKind::ClockIn, "2026-12-10", "09:02");

        let mut app = app_with(config);
        let sent = with_notifier(&mut app, false);

        app.remind_due_slots(time(9, 0), date(10));

        assert!(sent.borrow().is_empty(), "already clocked in today");
    }

    #[test]
    fn clicking_a_row_marks_it_done_and_persists_that() {
        let mut app = app_with(configured());
        let slot = slot_of(&app, TaskKind::ClockOut);

        app.trigger(&slot);

        let saved = app.store.saved.borrow();
        let last = saved.last().expect("config written");
        assert!(
            last.completed.clock_out.is_some(),
            "completion is persisted, not just drawn"
        );
        assert_eq!(last.completed.clock_in, None);

        // And the row renders as done, which also disables it.
        let schedule = Schedule::from_config(&app.config).unwrap();
        assert!(
            schedule
                .slot(TaskKind::ClockOut)
                .is_done_on(Local::now().date_naive())
        );
    }

    #[test]
    fn a_failed_open_does_not_mark_the_action_done() {
        let mut app = app_with(configured());
        app.opener.result = Err(OpenError("boom".to_owned()));
        let slot = slot_of(&app, TaskKind::ClockIn);

        app.trigger(&slot);

        assert!(app.config.completed.clock_in.is_none());
        assert!(app.store.saved.borrow().is_empty());
    }

    #[test]
    fn an_external_completion_is_picked_up_from_disk() {
        let mut app = app_with(configured());

        let mut updated = configured();
        completed_at(&mut updated, TaskKind::ClockOut, "2026-12-10", "17:52");
        *app.store.on_disk.borrow_mut() = Some(updated);
        *app.store.fingerprint.borrow_mut() = Some(std::time::SystemTime::UNIX_EPOCH);

        app.reload_if_changed();

        assert_eq!(
            app.config.completed.clock_out,
            Some(
                chrono::NaiveDateTime::parse_from_str("2026-12-10T17:52:00", "%Y-%m-%dT%H:%M:%S")
                    .unwrap()
            )
        );
    }

    #[test]
    fn an_open_settings_panel_is_not_overwritten_by_a_reload() {
        let mut app = app_with(configured());
        app.settings_open = true;
        app.draft.clock_in.time = "10:15".to_owned();

        *app.store.on_disk.borrow_mut() = Some(AppConfig::default());
        *app.store.fingerprint.borrow_mut() = Some(std::time::SystemTime::UNIX_EPOCH);

        app.reload_if_changed();

        assert_eq!(app.config.clock_in.time, "09:00", "config untouched");
        assert_eq!(app.draft.clock_in.time, "10:15", "edits untouched");
    }

    #[test]
    fn a_slot_reminds_at_most_once_a_day() {
        let mut app = app_with(configured());
        let sent = with_notifier(&mut app, false);

        app.remind_due_slots(time(9, 0), date(10));
        app.remind_due_slots(time(9, 0), date(10));
        app.remind_due_slots(time(9, 14), date(10));

        assert_eq!(sent.borrow().len(), 1, "no repeats within the day");
    }

    #[test]
    fn clock_out_has_its_own_reminder() {
        let mut app = app_with(configured());
        let sent = with_notifier(&mut app, false);

        app.remind_due_slots(time(9, 0), date(10));
        app.remind_due_slots(time(18, 0), date(10));

        let sent = sent.borrow();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].kind, TaskKind::ClockOut);
        assert_eq!(sent[1].title, "Clock Out");
    }

    #[test]
    fn nothing_is_reminded_before_the_time_or_after_the_grace() {
        let mut app = app_with(configured());
        let sent = with_notifier(&mut app, false);

        app.remind_due_slots(time(8, 59), date(10));
        app.remind_due_slots(
            time(9, 0) + TimeDelta::minutes(REMINDER_GRACE_MINUTES + 1),
            date(10),
        );

        assert!(sent.borrow().is_empty());
    }

    #[test]
    fn the_next_day_reminds_again() {
        let mut app = app_with(configured());
        let sent = with_notifier(&mut app, false);

        app.remind_due_slots(time(9, 0), date(10));
        app.remind_due_slots(time(9, 0), date(11));

        assert_eq!(sent.borrow().len(), 2);
    }

    #[test]
    fn a_failing_notifier_is_reported_and_not_retried() {
        let mut app = app_with(configured());
        let sent = with_notifier(&mut app, true);

        app.remind_due_slots(time(9, 0), date(10));
        assert_eq!(sent.borrow().len(), 1);
        assert!(app.notice.unwrap().contains("no toast for you"));

        app.notice = None;
        app.remind_due_slots(time(9, 1), date(10));
        assert_eq!(sent.borrow().len(), 1, "no retry on the next repaint");
    }

    #[test]
    fn without_a_notifier_nothing_happens() {
        let mut app = app_with(configured());
        app.remind_due_slots(time(9, 0), date(10));
        assert!(app.notifier.is_none());
        assert!(app.notice.is_none());
    }

    /// Tray stand-in that hands out pre-programmed menu choices.
    struct FakeTray {
        commands: RefCell<VecDeque<TrayCommand>>,
    }

    impl FakeTray {
        fn with(commands: impl IntoIterator<Item = TrayCommand>) -> Box<dyn Tray> {
            Box::new(Self {
                commands: RefCell::new(commands.into_iter().collect()),
            })
        }
    }

    impl Tray for FakeTray {
        fn next_command(&self) -> Option<TrayCommand> {
            self.commands.borrow_mut().pop_front()
        }
    }

    fn slot_of(app: &AttendanceApp<FakeOpener, FakeStore>, kind: TaskKind) -> Slot {
        Schedule::from_config(&app.config)
            .expect("test config is valid")
            .slot(kind)
            .clone()
    }

    #[test]
    fn load_failure_keeps_defaults_opens_settings_and_stays_quiet_on_disk() {
        let store = FakeStore {
            fail_load: true,
            ..FakeStore::default()
        };
        let app = AttendanceApp::new(FakeOpener::working(), store, None, None);

        assert_eq!(app.config, AppConfig::default());
        assert!(app.settings_open, "the user must be able to fix the file");
        assert!(app.notice.unwrap().contains("could not be loaded"));
        assert!(app.store.saved.borrow().is_empty(), "must not clobber");
    }

    #[test]
    fn trigger_opens_the_slots_url_and_clears_a_previous_notice() {
        let mut app = app_with(configured());
        app.notice = Some("stale".to_owned());

        app.trigger(&slot_of(&app, TaskKind::ClockOut));

        assert_eq!(
            *app.opener.opened.borrow(),
            vec!["https://forms.gle/out".to_owned()]
        );
        assert!(app.notice.is_none());
    }

    #[test]
    fn trigger_surfaces_the_opener_error_by_task_name() {
        let mut app = app_with(configured());
        app.opener.result = Err(OpenError("boom".to_owned()));

        app.trigger(&slot_of(&app, TaskKind::ClockIn));

        let notice = app.notice.unwrap();
        assert!(notice.starts_with("Clock In:"), "got {notice}");
        assert!(notice.contains("boom"));
    }

    #[test]
    fn save_rejects_an_invalid_time_without_touching_config_or_disk() {
        let mut app = app_with(configured());
        app.settings_open = true;
        app.draft.clock_out.time = "25:99".to_owned();

        app.save_draft();

        assert!(app.settings_open, "panel stays open for correction");
        assert!(app.notice.unwrap().starts_with("Not saved:"));
        assert_eq!(app.config, configured());
        assert!(app.store.saved.borrow().is_empty());
    }

    #[test]
    fn save_persists_the_draft_and_closes_the_panel() {
        let mut app = app_with(configured());
        app.settings_open = true;
        app.draft.clock_in.url = "https://forms.gle/new".to_owned();

        app.save_draft();

        assert!(!app.settings_open);
        assert!(app.notice.is_none());
        assert_eq!(app.config.clock_in.url, "https://forms.gle/new");
        assert_eq!(app.store.saved.borrow().as_slice(), [app.config.clone()]);
    }

    #[test]
    fn cancelling_and_reopening_discards_unsaved_edits() {
        let mut app = app_with(configured());
        app.settings_open = true;
        app.draft.clock_in.time = "10:15".to_owned();

        app.cancel_settings();
        app.toggle_settings();

        assert_eq!(app.draft, app.config);
    }

    #[test]
    fn position_is_written_once_per_actual_move() {
        let mut app = app_with(configured());

        app.persist_position(egui::pos2(10.0, 20.0));
        app.persist_position(egui::pos2(10.0, 20.0));

        assert_eq!(
            app.store.saved.borrow().len(),
            1,
            "repeated frames must not keep writing the same position"
        );
        assert_eq!(
            app.config.window_position,
            Some(WindowPosition { x: 10.0, y: 20.0 })
        );
    }

    #[test]
    fn saves_are_disabled_after_a_failed_load_until_a_manual_save() {
        let mut app = AttendanceApp::new(
            FakeOpener::working(),
            FakeStore {
                fail_load: true,
                ..FakeStore::default()
            },
            None,
            None,
        );

        app.persist_position(egui::pos2(1.0, 2.0));
        assert!(
            app.store.saved.borrow().is_empty(),
            "background bookkeeping must not overwrite the broken file"
        );

        app.save_draft();
        assert_eq!(app.store.saved.borrow().len(), 1);

        app.persist_position(egui::pos2(3.0, 4.0));
        assert_eq!(app.store.saved.borrow().len(), 2);
    }

    #[test]
    fn saving_settings_never_writes_a_stale_window_position() {
        let mut app = app_with(configured());
        app.persist_position(egui::pos2(50.0, 60.0));
        app.settings_open = true;
        app.draft.window_position = None; // as if the draft was cloned before the move

        app.save_draft();

        assert_eq!(
            app.config.window_position,
            Some(WindowPosition { x: 50.0, y: 60.0 })
        );
        assert_eq!(app.store.saved.borrow().last(), Some(&app.config));
    }

    fn area(left: f32, top: f32, width: f32, height: f32) -> crate::platform::WorkArea {
        crate::platform::WorkArea {
            left,
            top,
            width,
            height,
        }
    }

    /// The requirement, stated as an invariant: 5% of the screen width separates
    /// the widget from the right edge and 10% of the height from the top, whatever
    /// the resolution is.
    fn assert_top_right_inset(work_area: crate::platform::WorkArea) {
        let position = starting_position(Some(work_area), None, None);

        let gap_to_right = work_area.right() - (position.x + WIDTH);
        let gap_to_top = position.y - work_area.top;

        assert!(
            (gap_to_right - work_area.width * START_MARGIN_RIGHT).abs() < 0.01,
            "right gap {gap_to_right} should be 5% of {}",
            work_area.width
        );
        assert!(
            (gap_to_top - work_area.height * START_MARGIN_TOP).abs() < 0.01,
            "top gap {gap_to_top} should be 10% of {}",
            work_area.height
        );
    }

    #[test]
    fn first_run_lands_top_right_with_the_configured_insets() {
        for (width, height) in [
            (1024.0, 600.0),
            (1366.0, 728.0),
            (1920.0, 1040.0),
            (3840.0, 2120.0),
        ] {
            assert_top_right_inset(area(0.0, 0.0, width, height));
        }
    }

    #[test]
    fn the_inset_is_measured_from_the_work_area_not_the_screen_edge() {
        // Taskbar docked left: the usable area starts 48 points in.
        assert_top_right_inset(area(48.0, 0.0, 1872.0, 1080.0));
        // Taskbar docked top: the usable area starts 40 points down.
        assert_top_right_inset(area(0.0, 40.0, 1920.0, 1040.0));
    }

    #[test]
    fn the_inset_matches_concrete_screen_coordinates() {
        // 1024x600 at (0,0): 1024 - 296 - 51.2 = 676.8 and 0.1 * 600 = 60.
        assert_eq!(
            starting_position(Some(area(0.0, 0.0, 1024.0, 600.0)), None, None),
            egui::pos2(676.8, 60.0)
        );
    }

    #[test]
    fn a_manual_launch_restores_the_remembered_position_and_raises() {
        let mut config = configured();
        config.window_position = Some(WindowPosition { x: 200.0, y: 150.0 });
        let app = app_with(config).launch(Launch::Manual);

        assert_eq!(app.stored_position, Some(egui::pos2(200.0, 150.0)));
        assert_eq!(app.saved_position, Some(egui::pos2(200.0, 150.0)));
        assert!(app.raise_on_start);
    }

    #[test]
    fn an_autostart_ignores_the_remembered_position() {
        let mut config = configured();
        config.window_position = Some(WindowPosition { x: 200.0, y: 150.0 });
        let app = app_with(config).launch(Launch::AutoStart);

        assert_eq!(
            app.stored_position, None,
            "after a reboot the widget goes back to its default corner"
        );
        assert_eq!(app.saved_position, None, "the new spot is persisted afresh");
        assert!(!app.raise_on_start, "auto-start stays on the desktop layer");
    }

    #[test]
    fn a_stored_position_still_on_screen_is_kept() {
        let stored = egui::pos2(500.0, 300.0);
        assert_eq!(
            starting_position(
                Some(area(0.0, 0.0, 1920.0, 1040.0)),
                Some(egui::vec2(1920.0, 1080.0)),
                Some(stored)
            ),
            stored
        );
    }

    #[test]
    fn a_stored_position_off_screen_falls_back_to_the_top_right() {
        let monitor = Some(egui::vec2(1920.0, 1080.0));
        let work_area = area(0.0, 0.0, 1920.0, 1040.0);

        for stored in [
            egui::pos2(-200.0, 100.0), // monitor unplugged from the left
            egui::pos2(4000.0, 100.0), // desktop shrank to the right
            egui::pos2(100.0, 2000.0), // desktop shrank downwards
        ] {
            assert_top_right_inset(work_area);
            assert_ne!(
                starting_position(Some(work_area), monitor, Some(stored)),
                stored,
                "{stored:?} would leave the widget unreachable"
            );
        }
    }

    #[test]
    fn an_unknown_monitor_size_leaves_a_stored_position_alone() {
        let stored = egui::pos2(42.0, 43.0);
        assert_eq!(
            starting_position(Some(area(0.0, 0.0, 1920.0, 1040.0)), None, Some(stored)),
            stored
        );
    }

    #[test]
    fn without_a_work_area_the_widget_still_lands_inside_the_screen() {
        assert_eq!(
            starting_position(None, None, None),
            egui::pos2(FALLBACK_MARGIN, FALLBACK_MARGIN)
        );
    }

    #[test]
    fn tray_open_asks_to_come_to_the_front() {
        let mut app = app_with(configured());
        app.tray = Some(FakeTray::with([TrayCommand::Open]));

        assert_eq!(app.drain_tray(), Some(TrayAction::BringToFront));
        assert_eq!(app.drain_tray(), None, "each menu choice is handled once");
    }

    #[test]
    fn tray_exit_asks_to_quit() {
        let mut app = app_with(configured());
        app.tray = Some(FakeTray::with([TrayCommand::Exit]));

        assert_eq!(app.drain_tray(), Some(TrayAction::Quit));
    }

    #[test]
    fn missing_tray_is_not_an_error() {
        let mut app = app_with(configured());
        assert!(app.tray.is_none());
        assert_eq!(app.drain_tray(), None);
    }

    #[test]
    fn draft_editing_hits_the_right_slot() {
        let mut draft = AppConfig::default();
        draft_slot(&mut draft, TaskKind::ClockIn).time = "08:00".to_owned();
        assert_eq!(draft.clock_in.time, "08:00");
        assert_eq!(draft.clock_out.time, "18:00");
    }
}
