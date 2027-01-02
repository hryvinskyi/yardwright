use super::names::RelativePath;
use super::selection::{Exclusion, exclusion, is_without_code};

fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

#[test]
fn a_file_is_left_out_for_the_first_rule_that_its_path_breaks() {
    const SECRET: Option<Exclusion> = Some(Exclusion::Secret);
    const DIRECTORY: Option<Exclusion> = Some(Exclusion::Directory);
    const NAME: Option<Exclusion> = Some(Exclusion::Name);
    let cases = [
        ("src/lib.rs", true, None),
        ("notes.zig", false, None),
        // Each directory that holds what was not written here, wherever it stands.
        ("vendor/a.rs", true, DIRECTORY),
        ("web/node_modules/a.js", true, DIRECTORY),
        ("target/a.rs", true, DIRECTORY),
        ("dist/a.js", true, DIRECTORY),
        ("build/a.rs", true, DIRECTORY),
        ("out/a.js", true, DIRECTORY),
        ("coverage/a.js", true, DIRECTORY),
        ("src/__pycache__/a.py", true, DIRECTORY),
        ("var/a.php", true, DIRECTORY),
        (".github/a.js", true, DIRECTORY),
        ("src/.hidden.rs", true, DIRECTORY),
        ("src/build.rs", true, None),
        // Each name that a secret has, in upper case too.
        (".env", false, SECRET),
        ("deploy/.env.production", false, SECRET),
        (".env.local.php", true, SECRET),
        ("server.pem", false, SECRET),
        ("SERVER.KEY", false, SECRET),
        ("id_ed25519", false, SECRET),
        ("mail.p12", false, SECRET),
        ("auth.json", false, SECRET),
        ("credentials", false, SECRET),
        ("credentials.yml", false, SECRET),
        ("deploy/production.env", false, SECRET),
        ("secrets.yml", false, SECRET),
        ("terraform.tfvars", false, SECRET),
        ("terraform.tfstate", false, SECRET),
        ("terraform.tfstate.backup", false, SECRET),
        ("mail.p8", false, SECRET),
        ("mail.pfx", false, SECRET),
        ("mail.jks", false, SECRET),
        ("mail.keystore", false, SECRET),
        ("mail.kdbx", false, SECRET),
        ("mail.ppk", false, SECRET),
        // A copy of such a file, or one that is filled in, holds what the file holds.
        ("config/secrets.yml.erb", false, SECRET),
        ("credentials.yml.j2", false, SECRET),
        ("id_rsa.pub.bak", false, SECRET),
        ("server.pem.bak", false, SECRET),
        ("auth.json.bak", false, SECRET),
        // It is no page either because it is filled in by the means of one.
        ("deploy/production.env.hbs", false, SECRET),
        ("secrets.yml.mustache", false, SECRET),
        ("secrets.yml.example.hbs", false, SECRET),
        ("secrets.hcl.hbs", false, SECRET),
        // Of a copy it counts what it is a copy of, also when it is a copy of a template.
        ("java/SecretStore.java.tmpl.bak", false, None),
        // A page, a template of pages, a style and a schema are named after what they show or describe.
        ("credentials.html", false, None),
        ("templates/id_card.html.twig", false, None),
        ("web/secret-box.scss", false, None),
        ("api/credentials.proto", false, None),
        ("secrets.graphql", false, None),
        // Source code has these names too.
        ("src/pages/auth.json.ts", true, None),
        ("src/secrets.rs", true, None),
        ("src/id_map.rs", true, None),
        ("src/credentials.php", true, None),
        ("tools/secrets.py", true, None),
        ("web/api.key.ts", true, None),
        // Code in a language that nothing reads is no less code.
        ("java/SecretStore.java", false, None),
        ("web/SecretBox.vue", false, None),
        ("environment.rs", true, None),
        // A place in a file is written with these.
        ("src/a:b.rs", true, NAME),
        ("src\\a.rs", true, NAME),
    ];
    let mut wrong = Vec::new();
    for (text, is_source, expected) in cases {
        let found = exclusion(&path(text), is_source);
        if found != expected {
            wrong.push((text, found));
        }
    }
    assert_eq!(wrong, []);
}

#[test]
fn what_may_hold_code_is_never_taken_for_a_document() {
    for (text, expected) in [
        ("docs/guide.MD", true),
        ("LICENSE", true),
        ("LICENSE-MIT", true),
        ("web/logo.svg", true),
        ("notes.zig", false),
        ("config/services.yaml", false),
        ("Makefile", false),
        ("readme.zig", false),
    ] {
        assert_eq!(is_without_code(&path(text)), expected, "{text}");
    }
}
