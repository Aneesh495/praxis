// Praxis Execution Engine
// Validator: Static AST Linter and Dead Code Detector

use std::collections::HashSet;
use crate::nix_ast::ast::*;

#[derive(Debug)]
pub struct LintWarning {
    pub rule: &'static str,
    pub message: String,
}

pub struct Linter;

impl Linter {
    pub fn new() -> Self {
        Self
    }

    pub fn lint(&self, expr: &Expr) -> Vec<LintWarning> {
        let mut warnings = Vec::new();
        self.traverse(expr, &mut warnings);
        warnings
    }

    fn traverse(&self, expr: &Expr, warnings: &mut Vec<LintWarning>) {
        match expr {
            Expr::LetIn { bindings, body } => {
                // Bindings in declaration order, first occurrence only, so the
                // warning order is stable from run to run.
                let mut bound_names: Vec<String> = Vec::new();
                for entry in bindings {
                    if let Some(AttrName::Static(first_key)) = entry.path.first() {
                        if !bound_names.contains(first_key) {
                            bound_names.push(first_key.clone());
                        }
                    }
                    self.traverse(&entry.value, warnings);
                }

                // let is recursive: a binding counts as used when the body or
                // any other binding of the same let refers to it.
                let mut used_in_body = HashSet::new();
                self.collect_identifiers(body, &mut used_in_body);

                for name in bound_names {
                    let used_by_sibling = bindings.iter().any(|other| {
                        let is_self = matches!(
                            other.path.first(),
                            Some(AttrName::Static(k)) if *k == name
                        );
                        if is_self {
                            return false;
                        }
                        let mut idents = HashSet::new();
                        self.collect_identifiers(&other.value, &mut idents);
                        idents.contains(&name)
                    });
                    if !used_in_body.contains(&name) && !used_by_sibling {
                        warnings.push(LintWarning {
                            rule: "unused-let-binding",
                            message: format!("Variable '{}' declared in let-block is never referenced in body", name),
                        });
                    }
                }

                self.traverse(body, warnings);
            }

            Expr::IfThenElse {
                cond,
                then_branch,
                else_branch,
            } => {
                if let Expr::Lit(Literal::Bool(b)) = **cond {
                    warnings.push(LintWarning {
                        rule: "constant-if-condition",
                        message: format!("Conditional expression is statically constant ({})", b),
                    });
                }
                self.traverse(cond, warnings);
                self.traverse(then_branch, warnings);
                self.traverse(else_branch, warnings);
            }

            Expr::List(items) => {
                for item in items {
                    self.traverse(item, warnings);
                }
            }

            Expr::AttrSet { entries, .. } => {
                for entry in entries {
                    self.traverse(&entry.value, warnings);
                }
            }

            Expr::Lambda { body, .. } => {
                self.traverse(body, warnings);
            }

            Expr::Apply { func, arg } => {
                self.traverse(func, warnings);
                self.traverse(arg, warnings);
            }

            Expr::BinOp { left, right, .. } => {
                self.traverse(left, warnings);
                self.traverse(right, warnings);
            }

            Expr::Unary { expr, .. } => {
                self.traverse(expr, warnings);
            }

            Expr::Select { expr, default, .. } => {
                self.traverse(expr, warnings);
                if let Some(d) = default {
                    self.traverse(d, warnings);
                }
            }

            Expr::With { env, body } => {
                self.traverse(env, warnings);
                self.traverse(body, warnings);
            }

            Expr::Assert { cond, body } => {
                self.traverse(cond, warnings);
                self.traverse(body, warnings);
            }

            Expr::HasAttr { expr, .. } => {
                self.traverse(expr, warnings);
            }

            Expr::Lit(_) | Expr::Ident(_) => {}
        }
    }

    fn collect_identifiers(&self, expr: &Expr, idents: &mut HashSet<String>) {
        match expr {
            Expr::Ident(name) => {
                idents.insert(name.clone());
            }
            Expr::Apply { func, arg } => {
                self.collect_identifiers(func, idents);
                self.collect_identifiers(arg, idents);
            }
            Expr::BinOp { left, right, .. } => {
                self.collect_identifiers(left, idents);
                self.collect_identifiers(right, idents);
            }
            Expr::List(items) => {
                for i in items {
                    self.collect_identifiers(i, idents);
                }
            }
            Expr::AttrSet { entries, .. } => {
                for e in entries {
                    self.collect_attr_path(&e.path, idents);
                    self.collect_identifiers(&e.value, idents);
                }
            }
            Expr::LetIn { bindings, body } => {
                for b in bindings {
                    self.collect_attr_path(&b.path, idents);
                    self.collect_identifiers(&b.value, idents);
                }
                self.collect_identifiers(body, idents);
            }
            Expr::IfThenElse {
                cond,
                then_branch,
                else_branch,
            } => {
                self.collect_identifiers(cond, idents);
                self.collect_identifiers(then_branch, idents);
                self.collect_identifiers(else_branch, idents);
            }
            Expr::Select { expr, attr_path, default } => {
                self.collect_identifiers(expr, idents);
                self.collect_attr_path(attr_path, idents);
                if let Some(d) = default {
                    self.collect_identifiers(d, idents);
                }
            }
            Expr::HasAttr { expr, path } => {
                self.collect_identifiers(expr, idents);
                self.collect_attr_path(path, idents);
            }
            Expr::Lambda { pattern, body } => {
                if let Pattern::Formals { args, .. } = pattern {
                    for (_, default) in args {
                        if let Some(d) = default {
                            self.collect_identifiers(d, idents);
                        }
                    }
                }
                self.collect_identifiers(body, idents);
            }
            Expr::Unary { expr, .. } => {
                self.collect_identifiers(expr, idents);
            }
            Expr::With { env, body } | Expr::Assert { cond: env, body } => {
                self.collect_identifiers(env, idents);
                self.collect_identifiers(body, idents);
            }
            Expr::Lit(_) => {}
        }
    }

    fn collect_attr_path(&self, path: &[AttrName], idents: &mut HashSet<String>) {
        for name in path {
            if let AttrName::Dynamic(e) = name {
                self.collect_identifiers(e, idents);
            }
        }
    }
}
