//! Which part of a section is shown.

use std::collections::BTreeSet;

/// The longest excerpt, in characters.
const LONGEST: usize = 600;

/// How much of the text before the first word that was asked for is shown.
const BEFORE: usize = 60;

/// Among how many of the words that were asked for the best place is looked for.
const MOST_PLACES: usize = 500;

/// The part of `text` in which most of the words of `question` stand, or its beginning when none does. Where it
/// leaves something out stands an ellipsis.
pub(crate) fn excerpt(text: &str, question: &str) -> String {
    let asked: BTreeSet<String> = words(question).map(|(_, word)| word).collect();
    let places: Vec<(usize, String)> = words(text)
        .filter(|(_, word)| asked.contains(word))
        .take(MOST_PLACES)
        .collect();
    let richness = |from: usize| {
        let near = places.iter().skip_while(|(at, _)| *at < from);
        let near = near.take_while(|(at, _)| *at < from + LONGEST - BEFORE);
        near.map(|(_, word)| word).collect::<BTreeSet<_>>().len()
    };
    let mut best = (0, 0);
    for (at, _) in &places {
        let richness = richness(*at);
        if richness > best.1 {
            best = (*at, richness);
        }
    }
    let length = text.chars().count();
    let from = if length <= LONGEST {
        0
    } else {
        begin_of_word(text, best.0.saturating_sub(BEFORE), best.0)
    };
    let shown: String = text.chars().skip(from).take(LONGEST).collect();
    let goes_on = from + LONGEST < length;
    let whole_words = shown.rsplit_once(char::is_whitespace).filter(|(words, _)| {
        let in_sight = places.iter().rfind(|(at, _)| *at < from + LONGEST);
        let has_last = in_sight.is_none_or(|(at, _)| from + words.chars().count() > *at);
        goes_on && has_last
    });
    let shown = whole_words.map_or(shown.as_str(), |(words, _)| words);
    let before = if from > 0 { "…" } else { "" };
    let after = if goes_on { "…" } else { "" };
    format!("{before}{}{after}", shown.trim())
}

/// The words of a text in small letters, each with the number of its first character.
fn words(text: &str) -> impl Iterator<Item = (usize, String)> {
    let mut signs = text.chars().enumerate().peekable();
    std::iter::from_fn(move || {
        while signs.next_if(|(_, sign)| !sign.is_alphanumeric()).is_some() {}
        let (at, _) = *signs.peek()?;
        let mut word = String::new();
        while let Some((_, sign)) = signs.next_if(|(_, sign)| sign.is_alphanumeric()) {
            word.extend(sign.to_lowercase());
        }
        Some((at, word))
    })
}

/// The number of the character at which the next word begins, from `from` on, when that is not behind `until`.
/// Otherwise `from`: an address is cut rather than left out.
fn begin_of_word(text: &str, from: usize, until: usize) -> usize {
    if from == 0 {
        return 0;
    }
    let mut behind = text.chars().enumerate().take(until).skip(from - 1);
    let space = behind.find(|(_, sign)| sign.is_whitespace());
    space.map_or(from, |(at, _)| at + 1)
}

#[cfg(test)]
mod tests {
    use super::excerpt;

    #[test]
    fn the_part_with_most_of_the_words_is_shown() {
        let filling = "filling ".repeat(200);
        let text = format!("An apple.\n{filling}Яблуко and a pear.\n{filling}");
        let shown = excerpt(&text, "apple яблуко pear");
        assert!(shown.starts_with("…filling"), "{shown}");
        assert!(shown.contains("Яблуко and a pear."), "{shown}");
        assert!(shown.ends_with("filling…"), "{shown}");
        assert!(shown.chars().count() <= 602, "{shown}");
        assert!(excerpt(&text, "plum").starts_with("An apple."));
        assert_eq!(excerpt("Short.", "plum"), "Short.");
    }

    #[test]
    fn a_word_within_a_long_address_is_shown() {
        let filling = "filling ".repeat(50);
        let address = format!("https://example.com/{}/refunds-guide", "a/".repeat(60));
        let shown = excerpt(&format!("{filling}{address} {filling}{filling}"), "refunds");
        assert!(shown.contains("/refunds-guide filling"), "{shown}");

        let address = format!("https://example.com/refunds-{}", "a".repeat(700));
        let shown = excerpt(
            &format!("{filling}apple {address} {filling}"),
            "apple refunds",
        );
        assert!(shown.contains("/refunds-a"), "{shown}");
    }
}
