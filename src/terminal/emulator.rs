use std::io;

use super::{Parser, PtySession, Screen};

/// A headless terminal instance connecting a PTY, VT parser, and screen model.
///
/// A window/event loop should call process_output regularly, forward keyboard
/// bytes with write_input, and read screen() when it needs to render.
pub struct Terminal {
    session: PtySession,
    parser: Parser,
    screen: Screen,
}

impl Terminal {
    /// Launch a command and connect its PTY output to a new screen.
    pub fn spawn<I, S>(
        program: &str,
        args: I,
        width: usize,
        height: usize,
        scrollback_limit: usize,
    ) -> io::Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        Self::spawn_with_env(program, args, width, height, scrollback_limit, &[])
    }

    /// Launch a command with additional environment variables.
    pub fn spawn_with_env<I, S>(
        program: &str,
        args: I,
        width: usize,
        height: usize,
        scrollback_limit: usize,
        environment: &[(&str, &str)],
    ) -> io::Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        let (columns, rows) = pty_dimensions(width, height)?;
        let session = PtySession::spawn_with_env(program, args, columns, rows, environment)?;

        Ok(Self {
            session,
            parser: Parser::new(),
            screen: Screen::new(width, height, scrollback_limit),
        })
    }

    /// Launch the user's configured shell, falling back to /bin/sh.
    pub fn spawn_default(width: usize, height: usize, scrollback_limit: usize) -> io::Result<Self> {
        let (columns, rows) = pty_dimensions(width, height)?;
        let session = PtySession::spawn_default(columns, rows)?;

        Ok(Self {
            session,
            parser: Parser::new(),
            screen: Screen::new(width, height, scrollback_limit),
        })
    }

    /// Drain all currently available PTY output into the parser and screen.
    ///
    /// Returns the number of bytes processed. This method never waits for more
    /// output; call it from the application's normal event loop.
    pub fn process_output(&mut self) -> io::Result<usize> {
        let mut processed = 0;

        while let Some(bytes) = self.session.try_read()? {
            processed += bytes.len();
            self.parser.advance(&mut self.screen, &bytes);
        }

        Ok(processed)
    }

    /// Send terminal input bytes to the child process.
    pub fn write_input(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.session.write_input(bytes)
    }

    /// Resize both the screen model and the underlying PTY.
    pub fn resize(&mut self, width: usize, height: usize) -> io::Result<()> {
        let (columns, rows) = pty_dimensions(width, height)?;
        self.session.resize(columns, rows)?;
        self.screen.resize(width, height);
        Ok(())
    }

    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    pub fn scroll_view_by(&mut self, amount: isize) -> bool {
        self.screen.scroll_view_by(amount)
    }

    pub fn focus_reporting(&self) -> bool {
        self.screen.focus_reporting()
    }

    pub fn process_id(&self) -> Option<u32> {
        self.session.process_id()
    }

    pub fn try_wait(&mut self) -> io::Result<Option<portable_pty::ExitStatus>> {
        self.session.try_wait()
    }
}

fn pty_dimensions(width: usize, height: usize) -> io::Result<(u16, u16)> {
    if width == 0 || height == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "terminal dimensions must be non-zero",
        ));
    }

    let columns = u16::try_from(width).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "terminal width exceeds PTY limit",
        )
    })?;
    let rows = u16::try_from(height).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "terminal height exceeds PTY limit",
        )
    })?;

    Ok((columns, rows))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::{Duration, Instant};

    fn row_text(terminal: &Terminal, row: usize) -> String {
        terminal
            .screen()
            .row(row)
            .unwrap()
            .iter()
            .map(|cell| cell.character)
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn connects_pty_output_to_vt_parser_and_screen() {
        let mut terminal = Terminal::spawn(
            "/bin/sh",
            ["-c", "printf '\\033[32mready\\033[0m'"],
            20,
            2,
            10,
        )
        .expect("spawn terminal");

        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            terminal.process_output().expect("process output");
            if row_text(&terminal, 0).starts_with("ready") {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }

        assert!(row_text(&terminal, 0).starts_with("ready"));
        assert_eq!(
            terminal.screen().row(0).unwrap()[0].style.foreground,
            super::super::Color::Indexed(2)
        );
    }

    #[cfg(unix)]
    #[test]
    fn terminal_forwards_input_and_parses_the_response() {
        let mut terminal = Terminal::spawn(
            "/bin/sh",
            ["-c", "read line; printf 'received:%s\\n' \"$line\""],
            30,
            2,
            10,
        )
        .expect("spawn terminal");
        terminal.write_input(b"hello\n").expect("send input");

        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            terminal.process_output().expect("process output");
            if row_text(&terminal, 0).contains("received:hello") {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }

        assert!(row_text(&terminal, 0).contains("received:hello"));
    }

    #[test]
    fn rejects_zero_sized_terminal() {
        assert_eq!(
            pty_dimensions(0, 24).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
