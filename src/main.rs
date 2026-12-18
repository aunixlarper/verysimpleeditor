use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;

struct RawMode {
    fd: i32,
    orig: libc::termios,
}

impl RawMode {
    fn enter() -> io::Result<Self> {
        let fd = io::stdin().as_raw_fd();
        let mut orig: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(fd, &mut orig) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut raw = orig;
        raw.c_iflag &= !(libc::BRKINT | libc::ICRNL | libc::INPCK | libc::ISTRIP | libc::IXON);
        raw.c_oflag &= !(libc::OPOST);
        raw.c_cflag |= libc::CS8;
        raw.c_lflag &= !(libc::ECHO | libc::ICANON | libc::IEXTEN | libc::ISIG);
        raw.c_cc[libc::VMIN] = 1;
        raw.c_cc[libc::VTIME] = 0;

        if unsafe { libc::tcsetattr(fd, libc::TCSAFLUSH, &raw) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { fd, orig })
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        unsafe {
            libc::tcsetattr(self.fd, libc::TCSAFLUSH, &self.orig);
        }
    }
}

fn terminal_size() -> (usize, usize) {
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    let fd = io::stdout().as_raw_fd();
    if unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut ws) } == 0 && ws.ws_col > 0 && ws.ws_row > 0
    {
        (ws.ws_col as usize, ws.ws_row as usize)
    } else {
        (80, 24)
    }
}

enum Key {
    Char(char),
    Enter,
    Backspace,
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Save,
    Esc,
    Unknown,
}

fn read_key(stdin: &mut io::StdinLock<'_>) -> io::Result<Key> {
    let mut buf = [0u8; 1];
    stdin.read_exact(&mut buf)?;

    match buf[0] {
        b'\r' | b'\n' => Ok(Key::Enter),
        127 | 8 => Ok(Key::Backspace),
        19 => Ok(Key::Save),
        27 => {
            let mut seq = [0u8; 4];
            let n = read_nonblocking(stdin, &mut seq)?;
            if n == 0 {
                return Ok(Key::Esc);
            }
            match &seq[..n] {
                b"[A" => Ok(Key::Up),
                b"[B" => Ok(Key::Down),
                b"[C" => Ok(Key::Right),
                b"[D" => Ok(Key::Left),
                b"[H" | b"OH" => Ok(Key::Home),
                b"[F" | b"OF" => Ok(Key::End),
                b"[3~" => Ok(Key::Delete),
                b"OQ" | b"[12~" => Ok(Key::Save),
                _ => Ok(Key::Unknown),
            }
        }
        b if b >= 32 => {
            let len = utf8_char_len(b);
            let mut bytes = [0u8; 4];
            bytes[0] = b;
            if len > 1 {
                stdin.read_exact(&mut bytes[1..len])?;
            }
            let s = std::str::from_utf8(&bytes[..len]).unwrap_or("\u{FFFD}");
            Ok(Key::Char(s.chars().next().unwrap_or('\u{FFFD}')))
        }
        _ => Ok(Key::Unknown),
    }
}

fn utf8_char_len(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first & 0b1110_0000 == 0b1100_0000 {
        2
    } else if first & 0b1111_0000 == 0b1110_0000 {
        3
    } else if first & 0b1111_1000 == 0b1111_0000 {
        4
    } else {
        1
    }
}

fn read_nonblocking(stdin: &mut io::StdinLock<'_>, out: &mut [u8]) -> io::Result<usize> {
    let fd = io::stdin().as_raw_fd();
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) };
    let res = stdin.read(out);
    unsafe { libc::fcntl(fd, libc::F_SETFL, flags) };
    match res {
        Ok(n) => Ok(n),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(0),
        Err(e) => Err(e),
    }
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

fn main() -> io::Result<()> {
    let Some(arg) = env::args().nth(1) else {
        eprintln!("usage: vse <file>");
        std::process::exit(1);
    };

    let path = PathBuf::from(&arg);
    let initial = fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = if initial.is_empty() {
        vec![String::new()]
    } else {
        initial.lines().map(ToOwned::to_owned).collect()
    };

    let _raw = RawMode::enter()?;
    let mut stdin = io::stdin().lock();
    let mut stdout = io::stdout().lock();

    write!(stdout, "\x1b[?1049h")?;
    let mut row = 0usize;
    let mut col = 0usize;
    let mut scroll = 0usize;
    let mut dirty = false;
    let mut confirm_quit = false;
    let mut status = String::from("F2 / Ctrl+S: Save | Esc: Exit");

    let run_result: io::Result<()> = (|| {
        loop {
            let (cols, rows) = terminal_size();
            let body_rows = rows.saturating_sub(2).max(1);

            if row < scroll {
                scroll = row;
            } else if row >= scroll + body_rows {
                scroll = row + 1 - body_rows;
            }

            let title = if dirty {
                format!(" vse: {arg} *")
            } else {
                format!(" vse: {arg}")
            };
            let clipped_title: String = title.chars().take(cols).collect();

            write!(
                stdout,
                "\x1b[?25l\x1b[H\x1b[47;30m{:<width$}\x1b[0m\r\n",
                clipped_title,
                width = cols
            )?;

            for r in 0..body_rows {
                let line_idx = scroll + r;
                if let Some(line) = lines.get(line_idx) {
                    let clipped: String = line.chars().take(cols).collect();
                    write!(stdout, "\x1b[2K{clipped}\r\n")?;
                } else {
                    write!(stdout, "\x1b[2K\r\n")?;
                }
            }

            let clipped_status: String = format!(" {status}").chars().take(cols).collect();
            write!(
                stdout,
                "\x1b[41;93m{:<width$}\x1b[0m",
                clipped_status,
                width = cols
            )?;

            let cursor_y = (row - scroll) + 2;
            let cursor_x = col.min(cols.saturating_sub(1)) + 1;
            write!(stdout, "\x1b[{cursor_y};{cursor_x}H\x1b[?25h")?;
            stdout.flush()?;

            match read_key(&mut stdin)? {
                Key::Esc => {
                    if !dirty || confirm_quit {
                        break;
                    }
                    confirm_quit = true;
                    status =
                        String::from("Unsaved changes! Press Esc again to quit, or F2 to save");
                }
                Key::Save => {
                    let content = lines.join("\n") + "\n";
                    match fs::write(&path, content) {
                        Ok(()) => {
                            dirty = false;
                            confirm_quit = false;
                            status = String::from("Saved!");
                        }
                        Err(err) => {
                            status = format!("Save error: {err}");
                        }
                    }
                }
                Key::Up => {
                    confirm_quit = false;
                    row = row.saturating_sub(1);
                    col = col.min(lines[row].chars().count());
                }
                Key::Down => {
                    confirm_quit = false;
                    if row + 1 < lines.len() {
                        row += 1;
                        col = col.min(lines[row].chars().count());
                    }
                }
                Key::Left => {
                    confirm_quit = false;
                    col = col.saturating_sub(1);
                }
                Key::Right => {
                    confirm_quit = false;
                    if col < lines[row].chars().count() {
                        col += 1;
                    }
                }
                Key::Home => {
                    confirm_quit = false;
                    col = 0;
                }
                Key::End => {
                    confirm_quit = false;
                    col = lines[row].chars().count();
                }
                Key::Enter => {
                    confirm_quit = false;
                    dirty = true;
                    status = String::from("F2 / Ctrl+S: Save | Esc: Exit");
                    let idx = char_to_byte_idx(&lines[row], col);
                    let tail = lines[row].split_off(idx);
                    row += 1;
                    col = 0;
                    lines.insert(row, tail);
                }
                Key::Backspace => {
                    confirm_quit = false;
                    if col > 0 {
                        dirty = true;
                        status = String::from("F2 / Ctrl+S: Save | Esc: Exit");
                        let idx = char_to_byte_idx(&lines[row], col - 1);
                        lines[row].remove(idx);
                        col -= 1;
                    } else if row > 0 {
                        dirty = true;
                        status = String::from("F2 / Ctrl+S: Save | Esc: Exit");
                        let current = lines.remove(row);
                        row -= 1;
                        col = lines[row].chars().count();
                        lines[row].push_str(&current);
                    }
                }
                Key::Delete => {
                    confirm_quit = false;
                    let len = lines[row].chars().count();
                    if col < len {
                        dirty = true;
                        status = String::from("F2 / Ctrl+S: Save | Esc: Exit");
                        let idx = char_to_byte_idx(&lines[row], col);
                        lines[row].remove(idx);
                    } else if row + 1 < lines.len() {
                        dirty = true;
                        status = String::from("F2 / Ctrl+S: Save | Esc: Exit");
                        let next = lines.remove(row + 1);
                        lines[row].push_str(&next);
                    }
                }
                Key::Char(c) => {
                    confirm_quit = false;
                    dirty = true;
                    status = String::from("F2 / Ctrl+S: Save | Esc: Exit");
                    let idx = char_to_byte_idx(&lines[row], col);
                    lines[row].insert(idx, c);
                    col += 1;
                }
                Key::Unknown => {}
            }
        }
        Ok(())
    })();
    let _ = write!(stdout, "\x1b[?25h\x1b[?1049l");
    let _ = stdout.flush();
    run_result
}
