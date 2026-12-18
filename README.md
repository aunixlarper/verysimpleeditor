# verysimpleeditor (`vse`)

A very simple and minimalistic editor made in Rust.

`vse` is the standalone terminal port of the built-in config editor from `refiloader`. It does only four things: open, edit, save, and exit.

## Features

- **Zero clutter:** No modes, no plugins, no configuration files.
- **Minimal dependencies:** Built on Rust using only `libc` (`termios` + `ioctl`) and raw ANSI escape sequences.
- **Safe exit:** Warns before quitting if there are unsaved changes (`*` shown in the top bar).
- **Alternate screen buffer:** Restores your previous terminal output cleanly on exit.

## Keybindings

| Key | Action |
| --- | --- |
| `F2` / `Ctrl+S` | Save file |
| `Esc` | Exit (press twice if there are unsaved changes) |
| `Arrow keys` | Move cursor |
| `Home` / `End` | Jump to start / end of line |
| `Enter` | Insert newline |
| `Backspace` / `Delete` | Delete character |

## Build & Install

```sh
cargo build --release
sudo install -Dm755 target/release/vse /usr/local/bin/vse
```

Or install directly via Cargo:

```sh
cargo install verysimpleeditor
```

## Usage

```sh
vse <file>
```

If `<file>` does not exist yet, `vse` opens an empty buffer and creates it when you save.

## License

This project is licensed under the **GNU General Public License v2.0 or later** (`GPL-2.0-or-later`). See the [LICENSE](LICENSE "LICENSE") file for details.
