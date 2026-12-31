use std::{
    env,
    fs::File,
    io::{self, BufRead, BufReader, IsTerminal, Read, Write},
    path::Path,
    process,
    time::{Duration, Instant},
};

use fileboxer::{CancellationToken, Monitor, Progress, VirtualDisk};
use serde_json::Value;

use crate::{
    arguments::GlobalOptions,
    error::{Error, Result},
};

const PASSWORD_VARIABLE: &str = "FILEBOXER_PASSWORD";
const PROGRESS_WIDTH: usize = 78;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// What all the commands share: the password, the output and the progress.
pub struct Context {
    options: GlobalOptions,
}

impl Context {
    pub fn new(options: GlobalOptions) -> Result<Self> {
        let sources = [options.password.is_some(), options.password_file.is_some(), options.password_stdin];
        if sources.into_iter().filter(|is_used| *is_used).count() > 1 {
            return Err(Error::Usage("Use only one of --password, --password-file and --password-stdin.".into()));
        }
        Ok(Self { options })
    }

    pub fn uses_input_for_password(&self) -> bool {
        self.options.password_stdin
    }

    pub fn open_for_reading(&self, path: &Path) -> Result<VirtualDisk> {
        Ok(VirtualDisk::open_read_only(path, self.password_of(path)?.as_deref())?)
    }

    pub fn open_for_writing(&self, path: &Path) -> Result<VirtualDisk> {
        Ok(VirtualDisk::open(path, self.password_of(path)?.as_deref())?)
    }

    fn password_of(&self, disk: &Path) -> Result<Option<String>> {
        if VirtualDisk::read_header(disk)?.is_encrypted() { self.password("Password: ", false) } else { Ok(None) }
    }

    /// Gets the password from the options, the environment or the user, in this order.
    pub fn password(&self, question: &str, confirm: bool) -> Result<Option<String>> {
        if let Some(password) = &self.options.password {
            return Ok(Some(password.clone()));
        }
        if let Some(file) = &self.options.password_file {
            return password_from_file(file).map(Some);
        }
        if self.options.password_stdin {
            return first_line(io::stdin().lock()).map(Some);
        }
        match env::var(PASSWORD_VARIABLE) {
            Ok(password) if !password.is_empty() => Ok(Some(password)),
            _ => ask_password(question, confirm),
        }
    }

    /// Shows the information that the user asked for.
    pub fn show(&self, json: &Value, write_text: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> Result<()> {
        let mut output = io::BufWriter::new(io::stdout().lock());
        if self.options.json {
            writeln!(output, "{json:#}")?;
        } else {
            write_text(&mut output)?;
        }
        Ok(output.flush()?)
    }

    /// Tells the user what was done.
    pub fn confirm(&self, json: &Value, text: &str) -> Result<()> {
        self.show(json, |output| if self.options.quiet { Ok(()) } else { writeln!(output, "{text}") })
    }

    /// Runs a long operation, which shows its progress and can be cancelled with Ctrl+C.
    pub fn run<T>(&self, operation: impl FnOnce(&mut Monitor<'_>) -> fileboxer::Result<T>) -> Result<T> {
        let token = CancellationToken::new();
        let handler_token = token.clone();
        // Without the handler, the operation is stopped at once, which is also safe for the disk.
        let _ = ctrlc::set_handler(move || {
            if handler_token.is_cancelled() {
                process::exit(130);
            }
            handler_token.cancel();
        });

        let mut line = ProgressLine { last_update: None };
        let mut monitor = Monitor::new().cancel_with(&token);
        if io::stderr().is_terminal() && !self.options.quiet && !self.options.json {
            monitor = monitor.on_progress(|progress| line.show(progress));
        }
        let result = operation(&mut monitor);
        drop(monitor);
        line.clear();
        Ok(result?)
    }
}

pub fn password_from_file(path: &Path) -> Result<String> {
    let file = File::open(path).map_err(|source| fileboxer::Error::Io { path: Some(path.to_owned()), source })?;
    first_line(file)
}

fn first_line(input: impl Read) -> Result<String> {
    let mut line = String::new();
    BufReader::new(input).read_line(&mut line)?;
    let line = line.trim_end_matches(['\r', '\n']);
    // Some editors put a mark at the start of the file.
    Ok(line.strip_prefix('\u{feff}').unwrap_or(line).to_owned())
}

/// Asks the user for a password, if there is a user to ask.
pub fn ask_password(question: &str, confirm: bool) -> Result<Option<String>> {
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Ok(None);
    }

    let ask = |question: &str| {
        eprint!("{question}");
        rpassword::read_password()
    };
    let password = ask(question)?;
    if confirm && ask("Repeat the password: ")? != password {
        return Err(Error::Usage("The passwords are not the same.".into()));
    }
    Ok(Some(password))
}

/// A line of the terminal that is written again and again.
struct ProgressLine {
    last_update: Option<Instant>,
}

impl ProgressLine {
    fn show(&mut self, progress: &Progress) {
        if self.last_update.is_some_and(|update| update.elapsed() < PROGRESS_INTERVAL) {
            return;
        }
        self.last_update = Some(Instant::now());
        let name = Path::new(&progress.current_item).file_name().unwrap_or_default().to_string_lossy();
        let text: String =
            format!("{:>3.0}% {name}", progress.fraction() * 100.0).chars().take(PROGRESS_WIDTH).collect();
        eprint!("\r{text:PROGRESS_WIDTH$}");
    }

    fn clear(&self) {
        if self.last_update.is_some() {
            eprint!("\r{:PROGRESS_WIDTH$}\r", "");
        }
    }
}
