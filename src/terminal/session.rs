use std::io::{self, Read, Write};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// Owns a child process connected to a pseudo-terminal.
pub struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
    output: Receiver<io::Result<Vec<u8>>>,
}

impl PtySession {
    /// Spawn a command inside a new PTY.
    pub fn spawn<I, S>(program: &str, args: I, columns: u16, rows: u16) -> io::Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        Self::spawn_with_env(program, args, columns, rows, &[])
    }

    /// Spawn a command with additional environment variables.
    pub fn spawn_with_env<I, S>(
        program: &str,
        args: I,
        columns: u16,
        rows: u16,
        environment: &[(&str, &str)],
    ) -> io::Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols: columns,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(io::Error::other)?;

        let mut command = CommandBuilder::new(program);
        for arg in args {
            command.arg(arg);
        }
        command.env("TERM", "xterm-256color");
        for (key, value) in environment {
            command.env(key, value);
        }

        let child = pair
            .slave
            .spawn_command(command)
            .map_err(io::Error::other)?;
        let mut reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let writer = pair.master.take_writer().map_err(io::Error::other)?;
        let (sender, output) = mpsc::channel();

        thread::Builder::new()
            .name("terminal-pty-reader".into())
            .spawn(move || {
                let mut buffer = [0_u8; 4096];
                loop {
                    match reader.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(count) => {
                            if sender.send(Ok(buffer[..count].to_vec())).is_err() {
                                break;
                            }
                        }
                        Err(error) => {
                            let _ = sender.send(Err(error));
                            break;
                        }
                    }
                }
            })?;

        Ok(Self {
            master: pair.master,
            writer,
            child,
            output,
        })
    }

    /// Spawn the user's configured shell, falling back to /bin/sh.
    pub fn spawn_default(columns: u16, rows: u16) -> io::Result<Self> {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned());
        Self::spawn(&shell, std::iter::empty::<&str>(), columns, rows)
    }

    /// Send keyboard input or other bytes to the child process.
    pub fn write_input(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.writer.write_all(bytes)?;
        self.writer.flush()
    }

    /// Receive one output chunk without blocking.
    pub fn try_read(&self) -> io::Result<Option<Vec<u8>>> {
        match self.output.try_recv() {
            Ok(Ok(bytes)) => Ok(Some(bytes)),
            Ok(Err(error)) => Err(error),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => Ok(None),
        }
    }

    /// Update PTY dimensions and notify the child process.
    pub fn resize(&self, columns: u16, rows: u16) -> io::Result<()> {
        self.master
            .resize(PtySize {
                rows,
                cols: columns,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(io::Error::other)
    }

    /// Check whether the child has exited without blocking.
    pub fn try_wait(&mut self) -> io::Result<Option<portable_pty::ExitStatus>> {
        self.child.try_wait()
    }

    pub fn process_id(&self) -> Option<u32> {
        self.child.process_id()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[cfg(unix)]
    #[test]
    fn runs_a_command_and_receives_its_output() {
        let session = PtySession::spawn("/bin/sh", ["-c", "printf pty-ready"], 80, 24)
            .expect("spawn shell command");
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut output = Vec::new();

        while Instant::now() < deadline {
            while let Some(chunk) = session.try_read().expect("read PTY output") {
                output.extend_from_slice(&chunk);
            }
            if String::from_utf8_lossy(&output).contains("pty-ready") {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }

        assert!(String::from_utf8_lossy(&output).contains("pty-ready"));
    }

    #[cfg(unix)]
    #[test]
    fn forwards_input_to_the_child_process() {
        let mut session = PtySession::spawn(
            "/bin/sh",
            ["-c", "read line; printf 'got:%s' \"$line\""],
            80,
            24,
        )
        .expect("spawn shell command");
        session.write_input(b"hello\n").expect("write PTY input");

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut output = Vec::new();
        while Instant::now() < deadline {
            while let Some(chunk) = session.try_read().expect("read PTY output") {
                output.extend_from_slice(&chunk);
            }
            if String::from_utf8_lossy(&output).contains("got:hello") {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }

        assert!(String::from_utf8_lossy(&output).contains("got:hello"));
    }
}
