// Praxis Execution Engine
// Evaluator: Lazy Nix Evaluator with Call-By-Need Semantics and Cycle Detection

use std::collections::BTreeMap;
use super::builtins::{self, call_builtin, make_builtins_set};
use super::scope::Scope;
use super::value::{ThunkState, Value};
use crate::nix_ast::ast::*;

pub struct Evaluator;

impl Evaluator {
    pub fn new() -> Self {
        Self
    }

    pub fn new_global_scope(&self) -> Scope {
        let scope = Scope::new();
        let builtins_map = make_builtins_set();
        // Like Nix, a few builtins (toString, import, map, throw, ...) are
        // also reachable without the builtins. prefix.
        for name in builtins::GLOBAL_BUILTINS.iter().copied() {
            if let Some(b) = builtins_map.get(name) {
                scope.insert(name.to_string(), b.clone());
            }
        }
        scope.insert("builtins".to_string(), Value::Attrs(builtins_map));
        scope
    }

    /// `import path`: parses the file (a directory means its default.nix)
    /// and evaluates it in a fresh top-level scope, as Nix does. Relative
    /// paths inside it resolve against its own directory; a relative `path`
    /// here (from an inline expression) resolves against the working
    /// directory.
    pub fn import_file(&self, path: &str) -> Result<Value, String> {
        let mut file = std::path::PathBuf::from(path);
        if file.is_relative() {
            let cwd = std::env::current_dir().map_err(|e| format!("import: {}", e))?;
            file = cwd.join(file);
        }
        if file.is_dir() {
            file.push("default.nix");
        }
        let source = std::fs::read_to_string(&file)
            .map_err(|e| format!("import: cannot read '{}': {}", file.display(), e))?;
        let dir = file.parent().unwrap_or(std::path::Path::new("/"));
        let expr = crate::nix_ast::parse_nix_in_dir(&source, dir)
            .map_err(|e| format!("{}: {}", file.display(), e))?;
        self.eval(&expr, &self.new_global_scope())
    }

    pub fn force(&self, val: &Value) -> Result<Value, String> {
        match val {
            Value::Thunk(rc_thunk) => {
                let state = { rc_thunk.borrow().clone() };
                match state {
                    ThunkState::Evaluated(v) => Ok(v),
                    ThunkState::Evaluating => {
                        Err("Infinite recursion / cycle detected during lazy evaluation".to_string())
                    }
                    ThunkState::Unevaluated(expr, scope) => {
                        *rc_thunk.borrow_mut() = ThunkState::Evaluating;
                        let result = self.eval(&expr, &scope).and_then(|v| self.force(&v));
                        match result {
                            Ok(forced) => {
                                *rc_thunk.borrow_mut() = ThunkState::Evaluated(forced.clone());
                                Ok(forced)
                            }
                            Err(e) => {
                                // Leave the thunk re-evaluable so a second
                                // force reports the same error (tryEval can
                                // catch it) instead of a bogus cycle.
                                *rc_thunk.borrow_mut() = ThunkState::Unevaluated(expr, scope);
                                Err(e)
                            }
                        }
                    }
                }
            }
            other => Ok(other.clone()),
        }
    }

    pub fn force_deep(&self, val: &Value) -> Result<Value, String> {
        let forced = self.force(val)?;
        match forced {
            Value::List(items) => {
                let mut deep_items = Vec::new();
                for item in items {
                    deep_items.push(self.force_deep(&item)?);
                }
                Ok(Value::List(deep_items))
            }
            Value::Attrs(attrs) => {
                let mut deep_attrs = BTreeMap::new();
                for (k, v) in attrs {
                    deep_attrs.insert(k, self.force_deep(&v)?);
                }
                Ok(Value::Attrs(deep_attrs))
            }
            other => Ok(other),
        }
    }

    /// Applies a function value (lambda or builtin) to an argument value.
    /// The argument may be an unevaluated thunk; lambdas keep it lazy.
    pub fn apply_value(&self, func: Value, arg_thunk: Value) -> Result<Value, String> {
        let func_val = self.force(&func)?;
        match func_val {
            Value::Lambda {
                pattern,
                body,
                captured_scope,
            } => {
                let call_scope = captured_scope.child();

                match pattern {
                    Pattern::Simple(name) => {
                        call_scope.insert(name, arg_thunk);
                    }
                    Pattern::Formals {
                        args,
                        ellipsis,
                        binding,
                    } => {
                        if let Some(bind_name) = binding {
                            call_scope.insert(bind_name, arg_thunk.clone());
                        }
                        let forced_arg = self.force(&arg_thunk)?;
                        if let Value::Attrs(arg_attrs) = forced_arg {
                            if !ellipsis {
                                if let Some(extra) = arg_attrs
                                    .keys()
                                    .find(|k| !args.iter().any(|(name, _)| name == *k))
                                {
                                    return Err(format!(
                                        "Function called with unexpected argument '{}'",
                                        extra
                                    ));
                                }
                            }
                            for (formal_name, default_expr) in args {
                                if let Some(val) = arg_attrs.get(&formal_name) {
                                    call_scope.insert(formal_name, val.clone());
                                } else if let Some(def) = default_expr {
                                    // Defaults are evaluated in the function's
                                    // own scope, so they can refer to other
                                    // formals and to the `@` binding.
                                    let def_thunk =
                                        Value::thunk(def, call_scope.clone());
                                    call_scope.insert(formal_name, def_thunk);
                                } else {
                                    return Err(format!(
                                        "Missing mandatory argument '{}' in function call",
                                        formal_name
                                    ));
                                }
                            }
                        } else {
                            return Err("Function expects attribute set argument".to_string());
                        }
                    }
                }

                self.eval(&body, &call_scope)
            }
            // tryEval needs its argument unforced: forcing it is the
            // operation that may fail.
            Value::Builtin { name, .. } if name == "tryEval" => {
                let mut result = BTreeMap::new();
                match self.force(&arg_thunk) {
                    Ok(v) => {
                        result.insert("success".to_string(), Value::Bool(true));
                        result.insert("value".to_string(), v);
                    }
                    Err(e) if builtins::is_catchable_error(&e) => {
                        result.insert("success".to_string(), Value::Bool(false));
                        result.insert("value".to_string(), Value::Bool(false));
                    }
                    Err(e) => return Err(e),
                }
                Ok(Value::Attrs(result))
            }
            Value::Builtin { name, .. } if name == "import" => match self.force(&arg_thunk)? {
                Value::Str(path) => self.import_file(&path),
                other => Err(format!("import: expected a path but found {}", other.type_of())),
            },
            Value::Builtin { name, arity, mut args } => {
                let forced_arg = self.force(&arg_thunk)?;
                args.push(forced_arg);
                if args.len() >= arity {
                    call_builtin(
                        &name,
                        &args,
                        &|v: &Value| self.force(v),
                        &|f: &Value, x: Value| self.apply_value(f.clone(), x),
                    )
                } else {
                    Ok(Value::Builtin { name, arity, args })
                }
            }
            other => Err(format!("Attempt to call non-function: {}", other.type_of())),
        }
    }

    pub fn eval(&self, expr: &Expr, scope: &Scope) -> Result<Value, String> {
        match expr {
            Expr::Lit(lit) => Ok(match lit {
                Literal::Int(n) => Value::Int(*n),
                Literal::Float(f) => Value::Float(*f),
                Literal::Str(s) => Value::Str(s.clone()),
                Literal::Bool(b) => Value::Bool(*b),
                Literal::Null => Value::Null,
            }),

            Expr::Ident(name) => {
                if let Some(val) = scope.lookup(name) {
                    self.force(&val)
                } else {
                    Err(format!("Undefined variable: '{}'", name))
                }
            }

            Expr::List(items) => {
                let mut list = Vec::new();
                for item in items {
                    list.push(Value::thunk(item.clone(), scope.clone()));
                }
                Ok(Value::List(list))
            }

            Expr::AttrSet { is_rec, entries } => {
                let eval_scope = if *is_rec { scope.child() } else { scope.clone() };
                let mut map = BTreeMap::new();

                // As in Nix, static keys are bound first and dynamic keys
                // after them: in a rec set `${a}` can refer to a static
                // attribute `a`, but dynamic attributes are not themselves
                // in scope.
                let is_static = |e: &&AttrEntry| e.path.iter().all(|n| matches!(n, AttrName::Static(_)));
                for entry in entries.iter().filter(is_static) {
                    let path = self.attr_path(&entry.path, scope, false)?.unwrap_or_default();
                    let thunk = Value::thunk(entry.value.clone(), eval_scope.clone());
                    insert_attr_path(&mut map, &path, thunk)?;
                }
                if *is_rec {
                    for (key, value) in &map {
                        eval_scope.insert(key.clone(), value.clone());
                    }
                }
                for entry in entries.iter().filter(|e| !is_static(e)) {
                    // A dynamic key that evaluates to null drops the
                    // attribute ({ ${null} = 1; } is { }).
                    let path = match self.attr_path(&entry.path, &eval_scope, true)? {
                        Some(path) => path,
                        None => continue,
                    };
                    let thunk = Value::thunk(entry.value.clone(), eval_scope.clone());
                    insert_attr_path(&mut map, &path, thunk)?;
                }

                Ok(Value::Attrs(map))
            }

            Expr::LetIn { bindings, body } => {
                let let_scope = scope.child();
                let mut map = BTreeMap::new();
                for entry in bindings {
                    // Nix accepts `${"a"}` in let but not names that depend
                    // on variables.
                    if entry.path.iter().any(|n| matches!(n, AttrName::Dynamic(e) if !is_constant(e))) {
                        return Err("dynamic attributes are not allowed in let".to_string());
                    }
                    let path = self.attr_path(&entry.path, scope, false)?.unwrap_or_default();
                    let thunk = Value::thunk(entry.value.clone(), let_scope.clone());
                    insert_attr_path(&mut map, &path, thunk)?;
                }
                for (key, value) in map {
                    let_scope.insert(key, value);
                }
                self.eval(body, &let_scope)
            }

            Expr::IfThenElse {
                cond,
                then_branch,
                else_branch,
            } => {
                let cond_val = self.force(&self.eval(cond, scope)?)?;
                match cond_val {
                    Value::Bool(true) => self.eval(then_branch, scope),
                    Value::Bool(false) => self.eval(else_branch, scope),
                    _ => Err(format!(
                        "Condition does not evaluate to boolean: found {}",
                        cond_val.type_of()
                    )),
                }
            }

            Expr::Lambda { pattern, body } => Ok(Value::Lambda {
                pattern: pattern.clone(),
                body: body.clone(),
                captured_scope: scope.clone(),
            }),

            Expr::Apply { func, arg } => {
                let func_val = self.force(&self.eval(func, scope)?)?;
                let arg_thunk = Value::thunk(*arg.clone(), scope.clone());
                self.apply_value(func_val, arg_thunk)
            }

            Expr::BinOp { op, left, right } => {
                let l_val = self.force(&self.eval(left, scope)?)?;

                // Nix evaluates &&, || and -> lazily: once the left operand
                // decides the result the right operand is never forced, so
                // `false && (builtins.head 1 == 1)` is false, not an error.
                // The left operand must still be a Boolean.
                let short_circuit = match (op, &l_val) {
                    (BinaryOp::And, Value::Bool(false)) => Some(false),
                    (BinaryOp::Or, Value::Bool(true)) => Some(true),
                    (BinaryOp::Implies, Value::Bool(false)) => Some(true),
                    (BinaryOp::And | BinaryOp::Or | BinaryOp::Implies, Value::Bool(true) | Value::Bool(false)) => None,
                    (BinaryOp::And, other) => {
                        return Err(format!("Operands of '&&' must be booleans, but the left operand is {}", other.type_of()));
                    }
                    (BinaryOp::Or, other) => {
                        return Err(format!("Operands of '||' must be booleans, but the left operand is {}", other.type_of()));
                    }
                    (BinaryOp::Implies, other) => {
                        return Err(format!("Operands of '->' must be booleans, but the left operand is {}", other.type_of()));
                    }
                    _ => None,
                };
                if let Some(result) = short_circuit {
                    return Ok(Value::Bool(result));
                }

                let r_val = self.force(&self.eval(right, scope)?)?;

                match op {
                    BinaryOp::Add => match (l_val, r_val) {
                        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a + b)),
                        (Value::Str(a), Value::Str(b)) => Ok(Value::Str(format!("{}{}", a, b))),
                        (a, b) if as_float_pair(&a, &b).is_some() => {
                            let (x, y) = as_float_pair(&a, &b).unwrap();
                            Ok(Value::Float(x + y))
                        }
                        _ => Err("Invalid operand types for '+'".to_string()),
                    },
                    BinaryOp::Sub => match (l_val, r_val) {
                        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a - b)),
                        (a, b) if as_float_pair(&a, &b).is_some() => {
                            let (x, y) = as_float_pair(&a, &b).unwrap();
                            Ok(Value::Float(x - y))
                        }
                        _ => Err("Invalid operand types for '-'".to_string()),
                    },
                    BinaryOp::Mul => match (l_val, r_val) {
                        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a * b)),
                        (a, b) if as_float_pair(&a, &b).is_some() => {
                            let (x, y) = as_float_pair(&a, &b).unwrap();
                            Ok(Value::Float(x * y))
                        }
                        _ => Err("Invalid operand types for '*'".to_string()),
                    },
                    BinaryOp::Div => match (l_val, r_val) {
                        (Value::Int(a), Value::Int(b)) => {
                            if b == 0 {
                                Err("Division by zero".to_string())
                            } else {
                                Ok(Value::Int(a / b))
                            }
                        }
                        (a, b) if as_float_pair(&a, &b).is_some() => {
                            let (x, y) = as_float_pair(&a, &b).unwrap();
                            if y == 0.0 {
                                Err("Division by zero".to_string())
                            } else {
                                Ok(Value::Float(x / y))
                            }
                        }
                        _ => Err("Invalid operand types for '/'".to_string()),
                    },
                    BinaryOp::Update => match (l_val, r_val) {
                        (Value::Attrs(mut a), Value::Attrs(b)) => {
                            for (k, v) in b {
                                a.insert(k, v);
                            }
                            Ok(Value::Attrs(a))
                        }
                        _ => Err("Both operands of '//' must be attribute sets".to_string()),
                    },
                    BinaryOp::Concat => match (l_val, r_val) {
                        (Value::List(mut a), Value::List(b)) => {
                            a.extend(b);
                            Ok(Value::List(a))
                        }
                        _ => Err("Both operands of '++' must be lists".to_string()),
                    },
                    BinaryOp::Equal => Ok(Value::Bool(self.values_equal(&l_val, &r_val)?)),
                    BinaryOp::NotEqual => Ok(Value::Bool(!self.values_equal(&l_val, &r_val)?)),
                    BinaryOp::Less => match (l_val, r_val) {
                        (Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a < b)),
                        (Value::Str(a), Value::Str(b)) => Ok(Value::Bool(a < b)),
                        (a, b) if as_float_pair(&a, &b).is_some() => {
                            let (x, y) = as_float_pair(&a, &b).unwrap();
                            Ok(Value::Bool(x < y))
                        }
                        _ => Err("Incomparable types for '<'".to_string()),
                    },
                    BinaryOp::LessEqual => match (l_val, r_val) {
                        (Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a <= b)),
                        (Value::Str(a), Value::Str(b)) => Ok(Value::Bool(a <= b)),
                        (a, b) if as_float_pair(&a, &b).is_some() => {
                            let (x, y) = as_float_pair(&a, &b).unwrap();
                            Ok(Value::Bool(x <= y))
                        }
                        _ => Err("Incomparable types for '<='".to_string()),
                    },
                    BinaryOp::Greater => match (l_val, r_val) {
                        (Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a > b)),
                        (Value::Str(a), Value::Str(b)) => Ok(Value::Bool(a > b)),
                        (a, b) if as_float_pair(&a, &b).is_some() => {
                            let (x, y) = as_float_pair(&a, &b).unwrap();
                            Ok(Value::Bool(x > y))
                        }
                        _ => Err("Incomparable types for '>'".to_string()),
                    },
                    BinaryOp::GreaterEqual => match (l_val, r_val) {
                        (Value::Int(a), Value::Int(b)) => Ok(Value::Bool(a >= b)),
                        (Value::Str(a), Value::Str(b)) => Ok(Value::Bool(a >= b)),
                        (a, b) if as_float_pair(&a, &b).is_some() => {
                            let (x, y) = as_float_pair(&a, &b).unwrap();
                            Ok(Value::Bool(x >= y))
                        }
                        _ => Err("Incomparable types for '>='".to_string()),
                    },
                    BinaryOp::And => match (l_val, r_val) {
                        (Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a && b)),
                        _ => Err("Operands of '&&' must be booleans".to_string()),
                    },
                    BinaryOp::Or => match (l_val, r_val) {
                        (Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a || b)),
                        _ => Err("Operands of '||' must be booleans".to_string()),
                    },
                    BinaryOp::Implies => match (l_val, r_val) {
                        (Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(!a || b)),
                        _ => Err("Operands of '->' must be booleans".to_string()),
                    },
                }
            }

            Expr::Select {
                expr,
                attr_path,
                default,
            } => {
                let mut current = self.force(&self.eval(expr, scope)?)?;
                for name in attr_path {
                    let segment = &self.attr_name(name, scope, false)?.unwrap_or_default();
                    match current {
                        Value::Attrs(attrs) => {
                            if let Some(val) = attrs.get(segment) {
                                current = self.force(val)?;
                            } else if let Some(def_expr) = default {
                                return self.eval(def_expr, scope);
                            } else {
                                return Err(format!("Attribute '{}' not found in attribute set", segment));
                            }
                        }
                        _ => {
                            if let Some(def_expr) = default {
                                return self.eval(def_expr, scope);
                            } else {
                                return Err(format!("Cannot select attribute from non-set: {}", current.type_of()));
                            }
                        }
                    }
                }
                Ok(current)
            }

            Expr::Unary { op, expr } => {
                let val = self.force(&self.eval(expr, scope)?)?;
                match op {
                    UnaryOp::Negate => match val {
                        Value::Int(n) => Ok(Value::Int(-n)),
                        // Nix parses -x as 0 - x, so -0.0 is 0.0.
                        Value::Float(f) => Ok(Value::Float(0.0 - f)),
                        _ => Err("Operand of '-' must be a number".to_string()),
                    },
                    UnaryOp::Not => match val {
                        Value::Bool(b) => Ok(Value::Bool(!b)),
                        _ => Err("Operand of '!' must be a boolean".to_string()),
                    },
                }
            }

            Expr::With { env, body } => {
                let env_val = self.force(&self.eval(env, scope)?)?;
                let with_scope = scope.child();
                with_scope.add_with(env_val);
                self.eval(body, &with_scope)
            }

            Expr::HasAttr { expr, path } => {
                let mut current = self.force(&self.eval(expr, scope)?)?;
                for name in path {
                    let segment = &self.attr_name(name, scope, false)?.unwrap_or_default();
                    let next = match &current {
                        Value::Attrs(attrs) => match attrs.get(segment) {
                            Some(val) => self.force(val)?,
                            None => return Ok(Value::Bool(false)),
                        },
                        _ => return Ok(Value::Bool(false)),
                    };
                    current = next;
                }
                Ok(Value::Bool(true))
            }

            Expr::Assert { cond, body } => {
                let cond_val = self.force(&self.eval(cond, scope)?)?;
                match cond_val {
                    Value::Bool(true) => self.eval(body, scope),
                    Value::Bool(false) => Err(builtins::ASSERTION_FAILED.to_string()),
                    _ => Err("Assertion condition must be boolean".to_string()),
                }
            }
        }
    }

    /// Resolves one attribute-path segment. A dynamic name (`${e}` or
    /// `"x${e}"`) is evaluated in `scope` and must be a string; `null` gives
    /// None, which only set keys accept (`allow_null`).
    fn attr_name(&self, name: &AttrName, scope: &Scope, allow_null: bool) -> Result<Option<String>, String> {
        match name {
            AttrName::Static(s) => Ok(Some(s.clone())),
            AttrName::Dynamic(e) => match self.force(&self.eval(e, scope)?)? {
                Value::Str(s) => Ok(Some(s)),
                Value::Null if allow_null => Ok(None),
                other => Err(format!(
                    "dynamic attribute name must be a string, found {}",
                    other.type_of()
                )),
            },
        }
    }

    fn attr_path(&self, path: &[AttrName], scope: &Scope, allow_null: bool) -> Result<Option<Vec<String>>, String> {
        let mut out = Vec::with_capacity(path.len());
        for name in path {
            match self.attr_name(name, scope, allow_null)? {
                Some(s) => out.push(s),
                None => return Ok(None),
            }
        }
        Ok(Some(out))
    }

    fn values_equal(&self, a: &Value, b: &Value) -> Result<bool, String> {
        builtins::values_equal(a, b, &|v: &Value| self.force(v))
    }
}

/// Binds a (possibly dotted) attribute path, so { a.b = 1; a.c = 2; } builds
/// { a = { b = 1; c = 2; }; } as in Nix rather than keeping only the first key.
fn insert_attr_path(
    map: &mut BTreeMap<String, Value>,
    path: &[String],
    value: Value,
) -> Result<(), String> {
    let (first, rest) = match path.split_first() {
        Some(split) => split,
        None => return Err("Empty attribute path".to_string()),
    };
    if rest.is_empty() {
        if map.contains_key(first) {
            return Err(format!("Attribute '{}' already defined", first));
        }
        map.insert(first.clone(), value);
        return Ok(());
    }
    let nested = map
        .entry(first.clone())
        .or_insert_with(|| Value::Attrs(BTreeMap::new()));
    match nested {
        Value::Attrs(inner) => insert_attr_path(inner, rest, value),
        _ => Err(format!("Attribute '{}' already defined", first)),
    }
}

/// True for expressions built only from literals (e.g. `"a"` or the
/// desugared `"" + "a"`), whose value cannot depend on the scope.
fn is_constant(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(_) => true,
        Expr::BinOp { left, right, .. } => is_constant(left) && is_constant(right),
        _ => false,
    }
}

/// Both operands as floats when at least one is a float and the other is a
/// number (Nix promotes the integer side).
fn as_float_pair(a: &Value, b: &Value) -> Option<(f64, f64)> {
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => Some((*x, *y)),
        (Value::Float(x), Value::Int(y)) => Some((*x, *y as f64)),
        (Value::Int(x), Value::Float(y)) => Some((*x as f64, *y)),
        _ => None,
    }
}
