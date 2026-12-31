//! The routes of the API, the methods each answers and what each takes.

use std::collections::{BTreeMap, BTreeSet};

use syn::visit::{self, Visit};
use syn::{Expr, ExprCall, ExprMethodCall, FnArg, Type, TypePath};

use super::SurfaceError;
use super::keys::{keys_of, last_argument};
use super::source::{Source, name_of, text};

const METHODS: [&str; 5] = ["get", "post", "put", "patch", "delete"];

/// Whether a path is of the API rather than of a page.
fn is_of_the_api(path: &str) -> bool {
    path.starts_with("/v1/") || path == "/health"
}

/// A line for each route of the API: its path and its methods.
///
/// # Errors
/// [`SurfaceError::Unread`] when the path of a route is neither a text nor a constant that is one, or a
/// route answers no method that is known here.
pub fn routes(source: &Source) -> Result<BTreeSet<String>, SurfaceError> {
    let lines = registered(source)?.into_iter().map(|(path, methods)| {
        let methods: Vec<String> = methods.into_keys().map(str::to_uppercase).collect();
        format!("{path} {}", methods.join(" "))
    });
    Ok(lines.collect())
}

/// A line for each key that a route reads from the body of a request, and one with a `?` for each it reads
/// from the query. A body that is no JSON has a line of its own.
///
/// # Errors
/// [`SurfaceError`] when the function that answers a route, or the type it reads a request into, is not
/// found or not read here.
pub fn requests(source: &Source) -> Result<BTreeSet<String>, SurfaceError> {
    let mut lines = BTreeSet::new();
    for (path, methods) in registered(source)? {
        for (method, handler) in methods {
            let route = format!("{} {path}", method.to_uppercase());
            let Some(Handler { module, function }) = handler else {
                return Err(SurfaceError::Unread(format!("the handler of {route}")));
            };
            let missing = || SurfaceError::Missing(format!("function {module}::{function}"));
            let (place, function) = source.function(&module, &function)?.ok_or_else(missing)?;
            let mut taken = Taken::default();
            for input in &function.sig.inputs {
                if let FnArg::Typed(input) = input {
                    taken.visit_type(&input.ty);
                }
            }
            if taken.is_raw {
                lines.insert(format!("{route} (bytes)"));
            }
            for (at, name) in taken.tables {
                let missing = || SurfaceError::Missing(format!("type {name}"));
                let table = source.declared(&name, Some(place))?.ok_or_else(missing)?;
                lines.extend(keys_of(source, &format!("{route} {at}"), table)?);
            }
        }
    }
    Ok(lines)
}

/// What a handler reads a request into.
#[derive(Default)]
struct Taken {
    /// What stands before the keys of a table, and the name of its type.
    tables: Vec<(&'static str, String)>,
    /// Whether it reads the body as it comes.
    is_raw: bool,
}

impl<'ast> Visit<'ast> for Taken {
    fn visit_type_path(&mut self, path: &'ast TypePath) {
        let ty = Type::Path(path.clone());
        let held = || last_argument(&ty).and_then(name_of).unwrap_or_default();
        match name_of(&ty).as_deref() {
            Some("Json") => self.tables.push(("", held())),
            Some("Query") => self.tables.push(("?", held())),
            Some("Bytes" | "Body") => self.is_raw = true,
            _ => {}
        }
        visit::visit_type_path(self, path);
    }
}

type Routes = BTreeMap<String, BTreeMap<&'static str, Option<Handler>>>;

/// The function that answers a method of a route.
#[derive(Clone)]
struct Handler {
    module: String,
    function: String,
}

impl Handler {
    /// The one that `expr` names by its module; `None` when it names none so.
    fn named(expr: &Expr) -> Option<Self> {
        let Expr::Path(path) = expr else {
            return None;
        };
        let mut names = path.path.segments.iter().rev();
        let function = names.next()?.ident.to_string();
        let module = names.next()?.ident.to_string();
        Some(Self { module, function })
    }
}

fn registered(source: &Source) -> Result<Routes, SurfaceError> {
    let mut registered = Registered {
        source,
        routes: BTreeMap::new(),
        unread: None,
    };
    for item in source.items() {
        registered.visit_item(item);
    }
    match registered.unread {
        Some(what) => Err(SurfaceError::Unread(what)),
        None => Ok(registered.routes),
    }
}

struct Registered<'a> {
    source: &'a Source,
    routes: Routes,
    unread: Option<String>,
}

impl Registered<'_> {
    fn path(&self, expr: &Expr) -> Option<String> {
        if let Expr::Path(constant) = expr {
            let name = constant.path.segments.last()?.ident.to_string();
            self.source.text_named(&name)
        } else {
            text(expr)
        }
    }
}

impl<'ast> Visit<'ast> for Registered<'_> {
    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        if call.method == "route" && call.args.len() == 2 {
            let mut answers = Answers::default();
            answers.visit_expr(&call.args[1]);
            match self.path(&call.args[0]) {
                Some(path) if is_of_the_api(&path) && answers.0.is_empty() => {
                    self.unread = Some(format!("the handler of the route {path}"));
                }
                Some(path) if is_of_the_api(&path) => {
                    self.routes.entry(path).or_default().extend(answers.0);
                }
                Some(_) => {}
                None => self.unread = Some("the path of a route".to_owned()),
            }
        }
        visit::visit_expr_method_call(self, call);
    }
}

/// The methods that the handler of a route answers.
#[derive(Default)]
struct Answers(BTreeMap<&'static str, Option<Handler>>);

impl Answers {
    fn add(&mut self, name: &str, handler: Option<&Expr>) {
        if let Some(method) = METHODS.iter().find(|method| **method == name) {
            self.0.insert(method, handler.and_then(Handler::named));
        }
    }
}

impl<'ast> Visit<'ast> for Answers {
    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if let Expr::Path(function) = &*call.func
            && let Some(name) = function.path.segments.last()
        {
            self.add(&name.ident.to_string(), call.args.first());
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        self.add(&call.method.to_string(), call.args.first());
        visit::visit_expr_method_call(self, call);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_route_has_every_method_it_is_registered_with_wherever_that_is() {
        let text = r#"
            const VERSION: &str = "/v1/version";
            fn api() -> Router {
                Router::new()
                    .route(VERSION, get(version))
                    .route("/v1/items", get(list).merge(put(upsert).layer(Limit::max(9))))
                    .route("/items/new", get(page))
            }
            fn files() -> Router {
                Router::new().route("/v1/items", post(delete))
            }
        "#;
        let found: Vec<String> = routes(&Source::of(text)).unwrap().into_iter().collect();
        assert_eq!(found, ["/v1/items GET POST PUT", "/v1/version GET"]);
    }

    #[test]
    fn a_request_has_the_keys_of_the_types_its_handler_reads_it_into() {
        let source = Source::of_files(&[
            (
                "crates/server/src/http.rs",
                r#"fn api() -> Router {
                    Router::new()
                        .route("/v1/slots", get(routes::slots::list).put(routes::slots::take).layer(Limit::max(9)))
                        .route("/v1/slots/{name}", delete(routes::slots::release))
                        .route("/v1/files", post(routes::files::attach))
                }"#,
            ),
            (
                "crates/server/src/routes/slots.rs",
                "fn list(State(state): State<App>, query: Result<Query<ListQuery>, Rejected>) {}
                fn take(id: Path<u64>, body: Result<Option<Json<TakeBody>>, Rejected>) {}
                #[derive(Deserialize)] struct ListQuery { free: Option<bool> }
                #[derive(Deserialize)] struct TakeBody { name: String, holder: Option<Holder> }
                #[derive(Deserialize)] struct Holder { host: String }",
            ),
            (
                "crates/server/src/routes/slots/ending.rs",
                "fn release(query: Result<Query<EndQuery>, Rejected>) {}
                #[derive(Deserialize)] struct EndQuery { exit: Option<i32> }",
            ),
            (
                "crates/server/src/routes/files.rs",
                "fn attach(body: Body) {} #[derive(Deserialize)] struct ListQuery { never: u8 }",
            ),
        ]);
        let found: Vec<String> = requests(&source).unwrap().into_iter().collect();
        assert_eq!(
            found,
            [
                "DELETE /v1/slots/{name} ?exit",
                "GET /v1/slots ?free",
                "POST /v1/files (bytes)",
                "PUT /v1/slots holder",
                "PUT /v1/slots holder.host (required)",
                "PUT /v1/slots name (required)",
            ]
        );
    }

    #[test]
    fn a_route_whose_path_is_not_plain_is_refused_rather_than_left_out() {
        let text = "fn api() -> Router { Router::new().route(&path_of(1), get(one)) }";
        let refused = routes(&Source::of(text));
        assert!(matches!(refused, Err(SurfaceError::Unread(_))));
    }
}
