//! The codes that the API's refusals carry, which a client acts on.

use std::collections::BTreeSet;

use syn::visit::{self, Visit};
use syn::{Arm, Block, Expr, ExprCall, FnArg, ItemImpl, Pat, Stmt, Type, TypePath};

use super::SurfaceError;
use super::source::{Kind, Source, is_for, name_of, text};

/// The method that answers the code of a refusal.
const CODE: &str = "code";
/// The type of an answer that refuses.
const ANSWER: &str = "ApiError";

/// The codes of the refusals `named`, and of those they hold and leave the code to.
///
/// # Errors
/// [`SurfaceError`] when a refusal is not there or answers its code in a way that is not read here.
pub fn codes(source: &Source, named: &[&str]) -> Result<BTreeSet<String>, SurfaceError> {
    let mut found = BTreeSet::new();
    let mut read = BTreeSet::new();
    let mut unread: Vec<String> = named.iter().map(|name| (*name).to_owned()).collect();
    while let Some(name) = unread.pop() {
        if !read.insert(name.clone()) {
            continue;
        }
        let missing = || SurfaceError::Missing(format!("method {name}::{CODE}"));
        let body = source.method(&name, CODE)?.ok_or_else(missing)?;
        let mut refusal = Refusal {
            source,
            name,
            codes: &mut found,
            left_to: &mut unread,
        };
        refusal.block(body, None)?;
    }
    Ok(found)
}

/// A refusal whose code is being read.
struct Refusal<'a> {
    source: &'a Source,
    name: String,
    /// The codes read so far.
    codes: &'a mut BTreeSet<String>,
    /// The refusals that the code is left to.
    left_to: &'a mut Vec<String>,
}

impl Refusal<'_> {
    fn block(&mut self, block: &Block, arm: Option<&Pat>) -> Result<(), SurfaceError> {
        match block.stmts.as_slice() {
            [Stmt::Expr(answer, None)] => self.answer(answer, arm),
            _ => Err(self.unread()),
        }
    }

    /// Reads the codes that `answer` may be, in the arm of the pattern `arm`.
    fn answer(&mut self, answer: &Expr, arm: Option<&Pat>) -> Result<(), SurfaceError> {
        if let Some(code) = text(answer) {
            self.codes.insert(code);
            return Ok(());
        }
        if let Expr::Match(cases) = answer {
            return cases
                .arms
                .iter()
                .try_for_each(|Arm { pat, body, .. }| self.answer(body, arm.or(Some(pat))));
        }
        if let Expr::Block(block) = answer {
            return self.block(&block.block, arm);
        }
        if let (Expr::MethodCall(call), Some(arm)) = (answer, arm)
            && call.method == CODE
        {
            return self.held_in(arm);
        }
        if let Expr::Call(call) = answer {
            return self.function(call);
        }
        Err(self.unread())
    }

    /// Reads the codes that a function beside the refusal answers for something the refusal holds.
    fn function(&mut self, call: &ExprCall) -> Result<(), SurfaceError> {
        let Expr::Path(called) = &*call.func else {
            return Err(self.unread());
        };
        let refusal = self.source.declared(&self.name, None)?;
        let function = refusal.and_then(|refusal| {
            let name = called.path.get_ident()?.to_string();
            self.source.function_beside(refusal.place, &name)
        });
        let function = function.ok_or_else(|| self.unread())?;
        let of = function.sig.inputs.first().and_then(|input| {
            let FnArg::Typed(input) = input else {
                return None;
            };
            let Type::Reference(borrowed) = &*input.ty else {
                return name_of(&input.ty);
            };
            name_of(&borrowed.elem)
        });
        let mut held = Refusal {
            source: self.source,
            name: of.ok_or_else(|| self.unread())?,
            codes: self.codes,
            left_to: self.left_to,
        };
        held.block(&function.block, None)
    }

    /// Leaves the code to what the variants of `arm` hold.
    fn held_in(&mut self, arm: &Pat) -> Result<(), SurfaceError> {
        let mut variants = Vec::new();
        if let Pat::Or(cases) = arm {
            variants.extend(cases.cases.iter().filter_map(variant));
        } else {
            variants.extend(variant(arm));
        }
        let mut held = Names::default();
        if let Some(of) = self.source.declared(&self.name, None)?
            && let Kind::Enum(of) = of.kind
        {
            for declared in &of.variants {
                if variants.iter().any(|name| declared.ident == name) {
                    held.visit_fields(&declared.fields);
                }
            }
        }
        let known = self.left_to.len();
        for name in held.0 {
            if self.source.method(&name, CODE)?.is_some() {
                self.left_to.push(name);
            }
        }
        if self.left_to.len() == known {
            return Err(self.unread());
        }
        Ok(())
    }

    fn unread(&self) -> SurfaceError {
        SurfaceError::Unread(format!("{}::{CODE}", self.name))
    }
}

/// The name of the variant that a pattern is for.
fn variant(pat: &Pat) -> Option<String> {
    let path = if let Pat::TupleStruct(tuple) = pat {
        &tuple.path
    } else if let Pat::Struct(fields) = pat {
        &fields.path
    } else {
        return None;
    };
    Some(path.segments.last()?.ident.to_string())
}

/// The names of the types that a declaration is written with.
#[derive(Default)]
struct Names(Vec<String>);

impl<'ast> Visit<'ast> for Names {
    fn visit_type_path(&mut self, path: &'ast TypePath) {
        self.0.extend(name_of(&Type::Path(path.clone())));
        visit::visit_type_path(self, path);
    }
}

/// The codes that the server's own refusals are made with. A code that comes from the refusal of a use
/// case is not among them.
///
/// # Errors
/// [`SurfaceError::Unread`] when one is made with a code that is neither a text nor another refusal's.
pub fn codes_of_answers(source: &Source) -> Result<BTreeSet<String>, SurfaceError> {
    let mut made = Made::default();
    for item in source.items() {
        made.visit_item(item);
    }
    made.unread
        .map_or(Ok(made.codes), |what| Err(SurfaceError::Unread(what)))
}

#[derive(Default)]
struct Made {
    codes: BTreeSet<String>,
    within_the_answer: bool,
    unread: Option<String>,
}

impl<'ast> Visit<'ast> for Made {
    fn visit_item_impl(&mut self, block: &'ast ItemImpl) {
        self.within_the_answer = is_for(block, ANSWER);
        visit::visit_item_impl(self, block);
        self.within_the_answer = false;
    }

    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if let Expr::Path(function) = &*call.func {
            let names: Vec<String> = function
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect();
            let is_answer = match names.as_slice() {
                [.., of, new] if new == "new" => {
                    of == ANSWER || (self.within_the_answer && of == "Self")
                }
                _ => false,
            };
            if is_answer {
                self.code(call.args.get(1));
            }
        }
        visit::visit_expr_call(self, call);
    }
}

impl Made {
    fn code(&mut self, code: Option<&Expr>) {
        if let Some(code) = code.and_then(text) {
            self.codes.insert(code);
        } else if !matches!(code, Some(Expr::MethodCall(call)) if call.method == CODE) {
            self.unread = Some(format!("the code of an {ANSWER}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_has_its_own_codes_and_those_of_what_it_leaves_the_code_to() {
        let text = r#"
            enum Refused { Gone, Label(#[from] Box<LabelRefused>), Held(HeldBy), Store(StoreError), After { refusal: Box<Refused>, at: Time }, Sent(SendError) }
            impl Refused {
                fn code(&self) -> &'static str {
                    match self {
                        Self::Gone => "gone",
                        Self::Label(refused) => refused.code(),
                        Self::Held(by) => match by { HeldBy::Me => "own", HeldBy::Other => { "held" } },
                        Self::Store(_) => "internal",
                        Self::After { refusal, .. } => refusal.code(),
                        Self::Sent(error) => of_sending(error),
                    }
                }
            }
            fn of_sending(error: &SendError) -> &'static str {
                match error { SendError::Late | SendError::Lost => "not_sent" }
            }
            impl LabelRefused { fn code(&self) -> &'static str { match self { Self::Full => "full" } } }
            impl StoreError { fn code(&self) -> &'static str { "never_told" } }
        "#;
        let found: Vec<String> = codes(&Source::of(text), &["Refused"])
            .unwrap()
            .into_iter()
            .collect();
        assert_eq!(
            found,
            ["full", "gone", "held", "internal", "not_sent", "own"]
        );
    }

    #[test]
    fn the_servers_own_refusals_have_the_codes_they_are_made_with() {
        let text = r#"
            impl ApiError {
                fn of(error: Refused) -> Self { Self::new(CONFLICT, error.code(), "") }
                fn timeout() -> Self { Self::new(BUSY, "timeout", "") }
            }
            impl Other { fn new() -> Self { Self::new(1, "no_code") } }
            fn find() -> ApiError { error::ApiError::new(GONE, "not_found", "") }
        "#;
        let found = codes_of_answers(&Source::of(text)).unwrap();
        assert_eq!(
            found.into_iter().collect::<Vec<_>>(),
            ["not_found", "timeout"]
        );
    }

    #[test]
    fn a_code_that_is_not_plain_is_refused_rather_than_left_out() {
        let of_a_use_case = "impl Refused { fn code(&self) -> &'static str { self.name.trim() } }";
        let refused = codes(&Source::of(of_a_use_case), &["Refused"]);
        assert!(matches!(refused, Err(SurfaceError::Unread(_))));

        let of_the_server = "fn find() -> ApiError { ApiError::new(GONE, code_of(1), \"\") }";
        let refused = codes_of_answers(&Source::of(of_the_server));
        assert!(matches!(refused, Err(SurfaceError::Unread(_))));
    }
}
