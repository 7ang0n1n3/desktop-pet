# Rust Pet

Rust desktop pet for Wayland layer-shell desktops.

The app shows a transparent, borderless pet window and publishes a
StatusNotifier tray item named `Rust Pet` for controls.

## Features

- Transparent Wayland layer-shell pet window.
- StatusNotifier/system-tray menu for controls.
- Pet selector: Dino, Ghost, Octopus, Virus, Dustball, Plumber, Blackhole.
- Show/hide toggle, wander toggle, jump action, and quit action.
- Walk interval selector: 5s, 10s, 30s, 1m, 5m, 10m, 15m, 30m.
- Walk speed selector: Slow, Normal, Fast.
- Multi-monitor roaming across connected Wayland outputs.
- Drag the pet with the left mouse button.
- Click the pet to jump.
- Built-in keyboard activity detection with Linux evdev.
- Typing reaction with speech bubbles.
- Auto-fade after 30 minutes without keyboard input; returns on next keypress.
- Saves settings to `~/.config/desk-pet/setting.xml`.

## Pets

- Dino: green pixel pet with typing blink and bigger tail fire.
- Ghost: red when stopped, blue while moving, wavy eyes while typing or moving.
- Octopus: red four-legged pet, animated legs while moving, eyes shift left/right while typing.
- Virus: green single-cell pet with red body dots and animated legs while moving.
- Dustball: black jagged pixel pet with white eyes and animated legs while moving.
- Plumber: retro red-capped pixel pet with blue overalls and animated walking frames.
- Blackhole: animated event horizon with a flattened accretion disk and lensing arcs.

## Requirements

- Rust stable toolchain.
- Wayland desktop with layer-shell support.
- StatusNotifier host for tray controls.
- GTK 4, gtk4-layer-shell, and libevdev development libraries.

On Ubuntu/Debian:

```sh
sudo apt-get install libgtk-4-dev libgtk4-layer-shell-dev libevdev-dev
```

## Run

```sh
cargo run
```

For local typing-reaction testing without real keyboard activity:

```sh
RUST_PET_TYPING_DEMO=1 cargo run
```

## Tray Support

The app uses StatusNotifier. It appears in bars that host StatusNotifier or
system-tray items. If no StatusNotifier host is available, the pet still runs
and logs that the tray is unavailable.

## Keyboard Access

Typing detection reads generic key press events from readable keyboard devices
under `/dev/input`. It does not record typed characters.

On some systems your user needs permission to read keyboard event devices,
usually through an input-related group or a udev rule.

## Settings

Settings are loaded from and saved to:

```text
~/.config/desk-pet/setting.xml
```

If `XDG_CONFIG_HOME` is set, the path is:

```text
$XDG_CONFIG_HOME/desk-pet/setting.xml
```

Persisted settings:

- selected pet
- show/hide state
- wander on/off
- walk interval
- walk speed
- current screen position margins

On multi-monitor Wayland setups, wandering uses monitor geometry to choose
random destinations across all connected outputs. The pet moves through a
virtual desktop coordinate space and remaps its layer-shell surface when it
crosses from one output to another.

## Assets

Pet metadata is kept under:

```text
assets/pets/
```

Rendering is currently done directly with Cairo in Rust. The manifests keep the
asset layout ready for image-backed pet frames later.
Built-in manifests are resolved relative to the crate directory, so startup does
not depend on the current working directory.

## Development

```sh
cargo fmt --all -- --check
cargo check --locked
```

The GitHub Actions workflow runs the same checks on pushes and pull requests.

## Release History

Current release: 0.3.0.

See `CHANGELOG.md` for release notes.
