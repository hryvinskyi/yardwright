//! What is asked for, what it is bound to, the key and the rules that cover it, and the document the
//! vault keeps. Pure values and decisions: nothing here reads a file, a clock or a random source.

mod approval;
mod bound;
mod digest;
mod encoding;
mod journal;
mod key;
mod names;
mod path;
mod permissions;
mod process;
mod redactor;
mod request;
mod rule;
mod run;
mod shown;
mod shown_text;
mod value;
mod vault;

#[cfg(test)]
pub(crate) mod testing;

pub use approval::{Approval, Declined, Scope};
pub use bound::{
    Argument, BoundFile, BoundUse, Fixed, Found, Interpreter, Script, Shape, ShapeError,
};
pub use digest::{Digest, HexError};
pub use journal::{
    ChainState, ItemSummary, JournalEnd, JournalEntry, JournalEvent, JournalKind, JournalReading,
    JournaledUse, RunEnd, UnwritableEntry, WhyNot,
};
pub use key::OperationKey;
pub use names::{
    Mapping, Mappings, MappingsError, SecretName, SecretNameError, VariableName, VariableNameError,
};
pub use path::{AbsolutePath, AbsolutePathError};
pub use permissions::{Delivery, Output, Permissions};
pub use process::{ProcessId, ProcessIdError, ProcessIdentity};
pub use redactor::{Redactor, StrippedOutput, StrippedStream};
pub use request::{
    ItemLabel, ItemLabelError, Reason, ReasonError, RequestError, RunRequest, UseRequest,
    UseRequestParts,
};
pub use rule::{Authority, Description, Rule};
pub use run::{
    CapturedStream, Ended, Outcome, OutputFormatError, ProgramOutput, RunId, RunValue, RunValues,
    StreamEnd,
};
pub use shown::{shown, shown_line, shown_lines};
pub use shown_text::ShownText;
pub use value::{JournalKey, OutputKey, SecretValue, SecretValueError};
pub use vault::{UnknownSecret, VaultDocument, VaultFormatError, VaultId};
