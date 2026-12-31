//! One table of settings laid over another.

use std::collections::BTreeSet;

use toml::{Table, Value};

/// `base` with `over` laid on it: a table is joined with the one under it, and everything else, a
/// list too, is taken whole.
pub(super) fn laid_over(mut base: Table, over: Table) -> Table {
    for (key, over) in over {
        let laid = match (base.remove(&key), over) {
            (Some(Value::Table(under)), Value::Table(over)) => Value::Table(laid_over(under, over)),
            (_, over) => over,
        };
        base.insert(key, laid);
    }
    base
}

/// The keys at which `one` and `other` say different things, each by its whole name, which begins
/// with `place`. What stands there is left out: it can be a password.
pub(super) fn differing(place: &str, one: &Table, other: &Table) -> BTreeSet<String> {
    let empty = Table::new();
    let mut keys = BTreeSet::new();
    for key in one.keys().chain(other.keys()) {
        let name = format!("{place}.{key}");
        match (one.get(key), other.get(key)) {
            (Some(Value::Table(one)), Some(Value::Table(other))) => {
                keys.extend(differing(&name, one, other));
            }
            (Some(Value::Table(table)), None) | (None, Some(Value::Table(table))) => {
                keys.extend(differing(&name, table, &empty));
            }
            (one, other) => {
                if one != other {
                    keys.insert(name);
                }
            }
        }
    }
    keys
}
