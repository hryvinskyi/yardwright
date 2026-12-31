//! The words that hold an English sentence together and say nothing of what it is about.

/// Articles, prepositions, pronouns, auxiliary verbs, question words and conjunctions. A verb that
/// means something in code, such as `call`, `use` or `read`, is none of them.
const FUNCTION_WORDS: [&str; 129] = [
    "a", "an", "the", "of", "to", "in", "on", "at", "by", "for", "from", "with", "without", "as",
    "and", "or", "but", "nor", "not", "no", "is", "are", "was", "were", "be", "been", "being",
    "it", "its", "this", "that", "these", "those", "there", "here", "which", "who", "whom",
    "whose", "what", "when", "where", "why", "how", "whether", "if", "then", "than", "so", "do",
    "does", "did", "done", "has", "have", "had", "having", "can", "could", "may", "might", "must",
    "shall", "should", "will", "would", "i", "me", "my", "we", "our", "us", "you", "your", "he",
    "she", "they", "them", "their", "his", "her", "one", "ones", "all", "any", "each", "every",
    "some", "such", "only", "own", "same", "other", "another", "more", "most", "much", "many",
    "few", "less", "least", "into", "onto", "out", "over", "under", "up", "down", "off", "about",
    "after", "again", "against", "before", "between", "both", "during", "further", "once", "too",
    "very", "just", "also", "yet", "still", "while", "because", "until", "through",
];

/// Whether a word only holds a sentence together, however it is written.
pub(crate) fn is_function_word(word: &str) -> bool {
    FUNCTION_WORDS
        .iter()
        .any(|known| known.eq_ignore_ascii_case(word))
}
