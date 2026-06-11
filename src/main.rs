use evdev::{InputEventKind, Key};
use gtk::cairo;
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use ksni::blocking::TrayMethods as _;
use ksni::menu::{CheckmarkItem, RadioGroup, RadioItem, StandardItem, SubMenu};
use rand::Rng;
use serde::Deserialize;
use std::cell::RefCell;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const PET_SIZE: i32 = 174;
const BUBBLE_SPACE: i32 = 38;
const PET_WINDOW_HEIGHT: i32 = PET_SIZE + BUBBLE_SPACE;
const KEYBOARD_IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const FADE_STEP: f64 = 0.035;
const WALK_INTERVAL_OPTIONS: &[(&str, &str, Duration)] = &[
    ("5s", "5s", Duration::from_secs(5)),
    ("10s", "10s", Duration::from_secs(10)),
    ("30s", "30s", Duration::from_secs(30)),
    ("1m", "1m", Duration::from_secs(60)),
    ("5m", "5m", Duration::from_secs(5 * 60)),
    ("10m", "10m", Duration::from_secs(10 * 60)),
    ("15m", "15m", Duration::from_secs(15 * 60)),
    ("30m", "30m", Duration::from_secs(30 * 60)),
];
const PET_OPTIONS: &[PetKind] = &[
    PetKind::Dino,
    PetKind::Ghost,
    PetKind::Octopus,
    PetKind::Virus,
    PetKind::Dustball,
    PetKind::Plumber,
    PetKind::Blackhole,
];
const WALK_SPEED_OPTIONS: &[WalkSpeed] = &[WalkSpeed::Slow, WalkSpeed::Normal, WalkSpeed::Fast];

#[derive(Debug, Deserialize)]
struct PetManifest {
    id: String,
    name: String,
    sprite_size: [u32; 2],
    scale: u32,
}

#[derive(Clone)]
struct MonitorInfo {
    monitor: gdk::Monitor,
    bounds: MonitorBounds,
}

#[derive(Clone, Copy)]
struct MonitorBounds {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

enum PetCommand {
    SetPetKind(PetKind),
    SetVisible(bool),
    SetWandering(bool),
    SetWalkInterval(Duration),
    SetWalkSpeed(WalkSpeed),
    Jump,
    Quit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PetKind {
    Dino,
    Ghost,
    Octopus,
    Virus,
    Dustball,
    Plumber,
    Blackhole,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WalkSpeed {
    Slow,
    Normal,
    Fast,
}

impl WalkSpeed {
    fn id(self) -> &'static str {
        match self {
            Self::Slow => "slow",
            Self::Normal => "normal",
            Self::Fast => "fast",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Slow => "Slow",
            Self::Normal => "Normal",
            Self::Fast => "Fast",
        }
    }

    fn duration(self) -> Duration {
        match self {
            Self::Slow => Duration::from_millis(4200),
            Self::Normal => Duration::from_millis(2600),
            Self::Fast => Duration::from_millis(1400),
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        match id {
            "slow" => Some(Self::Slow),
            "normal" => Some(Self::Normal),
            "fast" => Some(Self::Fast),
            _ => None,
        }
    }
}

impl PetKind {
    fn id(self) -> &'static str {
        match self {
            Self::Dino => "dino",
            Self::Ghost => "ghost",
            Self::Octopus => "octopus",
            Self::Virus => "virus",
            Self::Dustball => "dustball",
            Self::Plumber => "plumber",
            Self::Blackhole => "blackhole",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Dino => "Dino",
            Self::Ghost => "Ghost",
            Self::Octopus => "Octopus",
            Self::Virus => "Virus",
            Self::Dustball => "Dustball",
            Self::Plumber => "Plumber",
            Self::Blackhole => "Blackhole",
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        match id {
            "dino" => Some(Self::Dino),
            "ghost" => Some(Self::Ghost),
            "octopus" => Some(Self::Octopus),
            "virus" => Some(Self::Virus),
            "dustball" => Some(Self::Dustball),
            "plumber" => Some(Self::Plumber),
            "blackhole" => Some(Self::Blackhole),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
struct Settings {
    pet_kind: PetKind,
    pet_visible: bool,
    wandering_enabled: bool,
    walk_interval: Duration,
    walk_speed: WalkSpeed,
    bottom_margin: i32,
    right_margin: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            pet_kind: PetKind::Dino,
            pet_visible: true,
            wandering_enabled: true,
            walk_interval: Duration::from_secs(15 * 60),
            walk_speed: WalkSpeed::Normal,
            bottom_margin: 40,
            right_margin: 80,
        }
    }
}

impl Settings {
    fn from_state(state: &PetState) -> Self {
        Self {
            pet_kind: state.pet_kind,
            pet_visible: state.pet_visible,
            wandering_enabled: state.wandering_enabled,
            walk_interval: state.walk_interval,
            walk_speed: state.walk_speed,
            bottom_margin: state.bottom_margin,
            right_margin: state.right_margin,
        }
    }
}

#[derive(Debug)]
struct PetState {
    pet_kind: PetKind,
    bottom_margin: i32,
    right_margin: i32,
    drag_start_bottom: i32,
    drag_start_right: i32,
    facing_right: bool,
    happy_until: Option<Instant>,
    bounce_until: Option<Instant>,
    walking: bool,
    walk_phase: u8,
    next_walk: Instant,
    walk_until: Option<Instant>,
    active_walk_duration: Duration,
    screen_width: i32,
    screen_height: i32,
    walk_start_x: f64,
    walk_start_y: f64,
    walk_target_x: f64,
    walk_target_y: f64,
    active_monitor_index: usize,
    wandering_enabled: bool,
    walk_interval: Duration,
    walk_speed: WalkSpeed,
    pet_visible: bool,
    pet_opacity: f64,
    last_keyboard_input: Instant,
    typing_phrase: Option<String>,
    typing_until: Option<Instant>,
    settings_dirty: bool,
}

impl PetState {
    fn new(settings: Settings) -> Self {
        let now = Instant::now();
        let mut state = Self {
            pet_kind: settings.pet_kind,
            bottom_margin: settings.bottom_margin,
            right_margin: settings.right_margin,
            drag_start_bottom: 40,
            drag_start_right: 80,
            facing_right: true,
            happy_until: None,
            bounce_until: None,
            walking: false,
            walk_phase: 0,
            next_walk: now,
            walk_until: None,
            active_walk_duration: settings.walk_speed.duration(),
            screen_width: PET_SIZE,
            screen_height: PET_WINDOW_HEIGHT,
            walk_start_x: 0.0,
            walk_start_y: 0.0,
            walk_target_x: 0.0,
            walk_target_y: 0.0,
            active_monitor_index: 0,
            wandering_enabled: settings.wandering_enabled,
            walk_interval: settings.walk_interval,
            walk_speed: settings.walk_speed,
            pet_visible: settings.pet_visible,
            pet_opacity: 1.0,
            last_keyboard_input: now,
            typing_phrase: None,
            typing_until: None,
            settings_dirty: false,
        };
        state.schedule_next_walk(now);
        state
    }

    fn jump(&mut self) {
        let now = Instant::now();
        self.happy_until = Some(now + Duration::from_millis(1200));
        self.bounce_until = Some(now + Duration::from_millis(520));
    }

    fn typing_pulse(&mut self) {
        let phrases = ["grr", "@!#%", "roar", "gao"];
        let phrase = phrases[rand::rng().random_range(0..phrases.len())];
        let now = Instant::now();
        self.last_keyboard_input = now;
        self.pet_opacity = 1.0;
        self.typing_phrase = Some(phrase.to_string());
        self.typing_until = Some(now + Duration::from_millis(850));
        self.happy_until = Some(now + Duration::from_millis(1200));
    }

    fn start_walk(&mut self, monitor_bounds: &[MonitorBounds]) -> Option<usize> {
        if monitor_bounds.is_empty() {
            return None;
        }

        let mut rng = rand::rng();
        let current_monitor_index = self
            .active_monitor_index
            .min(monitor_bounds.len().saturating_sub(1));
        let target_monitor_index = random_monitor_index(monitor_bounds, &mut rng);
        let current_bounds = monitor_bounds[current_monitor_index];
        let target_bounds = monitor_bounds[target_monitor_index];
        let (start_x, start_y) = self.global_position(current_bounds);
        self.walk_start_x = start_x;
        self.walk_start_y = start_y;
        self.walk_target_x = rng.random_range(
            f64::from(target_bounds.x)..=f64::from(target_bounds.x + target_bounds.max_pet_x()),
        );
        self.walk_target_y = rng.random_range(
            f64::from(target_bounds.y)..=f64::from(target_bounds.y + target_bounds.max_pet_y()),
        );
        let walk_distance =
            (self.walk_target_x - self.walk_start_x).hypot(self.walk_target_y - self.walk_start_y);
        let duration_scale = (walk_distance / 420.0).clamp(1.0, 4.0);
        self.walking = true;
        self.walk_phase = 0;
        let now = Instant::now();
        self.active_walk_duration = self.walk_speed.duration().mul_f64(duration_scale);
        self.walk_until = Some(now + self.active_walk_duration);
        None
    }

    fn tick(&mut self, monitor_bounds: &[MonitorBounds]) -> Option<usize> {
        let now = Instant::now();
        let mut changed_monitor = None;
        self.happy_until = self.happy_until.filter(|until| *until > now);
        self.bounce_until = self.bounce_until.filter(|until| *until > now);
        self.typing_until = self.typing_until.filter(|until| *until > now);
        if self.typing_until.is_none() {
            self.typing_phrase = None;
        }
        self.update_idle_fade(now);

        if self.wandering_enabled && !self.walking && now >= self.next_walk {
            changed_monitor = self.start_walk(monitor_bounds);
        }

        if let Some(walk_until) = self.walk_until {
            if now >= walk_until {
                changed_monitor = self.set_global_position(
                    monitor_bounds,
                    self.walk_target_x,
                    self.walk_target_y,
                );
                self.walking = false;
                self.walk_until = None;
                self.walk_phase = 0;
                self.settings_dirty = true;
                self.schedule_next_walk(now);
            } else {
                let duration = walk_until.duration_since(now).as_millis() as f64;
                let total = self.active_walk_duration.as_millis() as f64;
                let progress = 1.0 - (duration / total).clamp(0.0, 1.0);
                let x = lerp_f64(self.walk_start_x, self.walk_target_x, progress);
                let y = lerp_f64(self.walk_start_y, self.walk_target_y, progress);
                changed_monitor = self.set_global_position(monitor_bounds, x, y);
                self.walk_phase = ((progress * 8.0) as u8) % 4;
            }
        }

        changed_monitor
    }

    fn bounce_offset(&self) -> i32 {
        let Some(until) = self.bounce_until else {
            return 0;
        };
        let remaining = until.duration_since(Instant::now()).as_millis() as f64;
        let progress = 1.0 - (remaining / 520.0).clamp(0.0, 1.0);
        let arc = (std::f64::consts::PI * progress).sin();
        (arc * 48.0) as i32
    }

    fn set_screen_bounds(&mut self, screen_width: i32, screen_height: i32) {
        self.screen_width = screen_width.max(PET_SIZE);
        self.screen_height = screen_height.max(PET_WINDOW_HEIGHT);
        self.keep_on_screen();
    }

    fn set_active_monitor(&mut self, index: usize, bounds: MonitorBounds) {
        self.active_monitor_index = index;
        self.set_screen_bounds(bounds.width, bounds.height);
    }

    fn update_facing(&mut self) {
        let split_margin = (self.screen_width - PET_SIZE).max(0) / 2;
        self.facing_right = self.right_margin > split_margin;
    }

    fn set_walk_interval(&mut self, interval: Duration) {
        self.walk_interval = interval;
        self.schedule_next_walk(Instant::now());
        self.settings_dirty = true;
    }

    fn set_walk_speed(&mut self, speed: WalkSpeed) {
        self.walk_speed = speed;
        self.settings_dirty = true;
    }

    fn set_pet_kind(&mut self, pet_kind: PetKind) {
        self.pet_kind = pet_kind;
        self.settings_dirty = true;
    }

    fn set_visible(&mut self, visible: bool) {
        self.pet_visible = visible;
        self.settings_dirty = true;
    }

    fn set_wandering(&mut self, enabled: bool) {
        self.wandering_enabled = enabled;
        self.schedule_next_walk(Instant::now());
        self.settings_dirty = true;
    }

    fn schedule_next_walk(&mut self, now: Instant) {
        self.next_walk = now + self.walk_interval;
    }

    fn keep_on_screen(&mut self) {
        let (max_right, max_bottom) = self.max_margins();
        self.right_margin = self.right_margin.clamp(0, max_right);
        self.bottom_margin = self.bottom_margin.clamp(0, max_bottom);
    }

    fn max_margins(&self) -> (i32, i32) {
        (
            (self.screen_width - PET_SIZE).max(0),
            (self.screen_height - PET_WINDOW_HEIGHT).max(0),
        )
    }

    fn update_idle_fade(&mut self, now: Instant) {
        let target = if now.duration_since(self.last_keyboard_input) >= KEYBOARD_IDLE_TIMEOUT {
            0.0
        } else {
            1.0
        };

        if self.pet_opacity < target {
            self.pet_opacity = (self.pet_opacity + FADE_STEP).min(target);
        } else if self.pet_opacity > target {
            self.pet_opacity = (self.pet_opacity - FADE_STEP).max(target);
        }
    }

    fn global_position(&self, bounds: MonitorBounds) -> (f64, f64) {
        let x = bounds.x + self.screen_width - PET_SIZE - self.right_margin;
        let y = bounds.y + self.screen_height - PET_WINDOW_HEIGHT - self.bottom_margin;
        (f64::from(x), f64::from(y))
    }

    fn set_global_position(&mut self, monitors: &[MonitorBounds], x: f64, y: f64) -> Option<usize> {
        let monitor_index = monitor_index_for_pet(monitors, x, y)?;
        let changed_monitor = monitor_index != self.active_monitor_index;
        let bounds = monitors[monitor_index];
        self.active_monitor_index = monitor_index;
        self.set_screen_bounds(bounds.width, bounds.height);

        let local_x = (x.round() as i32 - bounds.x).clamp(0, bounds.max_pet_x());
        let local_y = (y.round() as i32 - bounds.y).clamp(0, bounds.max_pet_y());
        self.right_margin = bounds.max_pet_x() - local_x;
        self.bottom_margin = bounds.max_pet_y() - local_y;

        changed_monitor.then_some(monitor_index)
    }
}

impl MonitorBounds {
    fn max_pet_x(self) -> i32 {
        (self.width - PET_SIZE).max(0)
    }

    fn max_pet_y(self) -> i32 {
        (self.height - PET_WINDOW_HEIGHT).max(0)
    }

    fn pet_area(self) -> i64 {
        i64::from(self.max_pet_x().max(1)) * i64::from(self.max_pet_y().max(1))
    }

    fn contains_pet_center(self, x: f64, y: f64) -> bool {
        let center_x = x + f64::from(PET_SIZE) / 2.0;
        let center_y = y + f64::from(PET_WINDOW_HEIGHT) / 2.0;
        center_x >= f64::from(self.x)
            && center_x < f64::from(self.x + self.width)
            && center_y >= f64::from(self.y)
            && center_y < f64::from(self.y + self.height)
    }

    fn distance_to_pet_center(self, x: f64, y: f64) -> f64 {
        let center_x = x + f64::from(PET_SIZE) / 2.0;
        let center_y = y + f64::from(PET_WINDOW_HEIGHT) / 2.0;
        let nearest_x = center_x.clamp(f64::from(self.x), f64::from(self.x + self.width));
        let nearest_y = center_y.clamp(f64::from(self.y), f64::from(self.y + self.height));
        (center_x - nearest_x).hypot(center_y - nearest_y)
    }
}

fn main() -> glib::ExitCode {
    let manifest = load_manifest("assets/pets/dino/manifest.json");
    println!(
        "Loaded pet: {} ({}, {}x{}, scale {})",
        manifest.name,
        manifest.id,
        manifest.sprite_size[0],
        manifest.sprite_size[1],
        manifest.scale
    );

    let app = gtk::Application::builder()
        .application_id("dev.tangonine.rust-pet")
        .build();

    app.connect_activate(build_ui);
    app.run()
}

fn build_ui(app: &gtk::Application) {
    install_css();

    let settings = load_settings();
    let state = Rc::new(RefCell::new(PetState::new(settings.clone())));
    let typing_events = start_typing_listener();
    let (command_tx, command_rx) = mpsc::channel();
    let tray_handle = start_status_notifier(command_tx, &settings);
    let monitors = available_monitors();
    if let Some(active_monitor_index) = selected_monitor_index(&monitors) {
        let active_monitor = &monitors[active_monitor_index];
        state
            .borrow_mut()
            .set_active_monitor(active_monitor_index, active_monitor.bounds);
    }
    let pet_window = build_pet_window(
        app,
        Rc::clone(&state),
        active_monitor(&monitors, state.borrow().active_monitor_index)
            .map(|monitor| &monitor.monitor),
    );

    pet_window.present();

    let draw_area = pet_window
        .child()
        .and_downcast::<gtk::DrawingArea>()
        .expect("pet window child should be a drawing area");
    let app = app.clone();

    glib::timeout_add_local(Duration::from_millis(120), move || {
        let mut state = state.borrow_mut();
        for _ in typing_events.try_iter() {
            state.typing_pulse();
        }
        for command in command_rx.try_iter() {
            match command {
                PetCommand::SetPetKind(pet_kind) => state.set_pet_kind(pet_kind),
                PetCommand::SetVisible(visible) => state.set_visible(visible),
                PetCommand::SetWandering(enabled) => {
                    state.set_wandering(enabled);
                }
                PetCommand::SetWalkInterval(interval) => state.set_walk_interval(interval),
                PetCommand::SetWalkSpeed(speed) => state.set_walk_speed(speed),
                PetCommand::Jump => state.jump(),
                PetCommand::Quit => {
                    save_settings(&Settings::from_state(&state));
                    app.quit();
                    return glib::ControlFlow::Break;
                }
            }
        }
        let monitors = available_monitors();
        if state.active_monitor_index >= monitors.len()
            && let Some(active_monitor_index) = selected_monitor_index(&monitors)
        {
            let active_monitor = &monitors[active_monitor_index];
            state.set_active_monitor(active_monitor_index, active_monitor.bounds);
            pet_window.set_monitor(Some(&active_monitor.monitor));
        }
        let monitor_bounds: Vec<_> = monitors.iter().map(|monitor| monitor.bounds).collect();
        if let Some(active_monitor) = active_monitor(&monitors, state.active_monitor_index) {
            state.set_screen_bounds(active_monitor.bounds.width, active_monitor.bounds.height);
        }
        if let Some(active_monitor_index) = state.tick(&monitor_bounds)
            && let Some(active_monitor) = monitors.get(active_monitor_index)
        {
            pet_window.set_monitor(Some(&active_monitor.monitor));
        }
        state.update_facing();
        let (_, max_bottom) = state.max_margins();
        pet_window.set_margin(
            Edge::Bottom,
            (state.bottom_margin + state.bounce_offset()).clamp(0, max_bottom),
        );
        pet_window.set_margin(Edge::Right, state.right_margin);
        pet_window.set_opacity(state.pet_opacity);
        pet_window.set_visible(state.pet_visible && state.pet_opacity > 0.01);
        draw_area.queue_draw();
        if state.settings_dirty {
            save_settings(&Settings::from_state(&state));
            state.settings_dirty = false;
        }
        let _keep_tray_alive = &tray_handle;
        glib::ControlFlow::Continue
    });
}

fn build_pet_window(
    app: &gtk::Application,
    state: Rc<RefCell<PetState>>,
    monitor: Option<&gdk::Monitor>,
) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Rust Pet")
        .default_width(PET_SIZE)
        .default_height(PET_WINDOW_HEIGHT)
        .decorated(false)
        .resizable(false)
        .css_classes(["pet-window"])
        .build();

    window.init_layer_shell();
    window.set_namespace(Some("rust-pet"));
    window.set_layer(Layer::Overlay);
    window.set_monitor(monitor);
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_anchor(Edge::Bottom, true);
    window.set_anchor(Edge::Right, true);
    window.set_margin(Edge::Bottom, state.borrow().bottom_margin);
    window.set_margin(Edge::Right, state.borrow().right_margin);
    window.set_exclusive_zone(0);

    let draw_area = gtk::DrawingArea::builder()
        .width_request(PET_SIZE)
        .height_request(PET_WINDOW_HEIGHT)
        .build();

    let draw_state = Rc::clone(&state);
    draw_area.set_draw_func(move |_, cr, width, height| {
        draw_pet(cr, width, height, &draw_state.borrow());
    });

    let click = gtk::GestureClick::new();
    click.set_button(gdk::BUTTON_PRIMARY);
    let click_state = Rc::clone(&state);
    click.connect_pressed(move |_, _, _, _| {
        click_state.borrow_mut().jump();
    });
    draw_area.add_controller(click);

    let drag = gtk::GestureDrag::new();
    let begin_state = Rc::clone(&state);
    drag.connect_drag_begin(move |_, _, _| {
        let mut state = begin_state.borrow_mut();
        state.drag_start_bottom = state.bottom_margin;
        state.drag_start_right = state.right_margin;
        state.walking = false;
        state.walk_until = None;
    });
    let update_state = Rc::clone(&state);
    drag.connect_drag_update(move |_, dx, dy| {
        let mut state = update_state.borrow_mut();
        let (max_right, max_bottom) = state.max_margins();
        state.right_margin = (state.drag_start_right - dx.round() as i32).clamp(0, max_right);
        state.bottom_margin = (state.drag_start_bottom - dy.round() as i32).clamp(0, max_bottom);
    });
    let end_state = Rc::clone(&state);
    drag.connect_drag_end(move |_, _, _| {
        end_state.borrow_mut().settings_dirty = true;
    });
    draw_area.add_controller(drag);

    window.set_child(Some(&draw_area));
    window
}

fn draw_pet(cr: &cairo::Context, width: i32, height: i32, state: &PetState) {
    cr.save().expect("save cairo state");
    cr.set_operator(cairo::Operator::Clear);
    cr.paint().expect("clear pet window");
    cr.restore().expect("restore cairo state");

    let scale = (width as f64 / PET_SIZE as f64)
        .min(height as f64 / PET_WINDOW_HEIGHT as f64)
        .max(1.0);
    cr.scale(scale, scale);

    if let Some(phrase) = &state.typing_phrase {
        draw_speech_bubble(cr, phrase);
    }

    cr.save().expect("save bubble-space transform");
    cr.translate(0.0, BUBBLE_SPACE as f64);

    cr.save().expect("save pet transform");
    if state.facing_right {
        cr.translate(PET_SIZE as f64, 0.0);
        cr.scale(-1.0, 1.0);
    }

    rounded_rect(cr, 34.0, 146.0, 108.0, 14.0, 7.0);
    set_hex(cr, "#33000000");
    cr.fill().expect("draw shadow");

    let happy = state.happy_until.is_some();
    let typing = state.typing_phrase.is_some();
    let animation_phase = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis())
        / 160
        % 2
        == 0;
    let blink_closed = typing && animation_phase;
    let walking = state.walking;
    let step_forward = walking && state.walk_phase % 4 < 2;
    if state.pet_kind == PetKind::Ghost {
        draw_ghost(cr, typing, walking, animation_phase);
        cr.restore().expect("restore pet transform");
        cr.restore().expect("restore bubble-space transform");
        return;
    }
    if state.pet_kind == PetKind::Octopus {
        draw_octopus(cr, typing, walking, state.walk_phase, animation_phase);
        cr.restore().expect("restore pet transform");
        cr.restore().expect("restore bubble-space transform");
        return;
    }
    if state.pet_kind == PetKind::Virus {
        draw_virus(cr, typing, walking, state.walk_phase, animation_phase);
        cr.restore().expect("restore pet transform");
        cr.restore().expect("restore bubble-space transform");
        return;
    }
    if state.pet_kind == PetKind::Dustball {
        draw_dustball(cr, typing, walking, state.walk_phase, animation_phase);
        cr.restore().expect("restore pet transform");
        cr.restore().expect("restore bubble-space transform");
        return;
    }
    if state.pet_kind == PetKind::Plumber {
        draw_plumber(cr, typing, walking, state.walk_phase, animation_phase);
        cr.restore().expect("restore pet transform");
        cr.restore().expect("restore bubble-space transform");
        return;
    }
    if state.pet_kind == PetKind::Blackhole {
        draw_blackhole(cr, typing, walking, state.walk_phase);
        cr.restore().expect("restore pet transform");
        cr.restore().expect("restore bubble-space transform");
        return;
    }

    let (normal, happy_color, dark, light, belly, cheek) = match state.pet_kind {
        PetKind::Dino => (
            "#3aa35f", "#56c271", "#1d6b43", "#8ddf8a", "#d6f6a5", "#ff8f87",
        ),
        PetKind::Ghost => unreachable!("ghost is drawn by draw_ghost"),
        PetKind::Octopus => unreachable!("octopus is drawn by draw_octopus"),
        PetKind::Virus => unreachable!("virus is drawn by draw_virus"),
        PetKind::Dustball => unreachable!("dustball is drawn by draw_dustball"),
        PetKind::Plumber => unreachable!("plumber is drawn by draw_plumber"),
        PetKind::Blackhole => unreachable!("blackhole is drawn by draw_blackhole"),
    };
    let orange = if happy { happy_color } else { normal };

    let outline = "#1b120b";
    let blue = "#1f67d8";
    let sky = "#7fc8ff";
    let white = "#fff6df";
    let yellow = "#ffd51f";
    let flame = "#ff471c";

    cells(
        cr,
        &[
            [26, 22, 5, 2],
            [30, 21, 4, 2],
            [33, 19, 3, 2],
            [35, 17, 2, 3],
            [36, 15, 2, 3],
            [36, 13, 2, 2],
        ],
        outline,
    );
    cells(
        cr,
        &[
            [25, 23, 6, 3],
            [30, 22, 4, 3],
            [33, 20, 3, 3],
            [35, 18, 2, 2],
            [36, 16, 2, 2],
            [37, 14, 1, 2],
        ],
        orange,
    );
    cells(cr, &[[27, 23, 4, 1], [31, 22, 3, 1], [34, 20, 1, 1]], light);
    cells(cr, &[[27, 25, 4, 1], [31, 24, 3, 1], [34, 22, 1, 1]], dark);

    if typing {
        cells(
            cr,
            &[
                [38, 0, 2, 2],
                [37, 2, 4, 3],
                [35, 5, 7, 4],
                [34, 9, 9, 5],
                [35, 14, 8, 5],
                [37, 19, 4, 2],
            ],
            outline,
        );
        cells(
            cr,
            &[
                [38, 1, 2, 3],
                [37, 4, 4, 4],
                [35, 7, 7, 5],
                [36, 12, 7, 5],
                [37, 17, 4, 4],
            ],
            flame,
        );
        cells(
            cr,
            &[[39, 4, 1, 4], [38, 8, 3, 5], [37, 13, 5, 4], [38, 17, 3, 3]],
            yellow,
        );
        cells(cr, &[[39, 10, 1, 5], [38, 15, 3, 3]], "#fff36a");
    } else {
        cells(
            cr,
            &[[37, 10, 3, 3], [36, 13, 5, 4], [37, 17, 3, 4]],
            outline,
        );
        cells(cr, &[[38, 9, 2, 4], [37, 12, 4, 5], [36, 16, 6, 4]], flame);
        cells(
            cr,
            &[[39, 12, 1, 4], [38, 15, 3, 4], [37, 18, 4, 2]],
            yellow,
        );
    }

    cells(
        cr,
        &[
            [8, 3, 9, 1],
            [6, 4, 14, 1],
            [5, 5, 17, 1],
            [4, 6, 19, 7],
            [5, 13, 17, 2],
            [6, 15, 14, 2],
            [8, 17, 10, 1],
        ],
        outline,
    );
    cells(
        cr,
        &[
            [7, 4, 11, 1],
            [6, 5, 14, 1],
            [5, 6, 16, 7],
            [6, 13, 14, 2],
            [8, 15, 10, 2],
        ],
        orange,
    );
    cells(
        cr,
        &[[7, 5, 7, 1], [5, 7, 8, 5], [7, 13, 7, 2], [10, 15, 5, 1]],
        light,
    );
    cells(cr, &[[18, 6, 3, 2], [19, 8, 2, 5], [17, 14, 3, 2]], dark);
    cells(
        cr,
        &[[5, 13, 2, 2], [3, 14, 4, 3], [5, 17, 6, 2], [8, 19, 6, 1]],
        outline,
    );
    cells(cr, &[[4, 15, 6, 2], [6, 17, 7, 1]], orange);
    cell(cr, 16, 12, 2, 1, "#5a190c");
    cell(cr, 15, 13, 4, 1, white);

    if typing {
        if blink_closed {
            cell(cr, 16, 8, 4, 1, outline);
            cell(cr, 15, 9, 1, 1, outline);
        } else {
            cells(cr, &[[16, 7, 4, 5]], outline);
            cells(cr, &[[17, 8, 2, 4]], blue);
            cell(cr, 18, 8, 1, 2, sky);
            cell(cr, 18, 7, 1, 1, white);
        }
    } else if happy {
        cell(cr, 16, 8, 4, 1, outline);
        cell(cr, 15, 9, 1, 1, outline);
    } else {
        cells(cr, &[[16, 7, 4, 5]], outline);
        cells(cr, &[[17, 8, 2, 4]], blue);
        cell(cr, 18, 8, 1, 2, sky);
        cell(cr, 18, 7, 1, 1, white);
    }
    cell(cr, 13, 11, 1, 4, cheek);

    cells(
        cr,
        &[
            [10, 17, 12, 2],
            [8, 19, 17, 2],
            [7, 21, 19, 6],
            [8, 27, 17, 4],
            [10, 31, 13, 2],
        ],
        outline,
    );
    cells(
        cr,
        &[
            [10, 18, 11, 2],
            [9, 20, 15, 6],
            [9, 26, 15, 4],
            [11, 30, 11, 2],
        ],
        orange,
    );
    cells(
        cr,
        &[[12, 21, 8, 2], [11, 23, 10, 7], [12, 30, 8, 2]],
        belly,
    );
    cells(
        cr,
        &[
            [20, 20, 4, 2],
            [22, 18, 4, 2],
            [24, 17, 3, 1],
            [26, 16, 2, 1],
        ],
        outline,
    );
    cells(
        cr,
        &[[20, 21, 4, 1], [22, 19, 4, 1], [24, 18, 2, 1]],
        orange,
    );
    cells(cr, &[[5, 21, 5, 2], [3, 23, 7, 3], [2, 25, 4, 2]], outline);
    cells(cr, &[[5, 22, 4, 1], [4, 23, 6, 2], [3, 25, 3, 1]], orange);

    if !walking {
        cells(cr, &[[7, 31, 6, 5], [5, 35, 7, 2], [4, 37, 4, 2]], outline);
        cells(cr, &[[8, 31, 4, 5], [6, 35, 5, 1], [5, 37, 3, 1]], orange);
        cells(cr, &[[21, 31, 5, 6], [21, 37, 8, 2]], outline);
        cells(
            cr,
            &[[22, 31, 3, 6], [22, 37, 2, 1], [27, 37, 1, 1]],
            orange,
        );
    } else if step_forward {
        cells(cr, &[[6, 31, 5, 4], [4, 35, 7, 2], [2, 37, 6, 2]], outline);
        cells(cr, &[[7, 31, 3, 4], [5, 35, 5, 1], [3, 37, 4, 1]], orange);
        cells(
            cr,
            &[[22, 31, 4, 5], [24, 36, 5, 2], [28, 38, 4, 1]],
            outline,
        );
        cells(
            cr,
            &[[23, 31, 2, 5], [25, 36, 3, 1], [29, 38, 2, 1]],
            orange,
        );
    } else {
        cells(cr, &[[9, 31, 4, 6], [6, 37, 7, 2]], outline);
        cells(cr, &[[10, 31, 2, 6], [7, 37, 4, 1]], orange);
        cells(
            cr,
            &[[20, 31, 5, 4], [18, 35, 7, 2], [17, 37, 6, 2]],
            outline,
        );
        cells(
            cr,
            &[[21, 31, 3, 4], [19, 35, 5, 1], [18, 37, 4, 1]],
            orange,
        );
    }

    cells(
        cr,
        &[
            [18, 26, 1, 5],
            [22, 25, 1, 5],
            [8, 28, 1, 4],
            [12, 30, 1, 2],
        ],
        cheek,
    );
    cells(cr, &[[9, 26, 1, 1], [23, 23, 1, 1], [25, 21, 1, 1]], light);
    cr.restore().expect("restore pet transform");

    cr.restore().expect("restore bubble-space transform");
}

fn install_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_data(
        r#"
        window.pet-window {
            background: transparent;
        }
        "#,
    );
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().expect("display should exist"),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

fn draw_ghost(cr: &cairo::Context, typing: bool, walking: bool, blink_closed: bool) {
    let outline = "#101018";
    let body = if walking { "#3b6cff" } else { "#d83a3a" };
    let highlight = if walking { "#79a7ff" } else { "#ff7777" };
    let eye = "#fff8ee";
    let pupil = "#18205a";

    cells(
        cr,
        &[
            [9, 13, 2, 15],
            [11, 9, 2, 4],
            [13, 7, 14, 2],
            [27, 9, 2, 4],
            [29, 13, 2, 15],
            [8, 28, 24, 5],
            [8, 33, 4, 4],
            [14, 33, 4, 4],
            [22, 33, 4, 4],
            [28, 33, 4, 4],
        ],
        outline,
    );
    cells(
        cr,
        &[
            [11, 13, 18, 15],
            [13, 9, 14, 4],
            [10, 28, 20, 5],
            [11, 33, 3, 2],
            [18, 33, 4, 2],
            [26, 33, 3, 2],
        ],
        body,
    );
    cells(
        cr,
        &[[13, 11, 5, 3], [11, 17, 3, 9], [14, 29, 5, 2]],
        highlight,
    );

    if typing || walking {
        let left_wave = if blink_closed {
            [[15, 16, 2, 1], [17, 15, 2, 1], [19, 16, 2, 1]]
        } else {
            [[15, 15, 2, 1], [17, 16, 2, 1], [19, 15, 2, 1]]
        };
        let right_wave = if blink_closed {
            [[24, 16, 2, 1], [26, 15, 2, 1], [28, 16, 2, 1]]
        } else {
            [[24, 15, 2, 1], [26, 16, 2, 1], [28, 15, 2, 1]]
        };
        cells(cr, &left_wave, eye);
        cells(cr, &right_wave, eye);
        cells(cr, &[[16, 18, 4, 1], [25, 18, 4, 1]], pupil);
    } else {
        cells(cr, &[[14, 14, 7, 7], [23, 14, 7, 7]], eye);
        cells(cr, &[[15, 16, 3, 3], [24, 16, 3, 3]], pupil);
    }
}

fn draw_octopus(
    cr: &cairo::Context,
    typing: bool,
    walking: bool,
    walk_phase: u8,
    animation_phase: bool,
) {
    let outline = "#1b1016";
    let red = "#d9363e";
    let red_light = "#ff7377";
    let red_dark = "#8f1f2d";
    let eye = "#fff8ee";
    let pupil = "#16203f";
    let leg_forward = walking && walk_phase % 4 < 2;

    cells(
        cr,
        &[
            [10, 10, 2, 17],
            [12, 7, 4, 3],
            [16, 5, 13, 2],
            [29, 7, 4, 3],
            [33, 10, 2, 17],
            [11, 27, 23, 5],
            [9, 32, 7, 3],
            [16, 32, 7, 3],
            [23, 32, 7, 3],
            [30, 32, 7, 3],
        ],
        outline,
    );
    cells(
        cr,
        &[[12, 10, 21, 17], [16, 7, 13, 3], [13, 27, 19, 5]],
        red,
    );
    cells(
        cr,
        &[[14, 11, 5, 4], [12, 17, 3, 9], [17, 28, 7, 2]],
        red_light,
    );
    cells(cr, &[[30, 13, 2, 13], [25, 28, 7, 2]], red_dark);

    if leg_forward {
        cells(
            cr,
            &[
                [9, 33, 6, 4],
                [17, 32, 5, 6],
                [25, 33, 5, 4],
                [32, 32, 5, 6],
            ],
            outline,
        );
        cells(
            cr,
            &[
                [10, 33, 4, 3],
                [18, 32, 3, 5],
                [26, 33, 3, 3],
                [33, 32, 3, 5],
            ],
            red,
        );
    } else {
        cells(
            cr,
            &[
                [10, 32, 5, 6],
                [17, 33, 5, 4],
                [25, 32, 5, 6],
                [31, 33, 6, 4],
            ],
            outline,
        );
        cells(
            cr,
            &[
                [11, 32, 3, 5],
                [18, 33, 3, 3],
                [26, 32, 3, 5],
                [32, 33, 4, 3],
            ],
            red,
        );
    }

    let eye_shift = if typing && animation_phase {
        2
    } else if typing {
        -2
    } else {
        0
    };
    cells(cr, &[[15, 14, 7, 8], [25, 14, 7, 8]], eye);
    cells(
        cr,
        &[[17 + eye_shift, 17, 3, 3], [27 + eye_shift, 17, 3, 3]],
        pupil,
    );
}

fn draw_virus(
    cr: &cairo::Context,
    typing: bool,
    walking: bool,
    walk_phase: u8,
    animation_phase: bool,
) {
    let outline = "#102113";
    let green = "#3bb35d";
    let green_light = "#87e070";
    let green_dark = "#1f7339";
    let red = "#d82834";
    let red_dark = "#8c1720";
    let eye = "#fff8ee";
    let pupil = "#16203f";
    let step = walking && walk_phase % 4 < 2;

    if step {
        cells(
            cr,
            &[
                [20, 4, 4, 6],
                [21, 1, 2, 4],
                [9, 13, 6, 3],
                [5, 12, 5, 2],
                [31, 13, 6, 3],
                [36, 12, 5, 2],
                [9, 29, 6, 3],
                [5, 31, 5, 2],
                [31, 29, 6, 3],
                [36, 31, 5, 2],
                [20, 34, 4, 6],
                [21, 39, 2, 4],
            ],
            outline,
        );
        cells(
            cr,
            &[
                [21, 5, 2, 5],
                [21, 2, 1, 3],
                [9, 14, 6, 1],
                [6, 13, 4, 1],
                [31, 14, 6, 1],
                [36, 13, 4, 1],
                [9, 30, 6, 1],
                [6, 32, 4, 1],
                [31, 30, 6, 1],
                [36, 32, 4, 1],
                [21, 34, 2, 5],
                [22, 39, 1, 3],
            ],
            green_dark,
        );
    } else {
        cells(
            cr,
            &[
                [20, 4, 4, 6],
                [21, 1, 2, 4],
                [8, 12, 6, 3],
                [4, 10, 5, 2],
                [32, 12, 6, 3],
                [37, 10, 5, 2],
                [8, 30, 6, 3],
                [4, 34, 5, 2],
                [32, 30, 6, 3],
                [37, 34, 5, 2],
                [20, 34, 4, 6],
                [21, 39, 2, 4],
            ],
            outline,
        );
        cells(
            cr,
            &[
                [21, 5, 2, 5],
                [22, 2, 1, 3],
                [8, 13, 6, 1],
                [5, 11, 4, 1],
                [32, 13, 6, 1],
                [37, 11, 4, 1],
                [8, 31, 6, 1],
                [5, 35, 4, 1],
                [32, 31, 6, 1],
                [37, 35, 4, 1],
                [21, 34, 2, 5],
                [21, 39, 1, 3],
            ],
            green_dark,
        );
    }

    cells(
        cr,
        &[
            [14, 10, 2, 3],
            [16, 7, 4, 3],
            [20, 5, 7, 2],
            [27, 7, 4, 3],
            [31, 10, 2, 3],
            [11, 13, 2, 4],
            [33, 13, 2, 4],
            [9, 17, 2, 10],
            [35, 17, 2, 10],
            [11, 27, 2, 4],
            [33, 27, 2, 4],
            [14, 31, 2, 3],
            [16, 34, 4, 3],
            [20, 37, 7, 2],
            [27, 34, 4, 3],
            [31, 31, 2, 3],
            [13, 13, 20, 18],
            [16, 10, 15, 24],
        ],
        outline,
    );
    cells(
        cr,
        &[
            [16, 10, 4, 3],
            [20, 8, 7, 2],
            [27, 10, 4, 3],
            [13, 13, 20, 4],
            [11, 17, 24, 10],
            [13, 27, 20, 4],
            [16, 31, 15, 3],
            [20, 34, 7, 2],
        ],
        green,
    );
    cells(
        cr,
        &[
            [17, 11, 5, 3],
            [14, 15, 5, 6],
            [12, 22, 4, 4],
            [19, 29, 6, 2],
        ],
        green_light,
    );
    cells(
        cr,
        &[[30, 14, 2, 13], [26, 30, 5, 2], [19, 34, 8, 1]],
        green_dark,
    );

    cells(
        cr,
        &[
            [19, 13, 4, 4],
            [28, 17, 4, 4],
            [15, 24, 5, 5],
            [24, 27, 4, 4],
        ],
        red_dark,
    );
    cells(
        cr,
        &[
            [20, 14, 2, 2],
            [29, 18, 2, 2],
            [16, 25, 3, 3],
            [25, 28, 2, 2],
        ],
        red,
    );

    let eye_shift = if typing && animation_phase {
        2
    } else if typing {
        -2
    } else {
        0
    };
    cells(cr, &[[18, 19, 6, 6], [26, 19, 6, 6]], eye);
    cells(
        cr,
        &[[20 + eye_shift, 21, 2, 2], [28 + eye_shift, 21, 2, 2]],
        pupil,
    );
}

fn draw_dustball(
    cr: &cairo::Context,
    typing: bool,
    walking: bool,
    walk_phase: u8,
    animation_phase: bool,
) {
    let black = "#050507";
    let eye = "#fff8ee";
    let step = walking && walk_phase % 4 < 2;

    cells(
        cr,
        &[
            [20, 0, 3, 8],
            [14, 3, 3, 7],
            [28, 3, 3, 7],
            [8, 7, 6, 3],
            [32, 8, 7, 3],
            [5, 12, 9, 3],
            [35, 13, 7, 3],
            [2, 18, 9, 3],
            [36, 18, 9, 3],
            [5, 25, 7, 3],
            [34, 25, 8, 3],
            [8, 30, 5, 6],
            [31, 30, 5, 6],
            [18, 34, 3, 7],
            [25, 34, 3, 6],
        ],
        black,
    );
    cells(
        cr,
        &[
            [13, 7, 18, 3],
            [10, 10, 25, 4],
            [8, 14, 30, 5],
            [7, 19, 32, 9],
            [10, 28, 25, 5],
            [14, 33, 17, 4],
        ],
        black,
    );
    cells(
        cr,
        &[
            [12, 5, 4, 3],
            [25, 5, 5, 3],
            [5, 10, 6, 2],
            [35, 11, 5, 2],
            [3, 15, 5, 2],
            [39, 16, 5, 2],
            [3, 22, 5, 2],
            [38, 23, 5, 2],
            [10, 34, 5, 3],
            [29, 34, 5, 3],
        ],
        black,
    );

    if step {
        cells(
            cr,
            &[
                [8, 34, 5, 6],
                [4, 38, 7, 3],
                [15, 35, 4, 6],
                [23, 36, 4, 6],
                [30, 35, 4, 6],
                [34, 38, 7, 3],
            ],
            black,
        );
    } else {
        cells(
            cr,
            &[
                [9, 35, 4, 6],
                [5, 40, 7, 3],
                [16, 36, 4, 5],
                [22, 35, 4, 6],
                [29, 36, 4, 5],
                [33, 40, 7, 3],
            ],
            black,
        );
    }

    let eye_shift = if typing && animation_phase {
        2
    } else if typing {
        -2
    } else {
        0
    };
    cells(
        cr,
        &[[15 + eye_shift, 17, 5, 5], [27 + eye_shift, 17, 5, 5]],
        eye,
    );
}

fn draw_plumber(
    cr: &cairo::Context,
    typing: bool,
    walking: bool,
    walk_phase: u8,
    animation_phase: bool,
) {
    let red = "#d52221";
    let red_dark = "#8e1717";
    let skin = "#f1bd82";
    let skin_shadow = "#c9824c";
    let hair = "#5a2616";
    let blue = "#2446d8";
    let blue_dark = "#172d99";
    let yellow = "#ffe235";
    let shoe_dark = "#3d1a14";
    let black = "#101010";
    let step = walking && walk_phase % 4 < 2;

    cells(
        cr,
        &[
            [14, 2, 15, 2],
            [11, 4, 24, 5],
            [9, 8, 29, 3],
            [28, 11, 7, 2],
        ],
        red_dark,
    );
    cells(
        cr,
        &[
            [15, 1, 14, 2],
            [12, 3, 23, 5],
            [10, 7, 28, 3],
            [29, 10, 6, 2],
        ],
        red,
    );

    cells(
        cr,
        &[
            [10, 11, 10, 4],
            [9, 15, 5, 7],
            [13, 19, 6, 3],
            [19, 12, 5, 3],
        ],
        hair,
    );
    cells(
        cr,
        &[
            [20, 11, 11, 5],
            [18, 15, 16, 7],
            [22, 22, 11, 3],
            [33, 16, 5, 4],
            [37, 18, 3, 3],
        ],
        skin,
    );
    cells(
        cr,
        &[[18, 19, 5, 3], [33, 20, 5, 2], [25, 23, 8, 2]],
        skin_shadow,
    );

    cells(cr, &[[28, 12, 3, 6], [31, 16, 3, 2]], black);
    let eye_y = if typing && animation_phase { 16 } else { 15 };
    cells(cr, &[[28, eye_y, 2, 2]], black);
    cells(cr, &[[27, 20, 12, 3], [33, 18, 4, 2]], black);

    cells(
        cr,
        &[
            [13, 25, 8, 4],
            [31, 25, 8, 4],
            [10, 29, 8, 8],
            [34, 29, 8, 8],
        ],
        red_dark,
    );
    if step {
        cells(
            cr,
            &[
                [14, 24, 8, 4],
                [9, 29, 8, 8],
                [31, 24, 8, 4],
                [35, 29, 8, 8],
            ],
            red,
        );
        cells(cr, &[[9, 36, 8, 3], [35, 36, 8, 3]], skin);
        cells(
            cr,
            &[
                [19, 24, 14, 11],
                [16, 31, 20, 5],
                [17, 36, 7, 4],
                [30, 35, 7, 5],
            ],
            blue_dark,
        );
        cells(
            cr,
            &[
                [20, 23, 13, 11],
                [16, 30, 20, 5],
                [17, 35, 7, 4],
                [30, 34, 7, 5],
            ],
            blue,
        );
        cells(
            cr,
            &[
                [12, 39, 12, 3],
                [8, 41, 16, 2],
                [30, 39, 10, 3],
                [30, 41, 14, 2],
            ],
            shoe_dark,
        );
    } else {
        cells(
            cr,
            &[
                [13, 24, 8, 4],
                [8, 29, 8, 8],
                [30, 24, 8, 4],
                [35, 29, 8, 8],
            ],
            red,
        );
        cells(cr, &[[8, 36, 8, 3], [35, 36, 8, 3]], skin);
        cells(
            cr,
            &[
                [19, 24, 14, 11],
                [16, 31, 20, 5],
                [16, 35, 7, 5],
                [29, 36, 7, 4],
            ],
            blue_dark,
        );
        cells(
            cr,
            &[
                [20, 23, 13, 11],
                [16, 30, 20, 5],
                [16, 34, 7, 5],
                [29, 35, 7, 4],
            ],
            blue,
        );
        cells(
            cr,
            &[
                [11, 39, 11, 3],
                [7, 41, 15, 2],
                [29, 39, 12, 3],
                [29, 41, 16, 2],
            ],
            shoe_dark,
        );
    }

    cells(cr, &[[23, 30, 4, 3], [32, 30, 4, 3]], yellow);
    cells(cr, &[[17, 28, 3, 9], [33, 28, 3, 9]], blue_dark);
    cells(cr, &[[18, 28, 2, 8], [33, 28, 2, 8]], blue);
}

fn draw_blackhole(cr: &cairo::Context, typing: bool, walking: bool, walk_phase: u8) {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0.0, |duration| duration.as_secs_f64());
    let motion = if walking {
        f64::from(walk_phase) * 0.55
    } else {
        0.0
    };
    let phase = now * 3.2 + motion;
    let center_x = 87.0;
    let center_y = 80.0;

    for index in 0..5 {
        let radius = 74.0 - f64::from(index) * 7.0;
        let wobble = phase + f64::from(index) * 0.9;
        let line_width = 2.8 + f64::from(index) * 0.45;
        let alpha = 0.08 + f64::from(index) * 0.02;

        cr.save().expect("save blackhole ring transform");
        cr.translate(center_x + wobble.sin() * 3.5, center_y + wobble.cos() * 2.0);
        cr.rotate(wobble * 0.08);
        cr.scale(1.18 + f64::from(index) * 0.04, 0.92);
        cr.arc(
            0.0,
            0.0,
            radius,
            1.08 * std::f64::consts::PI,
            1.92 * std::f64::consts::PI,
        );
        if index % 2 == 0 {
            cr.set_source_rgba(1.0, 0.86, 0.68, alpha);
        } else {
            cr.set_source_rgba(0.65, 0.75, 0.88, alpha);
        }
        cr.set_line_width(line_width);
        cr.stroke().expect("draw upper lens arc");
        cr.restore().expect("restore blackhole ring transform");
    }

    for index in 0..4 {
        let radius = 54.0 + f64::from(index) * 6.5;
        let wobble = phase * 0.75 + f64::from(index);

        cr.save().expect("save lower lens transform");
        cr.translate(
            center_x + wobble.cos() * 2.5,
            center_y + 3.0 + wobble.sin() * 2.0,
        );
        cr.rotate(-0.08 + wobble.sin() * 0.04);
        cr.scale(1.1, 0.72);
        cr.arc(
            0.0,
            0.0,
            radius,
            0.12 * std::f64::consts::PI,
            0.88 * std::f64::consts::PI,
        );
        cr.set_source_rgba(1.0, 0.78, 0.5, 0.09 + f64::from(index) * 0.025);
        cr.set_line_width(3.0);
        cr.stroke().expect("draw lower lens arc");
        cr.restore().expect("restore blackhole ring transform");
    }

    cr.save().expect("save back disk transform");
    cr.translate(center_x, center_y + 4.0);
    cr.rotate(phase.sin() * 0.025);
    cr.scale(2.28, 0.23);
    cr.arc(0.0, 0.0, 41.0, 0.0, std::f64::consts::TAU);
    cr.set_source_rgba(0.98, 0.26, 0.09, 0.5);
    cr.set_line_width(18.0);
    cr.stroke().expect("draw red accretion glow");
    cr.arc(0.0, 0.0, 39.0, 0.0, std::f64::consts::TAU);
    cr.set_source_rgba(1.0, 0.64, 0.18, 0.78);
    cr.set_line_width(11.0);
    cr.stroke().expect("draw orange accretion disk");
    cr.arc(0.0, 0.0, 37.0, 0.0, std::f64::consts::TAU);
    cr.set_source_rgba(1.0, 0.95, 0.72, 0.82);
    cr.set_line_width(5.0);
    cr.stroke().expect("draw white-hot accretion disk");
    cr.restore().expect("restore back disk transform");

    for index in 0..11 {
        let streak_phase = phase * 0.9 + f64::from(index) * 1.3;
        let width = 42.0 + f64::from(index % 4) * 12.0;
        let x = center_x + streak_phase.sin() * 40.0;
        let y = center_y + 7.0 + f64::from(index % 3) * 3.0 + streak_phase.cos() * 2.0;

        cr.save().expect("save lens streak transform");
        cr.translate(x, y);
        cr.rotate(streak_phase.sin() * 0.05);
        rounded_rect(cr, -width / 2.0, -2.0, width, 4.0, 2.0);
        cr.set_source_rgba(1.0, 0.72, 0.38, 0.18);
        cr.fill().expect("draw accretion streak");
        cr.restore().expect("restore lens streak transform");
    }

    for index in 0..18 {
        let angle = phase * 0.45 + f64::from(index) * std::f64::consts::TAU / 18.0;
        let radius = 68.0 + (phase + f64::from(index)).sin() * 16.0;
        let x = center_x + angle.cos() * radius;
        let y = center_y + angle.sin() * radius * 0.78;
        cr.arc(x, y, 1.3, 0.0, std::f64::consts::TAU);
        cr.set_source_rgba(0.82, 0.94, 1.0, 0.3);
        cr.fill().expect("draw lens sparkle");
    }

    cr.save().expect("save accretion disk transform");
    cr.translate(center_x, center_y);
    cr.rotate(phase.sin() * 0.03);
    cr.scale(1.35, 0.34);
    cr.arc(
        0.0,
        0.0,
        35.0,
        1.05 * std::f64::consts::PI,
        1.95 * std::f64::consts::PI,
    );
    cr.set_source_rgba(1.0, 0.88, 0.58, 0.85);
    cr.set_line_width(8.0);
    cr.stroke().expect("draw lensed rear disk");
    cr.restore().expect("restore accretion disk transform");

    let core_radius = if typing {
        30.0 + phase.sin() * 2.0
    } else {
        33.0
    };
    cr.arc(
        center_x,
        center_y,
        core_radius + 5.0,
        0.0,
        std::f64::consts::TAU,
    );
    cr.set_source_rgba(0.01, 0.01, 0.025, 0.92);
    cr.fill().expect("draw event horizon glow");
    cr.arc(center_x, center_y, core_radius, 0.0, std::f64::consts::TAU);
    cr.set_source_rgba(0.0, 0.0, 0.0, 1.0);
    cr.fill().expect("draw event horizon");

    cr.save().expect("save front disk transform");
    cr.translate(center_x, center_y + 9.0);
    cr.rotate(phase.sin() * 0.02);
    cr.scale(2.18, 0.18);
    cr.arc(
        0.0,
        0.0,
        39.0,
        0.02 * std::f64::consts::PI,
        0.98 * std::f64::consts::PI,
    );
    cr.set_source_rgba(0.72, 0.21, 0.08, 0.72);
    cr.set_line_width(12.0);
    cr.stroke().expect("draw front red accretion disk");
    cr.arc(
        0.0,
        0.0,
        37.0,
        0.02 * std::f64::consts::PI,
        0.98 * std::f64::consts::PI,
    );
    cr.set_source_rgba(1.0, 0.58, 0.18, 0.9);
    cr.set_line_width(6.0);
    cr.stroke().expect("draw front orange accretion disk");
    cr.restore().expect("restore front disk transform");

    if typing {
        cr.set_source_rgba(0.82, 0.93, 1.0, 0.9);
        cr.set_line_width(3.0);
        cr.arc(center_x - 10.0, center_y - 6.0, 4.0, 0.15, 2.9);
        cr.stroke().expect("draw blackhole blink left");
        cr.arc(center_x + 10.0, center_y - 6.0, 4.0, 0.15, 2.9);
        cr.stroke().expect("draw blackhole blink right");
    }
}

fn load_manifest(path: impl AsRef<Path>) -> PetManifest {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    let data = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "default pet manifest should exist at {}: {error}",
            path.display()
        )
    });
    serde_json::from_str(&data).expect("default pet manifest should be valid")
}

fn start_status_notifier(
    tx: Sender<PetCommand>,
    settings: &Settings,
) -> Option<ksni::blocking::Handle<PetTray>> {
    let tray = PetTray {
        tx,
        selected_pet: pet_index(settings.pet_kind),
        pet_visible: settings.pet_visible,
        wandering_enabled: settings.wandering_enabled,
        selected_interval: walk_interval_index(settings.walk_interval),
        selected_speed: walk_speed_index(settings.walk_speed),
    };

    match tray.assume_sni_available(true).spawn() {
        Ok(handle) => Some(handle),
        Err(error) => {
            eprintln!("status notifier unavailable: {error}");
            None
        }
    }
}

struct PetTray {
    tx: Sender<PetCommand>,
    selected_pet: usize,
    pet_visible: bool,
    wandering_enabled: bool,
    selected_interval: usize,
    selected_speed: usize,
}

impl PetTray {
    fn send(&self, command: PetCommand) {
        let _ = self.tx.send(command);
    }
}

impl ksni::Tray for PetTray {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "rust-pet".into()
    }

    fn title(&self) -> String {
        "Rust Pet".into()
    }

    fn icon_name(&self) -> String {
        "applications-games".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![pet_tray_icon()]
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: "Rust Pet".into(),
            description: "Desktop pet controls".into(),
            icon_pixmap: self.icon_pixmap(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.pet_visible = !self.pet_visible;
        self.send(PetCommand::SetVisible(self.pet_visible));
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        vec![
            SubMenu {
                label: "Pet".into(),
                submenu: vec![
                    RadioGroup {
                        selected: self.selected_pet,
                        select: Box::new(|tray: &mut Self, index| {
                            tray.selected_pet = index;
                            tray.send(PetCommand::SetPetKind(PET_OPTIONS[index]));
                        }),
                        options: PET_OPTIONS
                            .iter()
                            .map(|pet_kind| RadioItem {
                                label: pet_kind.label().into(),
                                ..Default::default()
                            })
                            .collect(),
                    }
                    .into(),
                ],
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: "Show pet".into(),
                checked: self.pet_visible,
                activate: Box::new(|tray: &mut Self| {
                    tray.pet_visible = !tray.pet_visible;
                    tray.send(PetCommand::SetVisible(tray.pet_visible));
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: "Wander".into(),
                checked: self.wandering_enabled,
                activate: Box::new(|tray: &mut Self| {
                    tray.wandering_enabled = !tray.wandering_enabled;
                    tray.send(PetCommand::SetWandering(tray.wandering_enabled));
                }),
                ..Default::default()
            }
            .into(),
            SubMenu {
                label: "Walk interval".into(),
                submenu: vec![
                    RadioGroup {
                        selected: self.selected_interval,
                        select: Box::new(|tray: &mut Self, index| {
                            tray.selected_interval = index;
                            let interval = walk_interval_options()[index].2;
                            tray.send(PetCommand::SetWalkInterval(interval));
                        }),
                        options: walk_interval_options()
                            .iter()
                            .map(|(_, label, _)| RadioItem {
                                label: (*label).into(),
                                ..Default::default()
                            })
                            .collect(),
                    }
                    .into(),
                ],
                ..Default::default()
            }
            .into(),
            SubMenu {
                label: "Walk speed".into(),
                submenu: vec![
                    RadioGroup {
                        selected: self.selected_speed,
                        select: Box::new(|tray: &mut Self, index| {
                            tray.selected_speed = index;
                            tray.send(PetCommand::SetWalkSpeed(WALK_SPEED_OPTIONS[index]));
                        }),
                        options: WALK_SPEED_OPTIONS
                            .iter()
                            .map(|speed| RadioItem {
                                label: speed.label().into(),
                                ..Default::default()
                            })
                            .collect(),
                    }
                    .into(),
                ],
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: "Jump".into(),
                activate: Box::new(|tray: &mut Self| {
                    tray.send(PetCommand::Jump);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|tray: &mut Self| {
                    tray.send(PetCommand::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

fn available_monitors() -> Vec<MonitorInfo> {
    let Some(display) = gdk::Display::default() else {
        return Vec::new();
    };
    let monitors = display.monitors();
    let mut available = Vec::new();

    for index in 0..monitors.n_items() {
        let Some(monitor) = monitors
            .item(index)
            .and_then(|item| item.downcast::<gdk::Monitor>().ok())
        else {
            continue;
        };
        if !monitor.is_valid() {
            continue;
        }
        available.push(MonitorInfo {
            bounds: monitor_bounds(&monitor),
            monitor,
        });
    }

    available
}

fn selected_monitor_index(monitors: &[MonitorInfo]) -> Option<usize> {
    monitors
        .iter()
        .enumerate()
        .max_by_key(|(_, monitor)| monitor.bounds.width * monitor.bounds.height)
        .map(|(index, _)| index)
}

fn active_monitor(monitors: &[MonitorInfo], index: usize) -> Option<&MonitorInfo> {
    monitors.get(index)
}

fn monitor_index_for_pet(monitors: &[MonitorBounds], x: f64, y: f64) -> Option<usize> {
    monitors
        .iter()
        .position(|monitor| monitor.contains_pet_center(x, y))
        .or_else(|| {
            monitors
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    a.distance_to_pet_center(x, y)
                        .total_cmp(&b.distance_to_pet_center(x, y))
                })
                .map(|(index, _)| index)
        })
}

fn random_monitor_index(monitors: &[MonitorBounds], rng: &mut impl Rng) -> usize {
    let total_area: i64 = monitors.iter().map(|monitor| monitor.pet_area()).sum();
    if total_area <= 0 {
        return 0;
    }

    let mut target_area = rng.random_range(0..total_area);
    for (index, monitor) in monitors.iter().enumerate() {
        let area = monitor.pet_area();
        if target_area < area {
            return index;
        }
        target_area -= area;
    }

    monitors.len().saturating_sub(1)
}

fn monitor_bounds(monitor: &gdk::Monitor) -> MonitorBounds {
    let geometry = monitor.geometry();
    MonitorBounds {
        x: geometry.x(),
        y: geometry.y(),
        width: geometry.width(),
        height: geometry.height(),
    }
}

fn start_typing_listener() -> Receiver<()> {
    let (tx, rx) = mpsc::channel();

    if env::var("RUST_PET_TYPING_DEMO").as_deref() == Ok("1") {
        thread::spawn(move || {
            loop {
                if tx.send(()).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(450));
            }
        });
        return rx;
    }

    thread::spawn(move || {
        let keyboard_paths = keyboard_devices();
        if keyboard_paths.is_empty() {
            eprintln!("typing listener found no readable keyboard devices under /dev/input");
            return;
        }

        for path in keyboard_paths {
            let tx = tx.clone();
            thread::spawn(move || listen_to_keyboard(path, tx));
        }

        loop {
            thread::park();
        }
    });

    rx
}

fn keyboard_devices() -> Vec<PathBuf> {
    evdev::enumerate()
        .filter_map(|(path, device)| {
            if is_keyboard(&device) {
                Some(path)
            } else {
                None
            }
        })
        .collect()
}

fn is_keyboard(device: &evdev::Device) -> bool {
    let Some(keys) = device.supported_keys() else {
        return false;
    };

    keys.contains(Key::KEY_A)
        && keys.contains(Key::KEY_Z)
        && keys.contains(Key::KEY_SPACE)
        && keys.contains(Key::KEY_ENTER)
}

fn listen_to_keyboard(path: PathBuf, tx: mpsc::Sender<()>) {
    let mut device = match evdev::Device::open(&path) {
        Ok(device) => device,
        Err(error) => {
            eprintln!("typing listener could not open {}: {error}", path.display());
            return;
        }
    };

    loop {
        match device.fetch_events() {
            Ok(events) => {
                for event in events {
                    if event.value() == 1
                        && matches!(event.kind(), InputEventKind::Key(key) if is_typing_key(key))
                        && tx.send(()).is_err()
                    {
                        return;
                    }
                }
            }
            Err(error) => {
                eprintln!("typing listener failed on {}: {error}", path.display());
                break;
            }
        }
    }
}

fn is_typing_key(key: Key) -> bool {
    matches!(
        key,
        Key::KEY_A
            | Key::KEY_B
            | Key::KEY_C
            | Key::KEY_D
            | Key::KEY_E
            | Key::KEY_F
            | Key::KEY_G
            | Key::KEY_H
            | Key::KEY_I
            | Key::KEY_J
            | Key::KEY_K
            | Key::KEY_L
            | Key::KEY_M
            | Key::KEY_N
            | Key::KEY_O
            | Key::KEY_P
            | Key::KEY_Q
            | Key::KEY_R
            | Key::KEY_S
            | Key::KEY_T
            | Key::KEY_U
            | Key::KEY_V
            | Key::KEY_W
            | Key::KEY_X
            | Key::KEY_Y
            | Key::KEY_Z
            | Key::KEY_0
            | Key::KEY_1
            | Key::KEY_2
            | Key::KEY_3
            | Key::KEY_4
            | Key::KEY_5
            | Key::KEY_6
            | Key::KEY_7
            | Key::KEY_8
            | Key::KEY_9
            | Key::KEY_SPACE
            | Key::KEY_BACKSPACE
            | Key::KEY_ENTER
            | Key::KEY_TAB
            | Key::KEY_COMMA
            | Key::KEY_DOT
            | Key::KEY_SLASH
            | Key::KEY_SEMICOLON
            | Key::KEY_APOSTROPHE
            | Key::KEY_LEFTBRACE
            | Key::KEY_RIGHTBRACE
            | Key::KEY_MINUS
            | Key::KEY_EQUAL
            | Key::KEY_GRAVE
    )
}

fn walk_interval_options() -> &'static [(&'static str, &'static str, Duration)] {
    WALK_INTERVAL_OPTIONS
}

fn walk_interval_index(interval: Duration) -> usize {
    walk_interval_options()
        .iter()
        .position(|(_, _, candidate)| *candidate == interval)
        .unwrap_or(0)
}

fn walk_speed_index(speed: WalkSpeed) -> usize {
    WALK_SPEED_OPTIONS
        .iter()
        .position(|candidate| *candidate == speed)
        .unwrap_or(1)
}

fn pet_index(pet_kind: PetKind) -> usize {
    PET_OPTIONS
        .iter()
        .position(|candidate| *candidate == pet_kind)
        .unwrap_or(0)
}

fn settings_path() -> Option<PathBuf> {
    if let Ok(config_home) = env::var("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(config_home).join("desk-pet/setting.xml"));
    }
    env::var("HOME")
        .ok()
        .map(|home| PathBuf::from(home).join(".config/desk-pet/setting.xml"))
}

fn load_settings() -> Settings {
    let Some(path) = settings_path() else {
        return Settings::default();
    };
    let Ok(xml) = fs::read_to_string(path) else {
        return Settings::default();
    };

    let mut settings = Settings::default();
    if let Some(pet) = xml_tag(&xml, "pet").and_then(|value| PetKind::from_id(&value)) {
        settings.pet_kind = pet;
    }
    if let Some(visible) = xml_tag(&xml, "visible").and_then(|value| value.parse().ok()) {
        settings.pet_visible = visible;
    }
    if let Some(wander) = xml_tag(&xml, "wander").and_then(|value| value.parse().ok()) {
        settings.wandering_enabled = wander;
    }
    if let Some(interval) =
        xml_tag(&xml, "walk_interval").and_then(|value| walk_interval_from_id(&value))
    {
        settings.walk_interval = interval;
    }
    if let Some(speed) = xml_tag(&xml, "walk_speed").and_then(|value| WalkSpeed::from_id(&value)) {
        settings.walk_speed = speed;
    }
    if let Some(bottom) = xml_tag(&xml, "bottom_margin").and_then(|value| value.parse().ok()) {
        settings.bottom_margin = bottom;
    }
    if let Some(right) = xml_tag(&xml, "right_margin").and_then(|value| value.parse().ok()) {
        settings.right_margin = right;
    }
    settings
}

fn save_settings(settings: &Settings) {
    let Some(path) = settings_path() else {
        return;
    };
    if let Some(parent) = path.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        eprintln!(
            "could not create settings directory {}: {error}",
            parent.display()
        );
        return;
    }

    let xml = format!(
        concat!(
            "<settings>\n",
            "  <pet>{}</pet>\n",
            "  <visible>{}</visible>\n",
            "  <wander>{}</wander>\n",
            "  <walk_interval>{}</walk_interval>\n",
            "  <walk_speed>{}</walk_speed>\n",
            "  <bottom_margin>{}</bottom_margin>\n",
            "  <right_margin>{}</right_margin>\n",
            "</settings>\n"
        ),
        settings.pet_kind.id(),
        settings.pet_visible,
        settings.wandering_enabled,
        walk_interval_id(settings.walk_interval),
        settings.walk_speed.id(),
        settings.bottom_margin,
        settings.right_margin,
    );

    if let Err(error) = fs::write(&path, xml) {
        eprintln!("could not write settings {}: {error}", path.display());
    }
}

fn xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].trim().to_string())
}

fn walk_interval_id(interval: Duration) -> &'static str {
    walk_interval_options()
        .iter()
        .find(|(_, _, candidate)| *candidate == interval)
        .map_or("15m", |(id, _, _)| *id)
}

fn walk_interval_from_id(id: &str) -> Option<Duration> {
    walk_interval_options()
        .iter()
        .find(|(candidate_id, _, _)| *candidate_id == id)
        .map(|(_, _, interval)| *interval)
}

fn pet_tray_icon() -> ksni::Icon {
    let width = 32;
    let height = 32;
    let mut data = vec![0u8; width * height * 4];

    for y in 0..height {
        for x in 0..width {
            let dx = x as i32 - 15;
            let dy = y as i32 - 17;
            let color = if dx * dx + dy * dy <= 9 * 9 {
                Some([255, 243, 109, 47])
            } else if (15..=18).contains(&x) && (3..=14).contains(&y) {
                Some([255, 255, 71, 28])
            } else if (16..=17).contains(&x) && (7..=14).contains(&y) {
                Some([255, 255, 213, 31])
            } else {
                None
            };

            if let Some([a, r, g, b]) = color {
                let offset = (y * width + x) * 4;
                data[offset] = a;
                data[offset + 1] = r;
                data[offset + 2] = g;
                data[offset + 3] = b;
            }
        }
    }

    ksni::Icon {
        width: width as i32,
        height: height as i32,
        data,
    }
}

fn lerp_f64(from: f64, to: f64, progress: f64) -> f64 {
    from + (to - from) * progress
}

fn cells(cr: &cairo::Context, rects: &[[i32; 4]], color: &str) {
    for [x, y, w, h] in rects {
        cell(cr, *x, *y, *w, *h, color);
    }
}

fn cell(cr: &cairo::Context, x: i32, y: i32, w: i32, h: i32, color: &str) {
    set_hex(cr, color);
    cr.rectangle(
        (x * 4) as f64,
        (y * 4) as f64,
        (w * 4) as f64,
        (h * 4) as f64,
    );
    cr.fill().expect("draw pixel cell");
}

fn rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, radius: f64) {
    let degrees = std::f64::consts::PI / 180.0;
    cr.new_sub_path();
    cr.arc(
        x + w - radius,
        y + radius,
        radius,
        -90.0 * degrees,
        0.0 * degrees,
    );
    cr.arc(
        x + w - radius,
        y + h - radius,
        radius,
        0.0 * degrees,
        90.0 * degrees,
    );
    cr.arc(
        x + radius,
        y + h - radius,
        radius,
        90.0 * degrees,
        180.0 * degrees,
    );
    cr.arc(
        x + radius,
        y + radius,
        radius,
        180.0 * degrees,
        270.0 * degrees,
    );
    cr.close_path();
}

fn draw_speech_bubble(cr: &cairo::Context, phrase: &str) {
    let x = 50.0;
    rounded_rect(cr, x, 0.0, 74.0, 34.0, 10.0);
    set_hex(cr, "#fefae0");
    cr.fill_preserve().expect("draw speech bubble");
    set_hex(cr, "#1d3557");
    cr.set_line_width(2.0);
    cr.stroke().expect("draw speech bubble border");

    set_hex(cr, "#1d3557");
    cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    cr.set_font_size(13.0);
    let extents = cr.text_extents(phrase).expect("measure speech text");
    cr.move_to(
        x + (74.0 - extents.width()) / 2.0 - extents.x_bearing(),
        20.5 - extents.y_bearing() / 2.0,
    );
    cr.show_text(phrase).expect("draw speech text");
}

fn set_hex(cr: &cairo::Context, color: &str) {
    let color = color.trim_start_matches('#');
    let (r, g, b, a) = match color.len() {
        6 => (
            u8::from_str_radix(&color[0..2], 16).expect("red"),
            u8::from_str_radix(&color[2..4], 16).expect("green"),
            u8::from_str_radix(&color[4..6], 16).expect("blue"),
            255,
        ),
        8 => (
            u8::from_str_radix(&color[2..4], 16).expect("red"),
            u8::from_str_radix(&color[4..6], 16).expect("green"),
            u8::from_str_radix(&color[6..8], 16).expect("blue"),
            u8::from_str_radix(&color[0..2], 16).expect("alpha"),
        ),
        _ => panic!("unsupported color literal: #{color}"),
    };
    cr.set_source_rgba(
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
        f64::from(a) / 255.0,
    );
}
