// Praxis Execution Engine
// Evaluator: Number Arithmetic Shared by the Operators and Builtins

use super::builtins::{values_equal, Force};
use super::value::Value;

/// Both operands as floats when at least one is a float and the other is a
/// number (Nix promotes the integer side).
pub fn as_float_pair(a: &Value, b: &Value) -> Option<(f64, f64)> {
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => Some((*x, *y)),
        (Value::Float(x), Value::Int(y)) => Some((*x, *y as f64)),
        (Value::Int(x), Value::Float(y)) => Some((*x as f64, *y)),
        _ => None,
    }
}

/// Like Nix, integer arithmetic that leaves the 64-bit range is an
/// evaluation error rather than wrapping around.
fn overflow(verb: &str, a: i64, op: char, b: i64) -> String {
    format!("integer overflow in {} {} {} {}", verb, a, op, b)
}

/// Numeric  (string concatenation is handled by the caller).
pub fn add(a: &Value, b: &Value) -> Result<Value, String> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.checked_add(*y).map(Value::Int).ok_or_else(|| overflow("adding", *x, '+', *y)),
        _ => match as_float_pair(a, b) {
            Some((x, y)) => Ok(Value::Float(x + y)),
            None => Err("Invalid operand types for '+'".to_string()),
        },
    }
}

pub fn sub(a: &Value, b: &Value) -> Result<Value, String> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => {
            x.checked_sub(*y).map(Value::Int).ok_or_else(|| overflow("subtracting", *x, '-', *y))
        }
        _ => match as_float_pair(a, b) {
            Some((x, y)) => Ok(Value::Float(x - y)),
            None => Err("Invalid operand types for '-'".to_string()),
        },
    }
}

pub fn mul(a: &Value, b: &Value) -> Result<Value, String> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => {
            x.checked_mul(*y).map(Value::Int).ok_or_else(|| overflow("multiplying", *x, '*', *y))
        }
        _ => match as_float_pair(a, b) {
            Some((x, y)) => Ok(Value::Float(x * y)),
            None => Err("Invalid operand types for '*'".to_string()),
        },
    }
}

/// Integer division truncates toward zero; dividing by zero (integer or
/// float) is an error, and so is the one overflowing case, i64::MIN / -1.
pub fn div(a: &Value, b: &Value) -> Result<Value, String> {
    match (a, b) {
        (Value::Int(_), Value::Int(0)) => Err("Division by zero".to_string()),
        (Value::Int(x), Value::Int(y)) => {
            x.checked_div(*y).map(Value::Int).ok_or_else(|| overflow("dividing", *x, '/', *y))
        }
        _ => match as_float_pair(a, b) {
            Some((_, y)) if y == 0.0 => Err("Division by zero".to_string()),
            Some((x, y)) => Ok(Value::Float(x / y)),
            None => Err("Invalid operand types for '/'".to_string()),
        },
    }
}

/// Nix's ordering, behind `<`, `<=`, `>`, `>=` and builtins.lessThan:
/// numbers (with int/float promotion), strings, and lists compared
/// lexicographically (the first unequal element decides; a proper prefix
/// is smaller). Anything else cannot be compared.
pub fn less_than(a: &Value, b: &Value, force: Force) -> Result<bool, String> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Ok(x < y),
        (Value::Str(x), Value::Str(y)) => Ok(x < y),
        (Value::List(xs), Value::List(ys)) => {
            for (x, y) in xs.iter().zip(ys.iter()) {
                if !values_equal(x, y, force)? {
                    return less_than(&force(x)?, &force(y)?, force);
                }
            }
            Ok(xs.len() < ys.len())
        }
        _ => match as_float_pair(a, b) {
            Some((x, y)) => Ok(x < y),
            None => Err(format!("cannot compare {} with {}", a.type_of(), b.type_of())),
        },
    }
}
