//! Which names speak of a secret.

/// What a name holds that speaks of a secret, in small letters.
const OF_SECRETS: [&str; 6] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "credential",
];

/// The ends of a word that speaks of one. They stand inside of other words too, as in `keyboard`.
const ENDS_OF_SECRETS: [&str; 6] = ["key", "keys", "pass", "pwd", "auth", "authorization"];

/// Whether a name speaks of a password, of a token, of a key or of another secret.
pub(super) fn speaks_of_a_secret(name: &str) -> bool {
    let small = name.to_lowercase();
    if OF_SECRETS.iter().any(|word| small.contains(word)) {
        return true;
    }
    ENDS_OF_SECRETS.iter().any(|end| small.contains(end))
        && words(name).iter().any(|word| {
            let mut ends = ENDS_OF_SECRETS.iter();
            ends.any(|end| word.ends_with(end))
        })
}

/// The words of a name in small letters: `smtpPass`, `smtp_pass`, `smtp-pass` and `smtpPass2` have the
/// same two.
fn words(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut was_small = false;
    for letter in name.chars() {
        if !letter.is_alphabetic() || (was_small && letter.is_uppercase()) {
            words.push(String::new());
        }
        if letter.is_alphabetic()
            && let Some(word) = words.last_mut()
        {
            word.extend(letter.to_lowercase());
        }
        was_small = letter.is_lowercase();
    }
    words
}

/// The name that a text begins with, and what stands behind it. Which signs belong to a name beside
/// letters and digits is said by the caller.
pub(super) fn split_name<'t>(text: &'t str, signs: &[char]) -> (&'t str, &'t str) {
    let is_part = |letter: char| letter.is_alphanumeric() || signs.contains(&letter);
    let end = text.find(|letter| !is_part(letter)).unwrap_or(text.len());
    text.split_at_checked(end).unwrap_or((text, ""))
}

/// The first name of a line that speaks of a secret: the line with it, the name, and what stands behind.
pub(super) fn first_secret_name(line: &str) -> Option<(&str, &str, &str)> {
    let mut rest = line;
    while !rest.is_empty() {
        let (name, behind) = split_name(rest, &['_', '-', '.']);
        if speaks_of_a_secret(name) {
            let end = line.len().checked_sub(behind.len())?;
            let (with_name, _) = line.split_at_checked(end)?;
            return Some((with_name, name, behind));
        }
        // Past the sign that ended the name.
        let mut letters = behind.chars();
        letters.next();
        rest = letters.as_str();
    }
    None
}
