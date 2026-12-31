//! The bounds of the form. A file that a person writes by hand can go beyond them: what does is shown and
//! changed there alone.

use super::place::{RowRefused, ToolsFault, ToolsField};
use super::server::{ServerIs, ToolServer};
use super::variable::VariableValue;

/// The most tool servers.
pub const MAX_SERVERS: usize = 10;

/// The most arguments of a program.
pub const MAX_ARGUMENTS: usize = 20;

/// The most headers of an address.
pub const MAX_HEADERS: usize = 10;

/// The most variables of an agent.
pub const MAX_VARIABLES: usize = 30;

/// The longest value of a variable, in bytes.
pub const MAX_VALUE_BYTES: usize = 4000;

/// The longest text of a server, in bytes.
pub const MAX_TEXT_BYTES: usize = 1000;

/// The longest form, in bytes of JSON: with every list full, it would not fit in one sealed text.
pub const MAX_BYTES: usize = 64 * 1024;

/// Whether the form shows the `value` of a variable.
pub(super) fn value(value: &VariableValue) -> Result<(), ToolsFault> {
    is_short(value.as_str(), MAX_VALUE_BYTES)
}

/// Whether the form shows `server`.
pub(super) fn server(server: &ToolServer) -> Result<(), RowRefused> {
    let one =
        |field: ToolsField, text| is_short(text, MAX_TEXT_BYTES).map_err(|why| field.refused(why));
    match &server.is {
        ServerIs::Program(program) => {
            one(ToolsField::Command, program.command())?;
            let arguments = program.arguments().iter().map(String::as_str);
            several(ToolsField::Argument, arguments, MAX_ARGUMENTS)
        }
        ServerIs::Address(address) => {
            one(ToolsField::Url, address.url())?;
            let headers = address.headers().iter().map(|header| header.name());
            several(ToolsField::Header, headers, MAX_HEADERS)
        }
    }
}

/// Whether there are `most` of these `texts` of `field` at most, and none is too long.
fn several<'a>(
    field: ToolsField,
    texts: impl ExactSizeIterator<Item = &'a str>,
    most: usize,
) -> Result<(), RowRefused> {
    if texts.len() > most {
        return Err(field.refused(ToolsFault::Many));
    }
    for (at, text) in texts.enumerate() {
        is_short(text, MAX_TEXT_BYTES).map_err(|why| field.refused_at(at, why))?;
    }
    Ok(())
}

fn is_short(text: &str, most: usize) -> Result<(), ToolsFault> {
    if text.len() > most {
        Err(ToolsFault::Long)
    } else {
        Ok(())
    }
}
