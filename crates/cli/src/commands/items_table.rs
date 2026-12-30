//! `yw items --all --csv`: every item of the project as a table on standard output.

use std::io::{self, Write as _};

use crate::context::Context;
use crate::failure::Failure;

/// Prints the table as it arrives.
///
/// # Errors
/// The [`Failure`] of the call. One that comes after a part was printed says that the table is not whole.
pub async fn print(ctx: &Context) -> Result<(), Failure> {
    if ctx.printer.is_json() {
        return Err(Failure::config(
            "invalid_arguments",
            "The table is printed as CSV, not as JSON: leave --json out.",
        ));
    }
    let connection = ctx.connect().await?;
    let client = &connection.client;
    let table = client.items_table().await;
    let mut table = table.map_err(|error| connection.failed(error))?;
    let mut stdout = io::stdout();
    loop {
        match table.next().await {
            Ok(Some(part)) => stdout.write_all(&part).map_err(not_written)?,
            Ok(None) => return stdout.flush().map_err(not_written),
            Err(error) => {
                tracing::debug!(error = %error, "the table did not come whole");
                return Err(Failure::unreachable(
                    "table_broken_off",
                    format!(
                        "The connection to the yw server at {} broke off, so what was printed is not the whole table; run the command again.",
                        client.server()
                    ),
                ));
            }
        }
    }
}

fn not_written(error: io::Error) -> Failure {
    Failure::refused(
        "table_not_written",
        format!(
            "Standard output did not take the table, so what was written is not the whole of it: {error}."
        ),
    )
}
