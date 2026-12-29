//! `yw-secretd`, the host process of `yw secret`. It takes no argument and reads no environment
//! variable: whoever starts a process chooses those, and a program of the same user can start this one.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

use std::io::{self, Write};
use std::process::ExitCode;

/// For a start that is wrong whatever the state of the machine.
const USAGE: u8 = 2;

fn main() -> ExitCode {
    if std::env::args_os().len() > 1 {
        return refuse("yw-secretd takes no arguments");
    }
    serve()
}

/// Says why this process does nothing. When that cannot be written, the status says it alone.
fn refuse(why: &str) -> ExitCode {
    let _ = writeln!(io::stderr(), "{why}");
    ExitCode::from(USAGE)
}

#[cfg(target_os = "macos")]
use on_macos::serve;

#[cfg(not(target_os = "macos"))]
fn serve() -> ExitCode {
    refuse("yw-secretd needs macOS, whose keychain and windows it works with")
}

#[cfg(target_os = "macos")]
mod on_macos {
    use std::error::Error;
    use std::io;
    use std::process::{self, ExitCode};
    use std::sync::Arc;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use yw_secret::use_cases::Ports;
    use yw_secret_host::{
        Account, End, FileBinder, Host, JournalFile, KernelProcesses, Log, Places, PrivateRuns,
        SealedOutputs, Serving, SystemClock, SystemRandom, VaultPointer, end_on_signals,
        keep_no_core_files, say_only_where_a_thread_failed,
    };
    use yw_secret_macos::{
        ApprovalWindow, KeychainVault, MainLoop, MainThread, OutputPanel, SystemAuthentication,
        ValueWindow,
    };

    use super::refuse;

    /// The person's login keychain, from their home.
    const KEYCHAIN: &str = "Library/Keychains/login.keychain-db";

    /// What the vault's items are called in it.
    const SERVICE: &str = "dev.yardwright.secretd";

    /// How long the main thread has to leave the app's loop when all the rest has ended.
    const TO_LEAVE: Duration = Duration::from_secs(2);

    /// Told to end, it did; anything else is for whoever keeps it running to start it again.
    const FAILED: u8 = 1;

    pub(super) fn serve() -> ExitCode {
        say_only_where_a_thread_failed();
        let Some((main_loop, main_thread)) = MainLoop::claim() else {
            return refuse("yw-secretd does not run on its main thread");
        };
        let log = Log::new(io::stderr(), Arc::new(SystemClock));
        let serving = match start(&main_thread, &log) {
            Ok(serving) => serving,
            Err(error) => {
                log.problem("the host process does not start", &*error);
                return ExitCode::from(FAILED);
            }
        };
        let (ended, ends) = mpsc::channel();
        thread::spawn(move || {
            let status = match serving.wait() {
                End::Told => 0,
                End::Displaced => FAILED,
            };
            let _ = ended.send(status);
            main_thread.stop();
            // A window that does not close keeps the loop. By now nothing is left to lose.
            thread::sleep(TO_LEAVE);
            process::exit(status.into());
        });
        main_loop.run();
        ExitCode::from(ends.recv().unwrap_or(FAILED))
    }

    /// Puts the host process together and has it serve. Its windows open once the main thread runs the
    /// app's loop.
    fn start(main_thread: &MainThread, log: &Log) -> Result<Serving, Box<dyn Error>> {
        keep_no_core_files()?;
        let account = Account::current()?;
        let places = Places::of(&account);
        let random = Arc::new(SystemRandom);
        let vault = Arc::new(KeychainVault::new(
            account.home().join(KEYCHAIN),
            SERVICE,
            Arc::new(VaultPointer::new(places.clone())),
            random.clone(),
        )?);
        let runs = Arc::new(PrivateRuns::new(places.clone(), account, random.clone()));
        let ports = Ports {
            vault: vault.clone(),
            journal: Arc::new(JournalFile::new(places.clone())),
            binder: Arc::new(FileBinder::new()),
            launcher: runs.clone(),
            outputs: Arc::new(SealedOutputs::new(places.clone(), random.clone())),
            approver: Arc::new(ApprovalWindow::new(main_thread.clone())),
            secret_entry: Arc::new(ValueWindow::new(main_thread.clone())),
            authenticator: Arc::new(SystemAuthentication::new()),
            output_window: Arc::new(OutputPanel::new(main_thread.clone())),
            processes: Arc::new(KernelProcesses::new()),
            clock: Arc::new(SystemClock),
            random,
        };
        let host = Host::new(ports, log.clone())
            .at_start(move |log| match vault.tidy() {
                Ok(tidied) if tidied.deleted == 0 && tidied.left == 0 => {}
                Ok(tidied) => log.note(&format!(
                    "vault items that are not the vault: {} deleted, {} left",
                    tidied.deleted, tidied.left
                )),
                Err(error) => log.problem("tidying the vault", &error),
            })
            .at_start(move |log| {
                if let Err(error) = runs.clear() {
                    log.problem("clearing what earlier runs left", &error);
                }
            });
        end_on_signals(&host.stopper())?;
        Ok(host.serve(&places)?)
    }
}
