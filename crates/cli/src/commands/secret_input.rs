//! Reading a secret a person gives a command on standard input: at a terminal one line, never
//! echoed where that can be done; piped in, all of it. A secret is never an argument, so it stays
//! out of the shell's history and the process list.

use std::io::{self, IsTerminal, Read};

/// Where a command reads a secret from.
pub(crate) trait TokenInput {
    /// Whether it is a terminal a person types or pastes at.
    fn is_terminal(&self) -> bool;

    /// One line typed at the terminal after `prompt`, never echoed.
    ///
    /// # Errors
    /// When it cannot be read without echo: no controlling terminal, or no console to switch the
    /// echo off on.
    fn hidden_line(&mut self, prompt: &str) -> io::Result<String>;

    /// One line typed at the terminal after `prompt`, echoed as typed.
    ///
    /// # Errors
    /// When the input cannot be read.
    fn visible_line(&mut self, prompt: &str) -> io::Result<String>;

    /// Everything that is piped in, up to its end.
    ///
    /// # Errors
    /// When the input cannot be read.
    fn everything(&mut self) -> io::Result<String>;

    /// Tells the person something before reading.
    fn warn(&mut self, text: &str);
}

/// Whether a line that a person typed is a yes.
pub(crate) fn is_yes(line: &str) -> bool {
    ["y", "yes"].contains(&line.trim().to_ascii_lowercase().as_str())
}

/// The process's standard input; at a terminal, the line is read from the terminal with echo off,
/// unless `hides` is false.
pub(crate) struct StandardInput {
    /// Whether a line can be read hidden: false in a terminal known to have no console behind it,
    /// where reading the console would wait forever.
    pub(crate) hides: bool,
}

impl StandardInput {
    /// Standard input under this environment. On Windows, a terminal of the MSYS runtime (Git
    /// Bash's mintty, say) is a pipe that only looks like a terminal: no console stands behind it
    /// to read from without echo.
    pub(crate) fn new(var: &impl Fn(&str) -> Option<String>) -> Self {
        Self {
            hides: !(cfg!(windows) && var("MSYSTEM").is_some()),
        }
    }
}

impl TokenInput for StandardInput {
    fn is_terminal(&self) -> bool {
        io::stdin().is_terminal()
    }

    fn hidden_line(&mut self, prompt: &str) -> io::Result<String> {
        if !self.hides {
            return Err(io::Error::other("no console to read from without echo"));
        }
        rpassword::prompt_password(prompt)
    }

    fn visible_line(&mut self, prompt: &str) -> io::Result<String> {
        eprint!("{prompt}");
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        Ok(line)
    }

    fn everything(&mut self) -> io::Result<String> {
        let mut text = String::new();
        io::stdin().lock().read_to_string(&mut text)?;
        Ok(text)
    }

    fn warn(&mut self, text: &str) {
        eprintln!("warning: {text}");
    }
}

/// What a person is told while a secret is read.
pub(crate) struct Prompts<'a> {
    /// The prompt of the hidden read.
    pub(crate) hidden: &'a str,
    /// The prompt where the line cannot be read without showing it.
    pub(crate) visible: &'a str,
    /// The warning before that visible read.
    pub(crate) warning: &'a str,
}

/// The text on `input`: at a terminal one line, not echoed, or — where that cannot be done —
/// echoed after the warning; all of the input otherwise.
///
/// # Errors
/// When the input cannot be read.
pub(crate) fn read_secret(
    input: &mut impl TokenInput,
    prompts: &Prompts<'_>,
) -> io::Result<String> {
    if input.is_terminal() {
        input.hidden_line(prompts.hidden).or_else(|_| {
            input.warn(prompts.warning);
            input.visible_line(prompts.visible)
        })
    } else {
        input.everything()
    }
}
