//! A call as a type names it.

use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};

use super::Term;
use crate::facts::NamePath;

/// A call whose result a type is.
///
/// In JSON it is what is called, and beside it `arguments` when there are any.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "Written")]
pub struct Call {
    /// What is called.
    pub callee: Callee,
    /// The types that the call itself gives to the parameters of what it calls, in their order. There
    /// are none when it does not write them.
    pub arguments: Vec<Term>,
}

/// What is called.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Callee {
    /// A function that a name leads to.
    Path(NamePath),
    /// A member of a value or of a type.
    Member {
        /// The type the member is taken of.
        receiver: Box<Term>,
        /// The member's name.
        name: String,
    },
}

impl Call {
    /// A call that gives no types.
    pub const fn of(callee: Callee) -> Self {
        Self {
            callee,
            arguments: Vec::new(),
        }
    }
}

/// The members of a call in JSON, of which one of the first two is there.
#[derive(Deserialize)]
struct Written {
    path: Option<NamePath>,
    member: Option<WrittenMember>,
    #[serde(default)]
    arguments: Vec<Term>,
}

#[derive(Deserialize)]
struct WrittenMember {
    receiver: Box<Term>,
    name: String,
}

#[derive(Serialize)]
struct MemberToWrite<'a> {
    receiver: &'a Term,
    name: &'a str,
}

impl TryFrom<Written> for Call {
    type Error = &'static str;

    fn try_from(written: Written) -> Result<Self, Self::Error> {
        let Written {
            path,
            member,
            arguments,
        } = written;
        let callee = match (path, member) {
            (Some(path), None) => Callee::Path(path),
            (None, Some(WrittenMember { receiver, name })) => Callee::Member { receiver, name },
            (None, None) | (Some(_), Some(_)) => return Err("a call is of one path or one member"),
        };
        Ok(Self { callee, arguments })
    }
}

impl Serialize for Call {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut call = serializer.serialize_struct("Call", 2)?;
        match &self.callee {
            Callee::Path(path) => call.serialize_field("path", path)?,
            Callee::Member { receiver, name } => {
                call.serialize_field("member", &MemberToWrite { receiver, name })?;
            }
        }
        if self.arguments.is_empty() {
            call.skip_field("arguments")?;
        } else {
            call.serialize_field("arguments", &self.arguments)?;
        }
        call.end()
    }
}
