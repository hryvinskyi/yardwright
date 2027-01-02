use super::programs::is_program;

#[test]
fn only_the_ending_of_a_programming_language_makes_a_file_a_program() {
    // A component holds code beside its page.
    for name in ["mail.go", "mail.CPP", "id_map.rs", "Credentials.vue"] {
        assert!(is_program(name), "{name}");
    }
    let others = [
        // Templates and pages, whatever they are a template of.
        "secrets.yml.erb",
        "mail.ejs",
        "mail.haml",
        "mail.hbs",
        "mail.heex",
        "mail.liquid",
        "mail.mustache",
        "mail.pug",
        "mail.slim",
        "mail.twig",
        "mail.asp",
        "mail.aspx",
        "mail.cshtml",
        "mail.jsp",
        "mail.razor",
        "mail.htm",
        "credentials.html",
        // Styles.
        "mail.css",
        "mail.less",
        "mail.sass",
        "mail.scss",
        "mail.styl",
        // Schemas.
        "mail.gql",
        "mail.graphql",
        "mail.graphqls",
        "mail.prisma",
        "mail.proto",
        "mail.thrift",
        // Settings, and a name that is no ending.
        "mail.yaml",
        "go",
    ];
    let taken: Vec<&str> = others.into_iter().filter(|name| is_program(name)).collect();
    assert_eq!(taken, [""; 0]);
}
