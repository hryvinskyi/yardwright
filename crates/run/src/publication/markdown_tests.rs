//! How a line of plain text is written so that a forge shows it as it is.

use super::of_plain;

fn assert_written(cases: &[(&str, &str)]) {
    for (line, markdown) in cases {
        assert_eq!(of_plain(line), *markdown, "{line}");
    }
}

#[test]
fn no_tag_opens_nobody_is_called_and_only_paired_backticks_make_code() {
    assert_written(&[
        ("Ends </details> early", "Ends &lt;/details> early"),
        ("Opens <!-- a comment", "Opens &lt;!-- a comment"),
        ("Leaves ` for @bob", r"Leaves \` for @&#x200B;bob"),
        (
            "Reads `<b> @param[*]` and <b>",
            "Reads `<b> @param[*]` and &lt;b>",
        ),
        (
            "Pairs ``a ` @b`` with ` @c",
            r"Pairs ``a ` @b`` with \` @&#x200B;c",
        ),
        (r"Escapes \` and \<b>", r"Escapes \\\` and \\&lt;b>"),
        (r"Ends `a\` <b>", r"Ends `a\` &lt;b>"),
        ("```sh runs", r"\`\`\`sh runs"),
        ("```sh``` runs", "```sh``` runs"),
        ("Tells &#64;bob of R&D", "Tells &amp;#64;bob of R&D"),
        (
            "Mails bob@example.com, not é@bob",
            "Mails bob@example.com, not é@&#x200B;bob",
        ),
    ]);
}

#[test]
fn what_would_mark_up_the_text_is_shown_as_it_was_written() {
    assert_written(&[
        ("a * b*", r"a \* b\*"),
        ("~~~ runs", r"\~\~\~ runs"),
        (
            "[tests]: https://example.com",
            r"\[tests\]: https://example.com",
        ),
        (
            "![x](https://example.com/p.png)",
            r"!\[x\](https://example.com/p.png)",
        ),
        ("__init__.py", r"\_\_init\_\_.py"),
        ("a_name, é_1", "a_name, é_1"),
        ("_a_ `b`_", r"\_a\_ `b`\_"),
    ]);
}

#[test]
fn no_line_begins_a_quote_a_heading_a_list_or_a_rule() {
    assert_written(&[
        (">a > b", r"\>a > b"),
        ("# Not a heading", r"\# Not a heading"),
        ("##", r"\##"),
        ("#41 is # one", "#41 is # one"),
        ("- a - b", r"\- a - b"),
        ("+", r"\+"),
        ("-1 or +1", "-1 or +1"),
        ("---", r"\---"),
        ("-- -", r"\-- -"),
        ("--all", "--all"),
        ("1. a 2. b", r"1\. a 2. b"),
        ("123456789)", r"123456789\)"),
        ("1234567890. a", "1234567890. a"),
        ("1.5 or 2", "1.5 or 2"),
    ]);
}

#[test]
fn an_address_that_a_forge_makes_a_link_of_stays_whole() {
    assert_written(&[
        (
            "Uses https://example.com/a/_w_*[x of @bob",
            "Uses https://example.com/a/_w_*[x of @&#x200B;bob",
        ),
        (
            "Moves www.example.com/~a/ to www.example.com/docs_(old)",
            "Moves www.example.com/~a/ to www.example.com/docs_(old)",
        ),
        ("(http://example.com/_a_)", "(http://example.com/_a_)"),
        (
            "https://example.com/L’Équipe https://example.com/a)b",
            "https://example.com/L’Équipe https://example.com/a)b",
        ),
        ("*https://example.com/~a/*", r"\*https://example.com/~a/*"),
        ("_www.example.com/~a/_.", r"\_www.example.com/~a/_."),
        ("-HTTPS://example.com/~a/", "-HTTPS://example.com/~a/"),
        ("https://☃.example.com/~a/", "https://☃.example.com/~a/"),
        ("https://*.example.com/", r"https://\*.example.com/"),
        ("xhttps://example.com/~a/", r"xhttps://example.com/\~a/"),
        ("[www.example.com/~a/]", r"\[www.example.com/\~a/\]"),
    ]);
}

#[test]
fn a_link_takes_in_nothing_that_stands_around_its_address() {
    assert_written(&[
        (
            "[https://example.com/a], b",
            r"\[https://example.com/a<!-- -->\], b",
        ),
        (
            "(https://example.com/a_(b)),c",
            "(https://example.com/a_(b)<!-- -->),c",
        ),
        (
            "(see https://example.com/a)-b",
            "(see https://example.com/a<!-- -->)-b",
        ),
        (
            "{https://example.com/{id}}",
            "{https://example.com/{id}<!-- -->}",
        ),
        (
            "“https://example.com/a” «https://example.com/a» ‘https://example.com/a’",
            "“https://example.com/a<!-- -->” «https://example.com/a<!-- -->» \
             ‘https://example.com/a<!-- -->’",
        ),
        (
            "\"https://example.com/a\",b",
            "\"https://example.com/a<!-- -->\",b",
        ),
        (
            "**https://example.com/a**-b",
            r"\*\*https://example.com/a<!-- -->\*\*-b",
        ),
        (
            "_https://example.com/a_(b)_—c",
            r"\_https://example.com/a_(b)<!-- -->\_—c",
        ),
        (
            "'https://example.com/a's',b",
            "'https://example.com/a's<!-- -->',b",
        ),
        (
            "<https://example.com/a>",
            "&lt;https://example.com/a<!-- -->>",
        ),
        (
            "https://example.com/_a_<_b_",
            r"https://example.com/_a<!-- -->\_&lt;\_b\_",
        ),
    ]);
}

#[test]
fn no_name_in_an_address_is_called_whether_or_not_it_becomes_a_link() {
    assert_written(&[
        (
            "[see https://example.com/@bob?by=@bob]",
            r"\[see https://example.com/%40bob?by=%40bob<!-- -->\]",
        ),
        (
            "https://alice@example.com/~a/@bob",
            r"https://alice<!-- -->@&#x200B;example.com/\~a/@&#x200B;bob",
        ),
        ("https://@bob", "https://@&#x200B;bob"),
        (
            "https://example.com/?a&b=1&#64;bob",
            "https://example.com/?a&b=1<!-- -->&amp;#64;bob",
        ),
        (
            "https://example.com/`a `@bob`",
            r"https://example.com/<!-- -->`a `@&#x200B;bob\`",
        ),
        (
            "ftp://example.com/` @bob `",
            "ftp://example.com/<!-- -->` @bob `",
        ),
    ]);
}
