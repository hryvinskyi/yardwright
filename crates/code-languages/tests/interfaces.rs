//! What documents of interfaces say, and what is told of those that cannot be read whole.
#![cfg(test)]

use yw_code_languages::{InterfaceReport, Languages};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::RelativePath;

fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

fn read(file: &str, text: &str) -> InterfaceReport {
    let (languages, file) = (Languages::standard(), path(file));
    let reader = languages.interfaces_of(&file).expect("a reader");
    reader.operations(&file, text.as_bytes())
}

/// `side operation: method route, name of the operation, title version`.
fn operations(report: &InterfaceReport) -> Vec<String> {
    let operations = report.operations.iter();
    operations
        .map(|one| {
            let fact = &one.fact;
            format!(
                "{} {}: {} {}, {}, {} {}",
                fact.side.words(),
                fact.operation,
                fact.method.as_deref().unwrap_or("-"),
                fact.route.as_deref().unwrap_or("-"),
                one.name.as_deref().unwrap_or("-"),
                fact.title,
                fact.version.as_deref().unwrap_or("-"),
            )
        })
        .collect()
}

/// `reason line detail`, with 0 for a gap of the whole document.
fn gaps(report: &InterfaceReport) -> Vec<String> {
    let told = |gap: &Gap| {
        let line = gap.site.map_or(0, |site| site.place.line);
        let detail = gap.detail.as_deref().unwrap_or_default();
        format!("{:?} {line} {detail}", gap.reason)
    };
    report.gaps.iter().map(told).collect()
}

#[test]
fn a_document_is_known_by_the_name_of_its_file() {
    let languages = Languages::standard();
    for (file, is_read) in [
        ("openapi.json", true),
        ("api/Shop.OpenAPI.yaml", true),
        ("asyncapi.yml", true),
        ("openapi.md", false),
        ("openapi", false),
        ("myopenapi.json", false),
        ("openapi.lock.json", false),
    ] {
        let found = languages.interfaces_of(&path(file)).is_some();
        assert_eq!(found, is_read, "{file}");
    }
}

const SHOP: &str = "
openapi: 3.1.0
info: {title: Shop, version: 1.0}
x-common: &common
  delete: {operationId: removeWidget}
paths:
  x-note: {get: {operationId: none}}
  /widgets:
    summary: All of them
    get: {operationId: listWidgets}
    additionalOperations:
      copy: {operationId: copyWidgets}
  /widgets/{id}:
    $ref: '#/components/pathItems/one~1widget%7Bid%7D'
    head: {}
  /gadgets/{id}: *common
components:
  pathItems:
    one/widget{id}:
      get: {operationId: showWidget}
";

#[test]
fn a_document_of_openapi_tells_its_operations_by_method_and_route() {
    let expected = [
        "describes removeWidget: DELETE /gadgets/{id}, removeWidget, Shop 1.0",
        "describes listWidgets: GET /widgets, listWidgets, Shop 1.0",
        "describes copyWidgets: COPY /widgets, copyWidgets, Shop 1.0",
        // An operation that has no name is told by its request.
        "describes HEAD /widgets/{id}: HEAD /widgets/{id}, -, Shop 1.0",
        "describes showWidget: GET /widgets/{id}, showWidget, Shop 1.0",
    ];
    let report = read("openapi.yaml", SHOP);
    assert_eq!(operations(&report), expected);
    assert_eq!(gaps(&report), [""; 0]);

    let json = r##"{
      "openapi": "3.0.3",
      "info": {"version": 2, "title": "Shop \ud83d\ude00"},
      "paths": {"/widgets/{id}": {"get": {"operationId": "show\u0057idget"}, "parameters": null}}
    }"##;
    let report = read("openapi.json", json);
    let expected = "describes showWidget: GET /widgets/{id}, showWidget, Shop \u{1f600} 2";
    assert_eq!(operations(&report), [expected]);
}

const EVENTS: &str = "
asyncapi: 2.6.0
info: {title: Orders, version: 4.0.0}
channels:
  orders:
    subscribe:
      operationId: tellOrder
      message:
        oneOf:
          - $ref: '#/components/messages/OrderPlaced'
          - {name: OrderClosed}
  payments:
    publish:
      operationId: onPayment
      message: {$ref: '#/components/messages/paid'}
components:
  messages:
    OrderPlaced: {payload: {type: object}}
    paid: {name: PaymentMade}
";

const EVENTS_BY_OPERATION: &str = "
asyncapi: 3.0.0
info: {title: Orders, version: 4.0.0}
channels:
  sales:
    address: orders
    messages:
      OrderPlaced: {payload: {type: object}}
      closed: {name: OrderClosed}
  money:
    address: payments
    messages:
      paid: {$ref: '#/components/messages/PaymentMade'}
      failed: {name: PaymentFailed}
operations:
  tellOrder:
    action: send
    channel: {$ref: '#/channels/sales'}
  onPayment:
    action: receive
    channel: {$ref: '#/channels/money'}
    messages:
      - $ref: '#/channels/money/messages/paid'
components:
  messages:
    PaymentMade: {}
";

#[test]
fn a_document_of_asyncapi_says_which_events_are_sent_and_which_are_received() {
    let expected = [
        "provides OrderClosed: - orders, tellOrder, Orders 4.0.0",
        "provides OrderPlaced: - orders, tellOrder, Orders 4.0.0",
        "uses PaymentMade: - payments, onPayment, Orders 4.0.0",
    ];
    for text in [EVENTS, EVENTS_BY_OPERATION] {
        let report = read("asyncapi.yaml", text);
        let mut told = operations(&report);
        told.sort();
        assert_eq!(told, expected);
        assert_eq!(gaps(&report), [""; 0]);
    }
}

#[test]
fn an_event_that_nothing_names_or_places_is_a_gap() {
    let nameless = EVENTS.replace("{name: OrderClosed}", "{title: Closed}");
    let report = read("asyncapi.yaml", &nameless);
    assert_eq!(report.operations.len(), 2);
    assert_eq!(
        gaps(&report),
        ["UnresolvedName 6 an event on orders has no name"]
    );

    let odd = EVENTS_BY_OPERATION
        .replace("    address: orders\n", "")
        .replace("action: receive", "action: relay");
    let report = read("asyncapi.yaml", &odd);
    assert_eq!(operations(&report), [""; 0]);
    assert_eq!(
        gaps(&report),
        [
            "GrammarError 18 onPayment says neither that it sends nor that it receives",
            "UnresolvedName 15 the address of the channel of tellOrder is not stated",
        ]
    );
}

#[test]
fn the_place_of_an_operation_counts_the_bytes_of_the_file() {
    let text = "\u{feff}# Крамниця 🛒\r\nopenapi: 3.0.0\r\ninfo: {title: Крамниця, version: '1'}\r\n\
                paths:\r\n  /товари: {summary: Усі товари, get: {operationId: list}}\r\n";
    let report = read("openapi.yaml", text);
    let [one] = report.operations.as_slice() else {
        panic!("one operation: {report:?}");
    };
    let site = one.fact.site;
    let (start, end) = (site.span.start as usize, site.span.end as usize);
    assert_eq!((&text[start..end], site.place.line), ("get", 5));
}

#[test]
fn a_document_that_cannot_be_read_is_a_gap_at_the_place_that_says_so() {
    let deep = format!("{{\"openapi\": {}", "[".repeat(200));
    let deep_flow = format!("openapi: 3.0.0\npaths: {}", "[".repeat(200));
    let versionless = "openapi: 3.0.0\npaths: {}";
    for (file, text, expected) in [
        (
            "openapi.json",
            "{\"openapi\": \"3.0.0\",\n \"paths\": {]}",
            "GrammarError 2 the text is no JSON",
        ),
        ("openapi.json", "", "GrammarError 1 the text is no JSON"),
        (
            "openapi.json",
            deep.as_str(),
            "GrammarError 1 the text is nested too deep",
        ),
        (
            "openapi.yaml",
            "# later\n",
            "GrammarError 1 the file holds no document",
        ),
        (
            "openapi.yaml",
            "openapi: 3.0.0\n---\nopenapi: 3.0.0\n",
            "GrammarError 2 the file holds more than one document",
        ),
        (
            "openapi.yaml",
            "openapi: 3.0.0\npaths: &all\n  /own: *all\n",
            "GrammarError 3 an alias stands inside of what it leads to",
        ),
        (
            "openapi.yaml",
            "openapi: 3.0.0\npaths:\n  [a, b]: {}\n",
            "GrammarError 3 a key is no text",
        ),
        (
            "openapi.json",
            "{\"swagger\": \"2.0\"}",
            "VersionUnknown 0 the document does not say that it is of OpenAPI 3",
        ),
        (
            "asyncapi.yaml",
            "asyncapi: 1.2.0",
            "VersionUnknown 1 the document does not say that it is of AsyncAPI 2 or 3",
        ),
        (
            "openapi.yaml",
            versionless,
            "VersionUnknown 0 the document gives itself no version that can be told",
        ),
        (
            "openapi.yaml",
            "openapi: 3.0.0\ninfo: {version: 1}\npaths: later\n",
            "GrammarError 3 paths is no table",
        ),
    ] {
        let report = read(file, text);
        assert_eq!(operations(&report), [""; 0], "{text:.60}");
        assert_eq!(gaps(&report), [expected], "{text:.60}");
        assert_eq!(report.has_more, text != versionless, "{text:.60}");
    }
    // The words are those of the parser.
    for text in ["openapi: 3.0.0\npaths: }", deep_flow.as_str()] {
        let report = read("openapi.yaml", text);
        let [gap] = report.gaps.as_slice() else {
            panic!("one gap: {report:?}");
        };
        let line = gap.site.map(|site| site.place.line);
        assert_eq!((gap.reason, line), (GapReason::GrammarError, Some(2)));
    }
}

#[test]
fn a_reference_is_followed_inside_the_document_only() {
    let text = "
openapi: 3.0.0
info: {title: Shop, version: 1}
x-shared: &shared {get: {operationId: taken}}
paths:
  /far: {$ref: './paths.yaml#/far'}
  /near:
    get:
      operationId: near
      responses:
        '200': {$ref: 'https://example.com/shared.yaml#/ok'}
        '404': {$ref: './paths.yaml#/none'}
  /gone: {$ref: '#/components/pathItems/gone'}
  /round: {$ref: '#/paths/~1round'}
  /merged:
    <<: *shared
";
    let report = read("openapi.yaml", text);
    assert_eq!(
        operations(&report),
        ["describes near: GET /near, near, Shop 1"]
    );
    assert_eq!(
        gaps(&report),
        [
            "UnresolvedName 6 ./paths.yaml is not opened, and what it describes is not known",
            "UnresolvedName 11 https://example.com/shared.yaml is not opened, and what it \
             describes is not known",
            "NotStated 16 what a table takes over by a merge is not read",
            "UnresolvedName 13 #/components/pathItems/gone leads to nothing in the document",
            "UnresolvedName 14 a reference that leads back to itself leads to nothing in the \
             document",
        ]
    );
}

#[test]
fn a_document_has_more_only_when_something_unread_may_hold_an_operation() {
    // None of these states a version of its own, which hides nothing.
    let shared = "openapi: 3.0.0\nx-shared: &shared {summary: Taken}\npaths:\n";
    for (paths, has_more) in [
        (
            "  /own: {get: {responses: {'200': {$ref: './far.yaml#/ok'}}}}",
            false,
        ),
        ("  /own: {get: {<<: *shared}}", false),
        ("  /own: {$ref: './far.yaml#/own'}", true),
        ("  /own: {$ref: '#/gone'}", true),
        ("  /own: {<<: *shared}", true),
        ("  <<: *shared", true),
    ] {
        let report = read("openapi.yaml", &format!("{shared}{paths}\n"));
        assert_eq!(report.has_more, has_more, "{paths}");
    }
    // Only an event without a name of its own may have one that is taken over.
    for (message, has_more) in [
        ("{name: Placed, <<: *shared}", false),
        ("{<<: *shared}", true),
    ] {
        let text = format!(
            "asyncapi: 2.0.0\nx-shared: &shared {{name: Taken}}\nchannels:\n  orders:\n    \
             publish: {{message: {{$ref: '#/components/messages/Kept'}}}}\n\
             components: {{messages: {{Kept: {message}}}}}\n"
        );
        let report = read("asyncapi.yaml", &text);
        assert_eq!(report.operations.len(), 1, "{message}");
        assert_eq!(report.has_more, has_more, "{message}");
    }
}

#[test]
fn a_small_text_does_not_grow_by_its_aliases() {
    // Written out, the last of these would have ten to the power of 40 parts.
    let mut text = "openapi: 3.0.0\ninfo: {title: Shop, version: 1}\nx-0: &a0 [end]\n".to_owned();
    for number in 1..=40 {
        let last = number - 1;
        let same = vec![format!("*a{last}"); 10].join(", ");
        text.push_str(&format!("x-{number}: &a{number} [{same}]\n"));
    }
    text.push_str("paths:\n  /one: {get: {operationId: one, x-all: *a40}}\n");
    let report = read("openapi.yaml", &text);
    assert_eq!(
        operations(&report),
        ["describes one: GET /one, one, Shop 1"]
    );
    assert_eq!(gaps(&report), [""; 0]);
}

/// A document of these paths.
fn with_paths(paths: impl Iterator<Item = String>) -> InterfaceReport {
    let paths: Vec<_> = paths.collect();
    let text = format!(
        "{{\"openapi\": \"3.0.0\", \"info\": {{\"version\": \"1\"}}, \"paths\": {{{}}}}}",
        paths.join(",\n")
    );
    read("openapi.json", &text)
}

#[test]
fn what_is_over_a_limit_is_told() {
    let named = |route: &str, name: &str| {
        format!("\"{route}\": {{\"get\": {{\"operationId\": \"{name}\"}}}}")
    };
    let many = |count: usize| with_paths((0..count).map(|one| named(&format!("/{one}"), "one")));
    assert_eq!(
        (many(5000).operations.len(), gaps(&many(5000)).len()),
        (5000, 0)
    );
    let report = many(5002);
    assert_eq!((report.operations.len(), report.has_more), (5000, true));
    assert_eq!(
        gaps(&report),
        ["TooManyFacts 0 2 operations behind the first 5000 are not kept"]
    );

    assert_eq!(
        gaps(&many(5001)),
        ["TooManyFacts 0 1 operation behind the first 5000 is not kept"]
    );

    let long = |bytes: usize| format!("/{}", "a".repeat(bytes - 1));
    let (name, route) = (long(256), long(512));
    let fits = with_paths([named(&route, &name)].into_iter());
    assert_eq!((fits.operations.len(), fits.gaps.len()), (1, 0));
    let too_long = "TooManyFacts 1 the name or the route of an operation is too long to be kept";
    for (route, name) in [(&long(513), &name), (&route, &long(257))] {
        let report = with_paths([named(route, name)].into_iter());
        assert_eq!(operations(&report), [""; 0]);
        assert_eq!(gaps(&report), [too_long]);
    }

    let gone = |one: usize| format!("\"/{one}\": {{\"$ref\": \"#/gone/{one}\"}}");
    let told = gaps(&with_paths((0..25).map(gone)));
    assert_eq!(told.len(), 21);
    assert_eq!(told[20], "TooManyFacts 0 5 more things are not known");
    let told = gaps(&with_paths((0..21).map(gone)));
    assert_eq!(told[20], "TooManyFacts 0 1 more thing is not known");

    let long = format!("openapi: 3.0.0\ninfo: {{version: '{}'}}\n", "1".repeat(257));
    let told = gaps(&read("openapi.yaml", &long));
    assert_eq!(
        told[0],
        "TooManyFacts 2 the version of the document has more than 256 bytes"
    );
}

#[test]
fn a_document_is_read_up_to_16_mib() {
    let text = "{\"openapi\": \"3.0.0\", \"info\": {\"version\": \"1\"}}";
    let room = 16 * 1024 * 1024 - text.len();
    let at_most = format!("{text}{}", " ".repeat(room));
    assert_eq!(gaps(&read("openapi.json", &at_most)), [""; 0]);
    let expected = "FileTooLarge 0 a document of an interface is read up to a size of 16 MiB";
    assert_eq!(
        gaps(&read("openapi.json", &format!("{at_most} "))),
        [expected]
    );
}

const DESCRIBED: &str = "
openapi: 3.0.0
info: {title: Shop, version: 1}
security: [{key: []}]
paths:
  /widgets:
    parameters: [{name: page, in: query}]
    get:
      operationId: list
      responses: {'200': {$ref: '#/components/responses/widgets'}}
    post: {operationId: add}
  /gadgets:
    get: {operationId: gadgets}
  /parts:
    get:
      operationId: parts
      security: [{spare: []}]
      responses:
        '200': {$ref: '#/components/schemas/Part'}
        '400': {$ref: '#/components/schemas/Reason'}
components:
  securitySchemes:
    key: {type: apiKey, in: header, name: X-A}
    spare: {type: apiKey, in: header, name: X-C}
  responses:
    widgets: {content: {json: {schema: {$ref: '#/components/schemas/Widget'}}}}
  schemas:
    Widget: {type: object, properties: {next: {$ref: '#/components/schemas/Widget'}}}
    Part: {type: string}
    Reason: {type: integer}
    Other: {type: string}
";

/// The operations whose descriptions differ between two texts of a document.
fn changed(file: &str, before: &str, after: &str) -> Vec<String> {
    let (before, after) = (read(file, before), read(file, after));
    assert_eq!(before.operations.len(), after.operations.len());
    let both = before.operations.iter().zip(&after.operations);
    let changed = both.filter(|(one, other)| one.fact.content != other.fact.content);
    changed.map(|(one, _)| one.fact.operation.clone()).collect()
}

#[test]
fn an_operation_is_described_otherwise_when_something_changed_that_it_is_built_of() {
    let changes: [(&str, &str, &[&str]); 10] = [
        // What describes an operation is the same wherever it stands and in whatever order.
        (
            "\ninfo: {title: Shop, version: 1}",
            "\n# Moved.\n\ninfo: {title: Shop, version: 2}",
            &[],
        ),
        ("{name: page, in: query}", "{in: query, name: page}", &[]),
        ("{type: object, properties:", "{properties:", &["list"]),
        ("Other: {type: string}", "Other: {type: number}", &[]),
        ("name: page", "name: size", &["list", "add"]),
        (
            "{operationId: add}",
            "{operationId: add, deprecated: true}",
            &["add"],
        ),
        // An operation that says itself who may ask it takes nothing of what is said for all.
        ("[{key: []}]", "[]", &["gadgets", "list", "add"]),
        // What proves who asks is named, and not referred to.
        ("name: X-A", "name: X-B", &["gadgets", "list", "add"]),
        ("name: X-C", "name: X-D", &["parts"]),
        // Two parts that take each other's place are two changes, not none.
        (
            "Part: {type: string}\n    Reason: {type: integer}",
            "Part: {type: integer}\n    Reason: {type: string}",
            &["parts"],
        ),
    ];
    let mut wrong = Vec::new();
    for (from, to, expected) in changes {
        assert!(DESCRIBED.contains(from), "{from}");
        let after = DESCRIBED.replace(from, to);
        let found = changed("openapi.yaml", DESCRIBED, &after);
        if found != expected {
            wrong.push(format!("{to}: {found:?}, not {expected:?}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn an_event_is_described_otherwise_when_something_changed_that_it_is_built_of() {
    let after = EVENTS.replace("payload: {type: object}", "payload: {type: string}");
    assert_eq!(changed("asyncapi.yaml", EVENTS, &after), ["OrderPlaced"]);

    let secured = EVENTS.replace(
        "operationId: onPayment\n",
        "operationId: onPayment\n      security: [{user: []}]\n",
    );
    let secured = format!("{secured}  securitySchemes: {{user: {{type: plain}}}}\n");
    let after = secured.replace("type: plain", "type: scramSha256");
    assert_eq!(changed("asyncapi.yaml", &secured, &after), ["PaymentMade"]);
}
