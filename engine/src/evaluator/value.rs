// Praxis Execution Engine
// Evaluator: Dynamic Nix Value Representation and Lazy Thunks

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use super::scope::Scope;
use crate::nix_ast::ast::{Expr, Pattern};

#[derive(Clone)]
pub enum ThunkState {
    Unevaluated(Box<Expr>, Scope),
    Evaluating,
    Evaluated(Value),
}

#[derive(Clone)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Value>),
    Attrs(BTreeMap<String, Value>),
    Lambda {
        pattern: Pattern,
        body: Box<Expr>,
        captured_scope: Scope,
    },
    Thunk(Rc<RefCell<ThunkState>>),
    Builtin {
        name: String,
        arity: usize,
        args: Vec<Value>,
    },
}

/// Formats a float the way Nix prints it: C++ ostream defaults, i.e. printf
/// "%g" with 6 significant digits (9.8, 1, 0.3, 1.23457e+08, 1.5e-07).
pub fn format_float_g(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return if x.is_nan() { "nan".to_string() } else if x.is_infinite() {
            if x > 0.0 { "inf".to_string() } else { "-inf".to_string() }
        } else if x.is_sign_negative() { "-0".to_string() } else { "0".to_string() };
    }
    let sci = format!("{:.5e}", x);
    let (mantissa, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let strip = |s: &str| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s.to_string()
        }
    };
    if !(-4..6).contains(&exp) {
        format!("{}e{}{:02}", strip(mantissa), if exp < 0 { '-' } else { '+' }, exp.abs())
    } else {
        strip(&format!("{:.*}", (5 - exp) as usize, x))
    }
}

/// Nix string literal for `s`, escaped the way `nix-instantiate --eval`
/// prints it: `"`, `\`, newline, carriage return and tab are escaped, and so
/// is `${` so the output never reads as an interpolation.
pub fn quote_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '$' if chars.peek() == Some(&'{') => out.push_str("\\$"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Attribute name as Nix prints it: bare when it is a valid identifier,
/// quoted otherwise (including the keywords that cannot be used bare).
fn attr_name_repr(name: &str) -> String {
    const KEYWORDS: &[&str] = &["assert", "else", "if", "in", "inherit", "let", "rec", "then", "with"];
    let mut chars = name.chars();
    let valid = match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {
            chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '\'' | '-'))
        }
        _ => false,
    };
    if valid && !KEYWORDS.contains(&name) {
        name.to_string()
    } else {
        quote_string(name)
    }
}

impl Value {
    pub fn thunk(expr: Expr, scope: Scope) -> Self {
        Value::Thunk(Rc::new(RefCell::new(ThunkState::Unevaluated(
            Box::new(expr),
            scope,
        ))))
    }

    pub fn type_of(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Str(_) => "string",
            Value::List(_) => "list",
            Value::Attrs(_) => "set",
            Value::Lambda { .. } | Value::Builtin { .. } => "lambda",
            Value::Thunk(_) => "thunk",
        }
    }

    pub fn to_string_repr(&self) -> String {
        match self {
            Value::Null => "null".to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Int(n) => n.to_string(),
            Value::Float(f) => format_float_g(*f),
            Value::Str(s) => quote_string(s),
            Value::List(items) => {
                let mut out = String::from("[ ");
                for item in items {
                    out.push_str(&item.to_string_repr());
                    out.push(' ');
                }
                out.push(']');
                out
            }
            Value::Attrs(attrs) => {
                let mut out = String::from("{ ");
                for (k, v) in attrs {
                    out.push_str(&attr_name_repr(k));
                    out.push_str(" = ");
                    out.push_str(&v.to_string_repr());
                    out.push_str("; ");
                }
                out.push('}');
                out
            }
            Value::Lambda { .. } => "<LAMBDA>".to_string(),
            Value::Builtin { name, .. } => format!("<BUILTIN:{}>", name),
            Value::Thunk(_) => "<THUNK>".to_string(),
        }
    }
}
