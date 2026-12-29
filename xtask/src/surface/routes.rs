//! The routes of the API and the methods each answers.

use std::collections::{BTreeMap, BTreeSet};

use syn::visit::{self, Visit};
use syn::{Expr, ExprCall, ExprMethodCall};

use super::SurfaceError;
use super::source::{Source, text};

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
    let mut registered = Registered {
        source,
        routes: BTreeMap::new(),
        unread: None,
    };
    for item in source.items() {
        registered.visit_item(item);
    }
    if let Some(what) = registered.unread {
        return Err(SurfaceError::Unread(what));
    }
    let lines = registered.routes.into_iter().map(|(path, methods)| {
        let methods: Vec<String> = methods.into_iter().map(str::to_uppercase).collect();
        format!("{path} {}", methods.join(" "))
    });
    Ok(lines.collect())
}

struct Registered<'a> {
    source: &'a Source,
    routes: BTreeMap<String, BTreeSet<&'static str>>,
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
struct Answers(BTreeSet<&'static str>);

impl Answers {
    fn add(&mut self, name: &str) {
        self.0
            .extend(METHODS.iter().find(|method| **method == name));
    }
}

impl<'ast> Visit<'ast> for Answers {
    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if let Expr::Path(function) = &*call.func
            && let Some(name) = function.path.segments.last()
        {
            self.add(&name.ident.to_string());
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        self.add(&call.method.to_string());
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
    fn a_route_whose_path_is_not_plain_is_refused_rather_than_left_out() {
        let text = "fn api() -> Router { Router::new().route(&path_of(1), get(one)) }";
        let refused = routes(&Source::of(text));
        assert!(matches!(refused, Err(SurfaceError::Unread(_))));
    }
}
