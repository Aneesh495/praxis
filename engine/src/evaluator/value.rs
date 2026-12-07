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
            Value::Str(s) => format!("\"{}\"", s),
            Value::List(items) => {
                let inner: Vec<String> = items.iter().map(|i| i.to_string_repr()).collect();
                format!("[ {} ]", inner.join(" "))
            }
            Value::Attrs(attrs) => {
                let mut entries = Vec::new();
                for (k, v) in attrs {
                    entries.push(format!("{} = {};", k, v.to_string_repr()));
                }
                format!("{{ {} }}", entries.join(" "))
            }
            Value::Lambda { .. } => "<LAMBDA>".to_string(),
            Value::Builtin { name, .. } => format!("<BUILTIN:{}>", name),
            Value::Thunk(_) => "<THUNK>".to_string(),
        }
    }
}
