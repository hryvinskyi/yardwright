//! The check as a program of its own.

use std::process::ExitCode;

use yw_check_headers::judge;
use yw_extension_kit::serve;

fn main() -> ExitCode {
    serve(judge)
}
