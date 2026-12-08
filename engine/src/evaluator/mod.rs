// Praxis Execution Engine
// Evaluator Module: Lazy Evaluation, Builtins, and Dynamic Values

pub mod arith;
pub mod builtins;
pub mod eval;
pub mod json;
pub mod regex;
pub mod scope;
pub mod value;

pub use eval::Evaluator;
pub use scope::Scope;
pub use value::Value;

pub fn eval_nix_source(source: &str) -> Result<Value, String> {
    let expr = crate::nix_ast::parse_nix(source)?;
    let evaluator = Evaluator::new();
    let global_scope = evaluator.new_global_scope();
    let val = evaluator.eval(&expr, &global_scope)?;
    evaluator.force_deep(&val)
}

/// Evaluates a Nix file. Relative paths in it (including `import ./x.nix`)
/// resolve against the file's own directory.
pub fn eval_nix_file(path: &std::path::Path) -> Result<Value, String> {
    let evaluator = Evaluator::new();
    let val = evaluator.import_file(&path.to_string_lossy())?;
    evaluator.force_deep(&val)
}
