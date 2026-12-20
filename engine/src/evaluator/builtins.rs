// Praxis Execution Engine
// Evaluator: Nix Standard Library Builtins (builtins.*)

use std::collections::BTreeMap;
use super::arith;
use super::regex::{run_match, run_split};
use super::value::Value;
use crate::nix_ast::ast::Pattern;

/// Prefix of the error raised by `throw`, so callers can tell a deliberate
/// throw apart from other evaluation errors.
pub const THROW_PREFIX: &str = "throw: ";

/// Error raised by a failed `assert`.
pub const ASSERTION_FAILED: &str = "Assertion failed";

/// Errors `builtins.tryEval` catches: like Nix, only `throw` and failed
/// assertions. Everything else (type errors, `abort`, missing attributes)
/// still propagates.
pub fn is_catchable_error(err: &str) -> bool {
    err.starts_with(THROW_PREFIX) || err == ASSERTION_FAILED
}

/// Builtins that Nix also binds in the global scope, without `builtins.`.
pub const GLOBAL_BUILTINS: &[&str] = &[
    "toString", "import", "map", "removeAttrs", "isNull", "throw", "abort", "baseNameOf", "dirOf",
];

pub fn builtin_arity(name: &str) -> usize {
    match name {
        "substring" | "foldl'" | "replaceStrings" => 3,
        "elemAt" | "hasAttr" | "concatStringsSep" => 2,
        "map" | "filter" | "genList" | "all" | "any" | "concatMap" => 2,
        "elem" | "sort" => 2,
        "seq" | "deepSeq" => 2,
        "match" | "split" => 2,
        "partition" | "groupBy" => 2,
        "getAttr" | "catAttrs" | "intersectAttrs" => 2,
        "compareVersions" => 2,
        "add" | "sub" | "mul" | "div" | "lessThan" | "bitAnd" | "bitOr" | "bitXor" => 2,
        "mapAttrs" | "removeAttrs" | "zipAttrsWith" => 2,
        _ => 1,
    }
}

/// Forces a lazily evaluated value (list elements and attribute values are
/// stored as thunks until something needs them).
pub type Force<'a> = &'a dyn Fn(&Value) -> Result<Value, String>;

/// Applies a function value (lambda or builtin) to one argument.
pub type Apply<'a> = &'a dyn Fn(&Value, Value) -> Result<Value, String>;

/// Nix `==` semantics: deep structural equality on lists and sets, forcing
/// thunks as it goes. Functions never compare equal.
pub fn values_equal(a: &Value, b: &Value, force: Force) -> Result<bool, String> {
    match (force(a)?, force(b)?) {
        (Value::Null, Value::Null) => Ok(true),
        (Value::Bool(x), Value::Bool(y)) => Ok(x == y),
        (Value::Int(x), Value::Int(y)) => Ok(x == y),
        (Value::Float(x), Value::Float(y)) => Ok(x == y),
        (Value::Int(x), Value::Float(y)) | (Value::Float(y), Value::Int(x)) => Ok(x as f64 == y),
        (Value::Str(x), Value::Str(y)) => Ok(x == y),
        (Value::List(x), Value::List(y)) => {
            if x.len() != y.len() {
                return Ok(false);
            }
            for (ix, iy) in x.iter().zip(y.iter()) {
                if !values_equal(ix, iy, force)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        (Value::Attrs(x), Value::Attrs(y)) => {
            if x.len() != y.len() {
                return Ok(false);
            }
            for (k, vx) in &x {
                match y.get(k) {
                    Some(vy) if values_equal(vx, vy, force)? => {}
                    _ => return Ok(false),
                }
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn list_arg<'v>(name: &str, val: &'v Value) -> Result<&'v Vec<Value>, String> {
    match val {
        Value::List(items) => Ok(items),
        other => Err(format!("builtins.{}: expected a list but found {}", name, other.type_of())),
    }
}

fn attrs_arg<'v>(name: &str, val: &'v Value) -> Result<&'v BTreeMap<String, Value>, String> {
    match val {
        Value::Attrs(attrs) => Ok(attrs),
        other => Err(format!("builtins.{}: expected a set but found {}", name, other.type_of())),
    }
}

fn string_arg<'v>(name: &str, val: &'v Value) -> Result<&'v String, String> {
    match val {
        Value::Str(s) => Ok(s),
        other => Err(format!("builtins.{}: expected a string but found {}", name, other.type_of())),
    }
}

fn bool_result(name: &str, val: Value) -> Result<bool, String> {
    match val {
        Value::Bool(b) => Ok(b),
        other => Err(format!("builtins.{}: predicate returned {} instead of a bool", name, other.type_of())),
    }
}

/// Nix `toString` coercion: lists are space-separated, `true` is "1",
/// `false` and `null` are "", and sets opt in through __toString or outPath.
fn coerce_to_string(val: &Value, force: Force, apply: Apply) -> Result<String, String> {
    match force(val)? {
        Value::Str(s) => Ok(s),
        Value::Int(n) => Ok(n.to_string()),
        // Nix uses std::to_string here: six decimals.
        Value::Float(f) => Ok(format!("{:.6}", f)),
        Value::Bool(true) => Ok("1".to_string()),
        Value::Bool(false) | Value::Null => Ok(String::new()),
        Value::List(items) => {
            let parts = items
                .iter()
                .map(|item| coerce_to_string(item, force, apply))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(parts.join(" "))
        }
        Value::Attrs(attrs) => {
            if let Some(hook) = attrs.get("__toString").cloned() {
                let converted = apply(&force(&hook)?, Value::Attrs(attrs))?;
                coerce_to_string(&converted, force, apply)
            } else if let Some(path) = attrs.get("outPath") {
                coerce_to_string(path, force, apply)
            } else {
                Err("cannot coerce set to a string".to_string())
            }
        }
        other => Err(format!("cannot coerce {} to a string", other.type_of())),
    }
}

/// Next component of a version string, as Nix splits it: separators ('.'
/// and '-') are skipped, then either a run of digits or a run of other
/// characters is taken. Empty at the end of the string.
fn next_version_component<'s>(rest: &mut &'s str) -> &'s str {
    *rest = rest.trim_start_matches(|c| c == '.' || c == '-');
    let digits = rest.as_bytes().first().map_or(false, |b| b.is_ascii_digit());
    let end = rest
        .find(|c: char| if digits { !c.is_ascii_digit() } else { c.is_ascii_digit() || c == '.' || c == '-' })
        .unwrap_or(rest.len());
    let (component, tail) = rest.split_at(end);
    *rest = tail;
    component
}

/// Nix's ordering of two version components: numbers compare numerically,
/// "pre" sorts before everything else, a missing component before a
/// number, and a number after any other word (so 2.3a < 2.3.1).
fn version_component_lt(c1: &str, c2: &str) -> bool {
    // Nix parses components as a C int, so huge numbers count as words.
    let n1 = c1.parse::<i32>().ok();
    let n2 = c2.parse::<i32>().ok();
    match (n1, n2) {
        (Some(a), Some(b)) => a < b,
        _ if c1.is_empty() && n2.is_some() => true,
        _ if c1 == "pre" && c2 != "pre" => true,
        _ if c2 == "pre" => false,
        (_, Some(_)) => true,
        (Some(_), _) => false,
        _ => c1 < c2,
    }
}

fn compare_versions(v1: &str, v2: &str) -> i64 {
    let (mut p1, mut p2) = (v1, v2);
    while !p1.is_empty() || !p2.is_empty() {
        let c1 = next_version_component(&mut p1);
        let c2 = next_version_component(&mut p2);
        if version_component_lt(c1, c2) {
            return -1;
        } else if version_component_lt(c2, c1) {
            return 1;
        }
    }
    0
}

pub fn call_builtin(name: &str, args: &[Value], force: Force, apply: Apply) -> Result<Value, String> {
    match name {
        "map" => {
            let items = list_arg(name, &args[1])?;
            let mapped = items
                .iter()
                .map(|item| apply(&args[0], item.clone()))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Value::List(mapped))
        }
        "filter" => {
            let items = list_arg(name, &args[1])?;
            let mut kept = Vec::new();
            for item in items {
                if bool_result(name, force(&apply(&args[0], item.clone())?)?)? {
                    kept.push(item.clone());
                }
            }
            Ok(Value::List(kept))
        }
        "foldl'" => {
            let items = list_arg(name, &args[2])?;
            let mut acc = args[1].clone();
            for item in items {
                let partial = apply(&args[0], acc)?;
                acc = force(&apply(&partial, item.clone())?)?;
            }
            Ok(acc)
        }
        "genList" => match &args[1] {
            Value::Int(n) if *n >= 0 => {
                let items = (0..*n)
                    .map(|i| apply(&args[0], Value::Int(i)))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Value::List(items))
            }
            Value::Int(n) => Err(format!("builtins.genList: cannot create list of size {}", n)),
            other => Err(format!("builtins.genList: expected an integer but found {}", other.type_of())),
        },
        "all" | "any" => {
            let items = list_arg(name, &args[1])?;
            let want = name == "any";
            for item in items {
                if bool_result(name, force(&apply(&args[0], item.clone())?)?)? == want {
                    return Ok(Value::Bool(want));
                }
            }
            Ok(Value::Bool(!want))
        }
        "concatMap" => {
            let items = list_arg(name, &args[1])?;
            let mut out = Vec::new();
            for item in items {
                match force(&apply(&args[0], item.clone())?)? {
                    Value::List(part) => out.extend(part),
                    other => {
                        return Err(format!(
                            "builtins.concatMap: function returned {} instead of a list",
                            other.type_of()
                        ))
                    }
                }
            }
            Ok(Value::List(out))
        }
        "elem" => {
            let items = list_arg(name, &args[1])?;
            for item in items {
                if values_equal(&args[0], item, force)? {
                    return Ok(Value::Bool(true));
                }
            }
            Ok(Value::Bool(false))
        }
        "concatLists" => {
            let lists = list_arg(name, &args[0])?;
            let mut out = Vec::new();
            for list in lists {
                match force(list)? {
                    Value::List(part) => out.extend(part),
                    other => {
                        return Err(format!(
                            "builtins.concatLists: expected a list but found {}",
                            other.type_of()
                        ))
                    }
                }
            }
            Ok(Value::List(out))
        }
        "sort" => {
            // Stable merge sort driven by the user's "less than" function,
            // like Nix (which uses std::stable_sort). Comparator errors abort
            // the sort instead of being swallowed.
            let items = list_arg(name, &args[1])?.clone();
            let less = |a: &Value, b: &Value| -> Result<bool, String> {
                let partial = apply(&args[0], a.clone())?;
                bool_result(name, force(&apply(&partial, b.clone())?)?)
            };
            fn merge_sort(
                items: Vec<Value>,
                less: &dyn Fn(&Value, &Value) -> Result<bool, String>,
            ) -> Result<Vec<Value>, String> {
                if items.len() <= 1 {
                    return Ok(items);
                }
                let mut left = items;
                let right = left.split_off(left.len() / 2);
                let left = merge_sort(left, less)?;
                let right = merge_sort(right, less)?;
                let mut out = Vec::with_capacity(left.len() + right.len());
                let (mut li, mut ri) = (left.into_iter().peekable(), right.into_iter().peekable());
                while let (Some(l), Some(r)) = (li.peek(), ri.peek()) {
                    // Take from the right only when it is strictly less, so
                    // equal elements keep their original order.
                    if less(r, l)? {
                        out.push(ri.next().unwrap());
                    } else {
                        out.push(li.next().unwrap());
                    }
                }
                out.extend(li);
                out.extend(ri);
                Ok(out)
            }
            Ok(Value::List(merge_sort(items, &less)?))
        }
        "replaceStrings" => {
            // Nix semantics: scan the subject left to right; at each position
            // try the `from` strings in order and take the first match (an
            // empty `from` always matches and also copies the current
            // character). Only the `from`/`to` entries that are actually
            // consulted are forced and type-checked.
            let from = list_arg(name, &force(&args[0])?)?.clone();
            let to = list_arg(name, &force(&args[1])?)?.clone();
            if from.len() != to.len() {
                return Err("builtins.replaceStrings: 'from' and 'to' arguments have different lengths".to_string());
            }
            let subject = match force(&args[2])? {
                Value::Str(s) => s,
                other => return Err(format!("builtins.replaceStrings: expected a string but found {}", other.type_of())),
            };
            let string_elem = |v: &Value, force: Force| -> Result<String, String> {
                match force(v)? {
                    Value::Str(s) => Ok(s),
                    other => Err(format!("builtins.replaceStrings: expected a string but found {}", other.type_of())),
                }
            };
            let mut from_cache: Vec<Option<String>> = vec![None; from.len()];
            let mut out = String::new();
            let mut p = 0usize;
            loop {
                let mut matched = false;
                for i in 0..from.len() {
                    if from_cache[i].is_none() {
                        from_cache[i] = Some(string_elem(&from[i], force)?);
                    }
                    let f = from_cache[i].as_deref().unwrap_or("");
                    if subject[p..].starts_with(f) {
                        out.push_str(&string_elem(&to[i], force)?);
                        matched = true;
                        if f.is_empty() {
                            if p < subject.len() {
                                let c = subject[p..].chars().next().unwrap();
                                out.push(c);
                                p += c.len_utf8();
                            } else {
                                p += 1;
                            }
                        } else {
                            p += f.len();
                        }
                        break;
                    }
                }
                if !matched {
                    if p < subject.len() {
                        let c = subject[p..].chars().next().unwrap();
                        out.push(c);
                        p += c.len_utf8();
                    } else {
                        break;
                    }
                }
                if p > subject.len() {
                    break;
                }
            }
            Ok(Value::Str(out))
        }
        "toJSON" => {
            let mut out = String::new();
            to_json(&args[0], force, &mut out)?;
            Ok(Value::Str(out))
        }
        "genericClosure" => {
            // Worklist closure: items are visited in order, an item whose
            // `key` was already seen is skipped, and `operator` results are
            // queued behind the pending items (same order as Nix).
            let spec = attrs_arg(name, &args[0])?;
            let start = spec
                .get("startSet")
                .ok_or_else(|| "builtins.genericClosure: attribute 'startSet' is missing".to_string())?;
            let operator = spec
                .get("operator")
                .ok_or_else(|| "builtins.genericClosure: attribute 'operator' is missing".to_string())?;
            let operator = force(operator)?;
            let mut queue: std::collections::VecDeque<Value> = match force(start)? {
                Value::List(items) => items.into_iter().collect(),
                other => {
                    return Err(format!(
                        "builtins.genericClosure: 'startSet' is {} instead of a list",
                        other.type_of()
                    ))
                }
            };
            let mut seen: Vec<Value> = Vec::new();
            let mut out = Vec::new();
            while let Some(item) = queue.pop_front() {
                let item = force(&item)?;
                let key = match &item {
                    Value::Attrs(a) => match a.get("key") {
                        Some(k) => force(k)?,
                        None => {
                            return Err("builtins.genericClosure: element is missing attribute 'key'".to_string())
                        }
                    },
                    other => {
                        return Err(format!(
                            "builtins.genericClosure: element is {} instead of a set",
                            other.type_of()
                        ))
                    }
                };
                let mut dup = false;
                for k in &seen {
                    if values_equal(k, &key, force)? {
                        dup = true;
                        break;
                    }
                }
                if dup {
                    continue;
                }
                seen.push(key);
                match force(&apply(&operator, item.clone())?)? {
                    Value::List(next) => queue.extend(next),
                    other => {
                        return Err(format!(
                            "builtins.genericClosure: operator returned {} instead of a list",
                            other.type_of()
                        ))
                    }
                }
                out.push(item);
            }
            Ok(Value::List(out))
        }
        "listToAttrs" => {
            // Each element is { name = "..."; value = ...; }. The first
            // occurrence of a name wins, as in Nix; values stay unforced.
            let items = list_arg(name, &args[0])?;
            let mut out = BTreeMap::new();
            for item in items {
                let entry = force(item)?;
                let entry = attrs_arg(name, &entry)?;
                let key = match entry.get("name") {
                    Some(n) => match force(n)? {
                        Value::Str(s) => s,
                        other => {
                            return Err(format!(
                                "builtins.listToAttrs: 'name' is {} instead of a string",
                                other.type_of()
                            ))
                        }
                    },
                    None => return Err("builtins.listToAttrs: element is missing 'name'".to_string()),
                };
                let value = entry
                    .get("value")
                    .cloned()
                    .ok_or_else(|| "builtins.listToAttrs: element is missing 'value'".to_string())?;
                out.entry(key).or_insert(value);
            }
            Ok(Value::Attrs(out))
        }
        "mapAttrs" => {
            let attrs = attrs_arg(name, &args[1])?;
            let mut out = BTreeMap::new();
            for (key, value) in attrs {
                let partial = apply(&args[0], Value::Str(key.clone()))?;
                out.insert(key.clone(), apply(&partial, value.clone())?);
            }
            Ok(Value::Attrs(out))
        }
        "zipAttrsWith" => {
            // Collect each name's values across the sets, in list order,
            // then call f name values once per name, as Nix does.
            let sets = list_arg(name, &args[1])?;
            let mut grouped: BTreeMap<String, Vec<Value>> = BTreeMap::new();
            for set in sets {
                let set = force(set)?;
                for (key, value) in attrs_arg(name, &set)? {
                    grouped.entry(key.clone()).or_default().push(value.clone());
                }
            }
            let mut out = BTreeMap::new();
            for (key, values) in grouped {
                let partial = apply(&args[0], Value::Str(key.clone()))?;
                out.insert(key, apply(&partial, Value::List(values))?);
            }
            Ok(Value::Attrs(out))
        }
        "removeAttrs" => {
            let mut attrs = attrs_arg(name, &args[0])?.clone();
            for key in list_arg(name, &args[1])? {
                match force(key)? {
                    Value::Str(k) => {
                        attrs.remove(&k);
                    }
                    other => {
                        return Err(format!(
                            "builtins.removeAttrs: attribute name is {} instead of a string",
                            other.type_of()
                        ))
                    }
                }
            }
            Ok(Value::Attrs(attrs))
        }
        "length" => {
            if let Some(Value::List(l)) = args.first() {
                Ok(Value::Int(l.len() as i64))
            } else {
                Err("builtins.length: expected list argument".to_string())
            }
        }
        "elemAt" => {
            if args.len() >= 2 {
                if let (Value::List(l), Value::Int(idx)) = (&args[0], &args[1]) {
                    if *idx >= 0 && (*idx as usize) < l.len() {
                        Ok(l[*idx as usize].clone())
                    } else {
                        Err(format!("builtins.elemAt: index {} out of bounds", idx))
                    }
                } else {
                    Err("builtins.elemAt: invalid argument types".to_string())
                }
            } else {
                Err("builtins.elemAt requires 2 arguments".to_string())
            }
        }
        "head" => {
            if let Some(Value::List(l)) = args.first() {
                l.first().cloned().ok_or_else(|| "builtins.head: empty list".to_string())
            } else {
                Err("builtins.head: expected list".to_string())
            }
        }
        "tail" => {
            if let Some(Value::List(l)) = args.first() {
                if l.is_empty() {
                    Err("builtins.tail: empty list".to_string())
                } else {
                    Ok(Value::List(l[1..].to_vec()))
                }
            } else {
                Err("builtins.tail: expected list".to_string())
            }
        }
        "attrNames" => {
            if let Some(Value::Attrs(attrs)) = args.first() {
                let keys: Vec<Value> = attrs.keys().map(|k| Value::Str(k.clone())).collect();
                Ok(Value::List(keys))
            } else {
                Err("builtins.attrNames: expected attribute set".to_string())
            }
        }
        "attrValues" => {
            if let Some(Value::Attrs(attrs)) = args.first() {
                let vals: Vec<Value> = attrs.values().cloned().collect();
                Ok(Value::List(vals))
            } else {
                Err("builtins.attrValues: expected attribute set".to_string())
            }
        }
        "hasAttr" => {
            if args.len() >= 2 {
                if let (Value::Str(key), Value::Attrs(attrs)) = (&args[0], &args[1]) {
                    Ok(Value::Bool(attrs.contains_key(key)))
                } else {
                    Err("builtins.hasAttr: invalid arguments".to_string())
                }
            } else {
                Err("builtins.hasAttr requires 2 arguments".to_string())
            }
        }
        "stringLength" => {
            if let Some(Value::Str(s)) = args.first() {
                Ok(Value::Int(s.len() as i64))
            } else {
                Err("builtins.stringLength: expected string".to_string())
            }
        }
        "substring" => {
            if args.len() >= 3 {
                if let (Value::Int(start), Value::Int(len), Value::Str(s)) = (&args[0], &args[1], &args[2]) {
                    // Nix rejects a negative start, and treats a negative
                    // length as "to the end of the string".
                    if *start < 0 {
                        return Err("negative start position in 'substring'".to_string());
                    }
                    // Nix strings are byte strings: offsets and lengths count
                    // bytes, matching builtins.stringLength. A slice that cuts
                    // through a multi-byte UTF-8 sequence keeps the valid parts
                    // and replaces the cut bytes with U+FFFD.
                    let st = *start as usize;
                    let bytes = s.as_bytes();
                    if st >= bytes.len() || *len == 0 {
                        Ok(Value::Str("".to_string()))
                    } else {
                        let end = if *len < 0 {
                            bytes.len()
                        } else {
                            st.saturating_add(*len as usize).min(bytes.len())
                        };
                        Ok(Value::Str(String::from_utf8_lossy(&bytes[st..end]).into_owned()))
                    }
                } else {
                    Err("builtins.substring: invalid arguments".to_string())
                }
            } else {
                Err("builtins.substring requires 3 arguments".to_string())
            }
        }
        "fromJSON" => {
            let text = string_arg(name, &args[0])?;
            super::json::parse(text).map_err(|e| format!("builtins.fromJSON: {}", e))
        }
        "concatStringsSep" => {
            if args.len() >= 2 {
                if let (Value::Str(sep), Value::List(l)) = (&args[0], &args[1]) {
                    let mut parts = Vec::new();
                    for item in l {
                        if let Value::Str(s) = force(item)? {
                            parts.push(s);
                        } else {
                            return Err("builtins.concatStringsSep: list element is not a string".to_string());
                        }
                    }
                    Ok(Value::Str(parts.join(sep.as_str())))
                } else {
                    Err("builtins.concatStringsSep: invalid arguments".to_string())
                }
            } else {
                Err("builtins.concatStringsSep requires 2 arguments".to_string())
            }
        }
        "isAttrs" => Ok(Value::Bool(matches!(args.first(), Some(Value::Attrs(_))))),
        "isList" => Ok(Value::Bool(matches!(args.first(), Some(Value::List(_))))),
        "isString" => Ok(Value::Bool(matches!(args.first(), Some(Value::Str(_))))),
        "isFloat" => Ok(Value::Bool(matches!(args.first(), Some(Value::Float(_))))),
        "compareVersions" => {
            let v1 = string_arg(name, &args[0])?;
            let v2 = string_arg(name, &args[1])?;
            Ok(Value::Int(compare_versions(v1, v2)))
        }
        "splitVersion" => {
            let mut rest = string_arg(name, &args[0])?.as_str();
            let mut out = Vec::new();
            loop {
                let component = next_version_component(&mut rest);
                if component.is_empty() {
                    break;
                }
                out.push(Value::Str(component.to_string()));
            }
            Ok(Value::List(out))
        }
        "parseDrvName" => {
            // The name ends at the first '-' that is not followed by a
            // letter; everything after it is the version.
            let s = string_arg(name, &args[0])?;
            let bytes = s.as_bytes();
            let split = (0..bytes.len())
                .find(|&i| bytes[i] == b'-' && i + 1 < bytes.len() && !bytes[i + 1].is_ascii_alphabetic());
            let (drv_name, version) = match split {
                Some(i) => (&s[..i], &s[i + 1..]),
                None => (s.as_str(), ""),
            };
            let mut out = BTreeMap::new();
            out.insert("name".to_string(), Value::Str(drv_name.to_string()));
            out.insert("version".to_string(), Value::Str(version.to_string()));
            Ok(Value::Attrs(out))
        }
        "ceil" | "floor" => {
            // Like Nix, an integer argument is converted to a float first and
            // the result is an integer.
            let x = match &args[0] {
                Value::Int(n) => *n as f64,
                Value::Float(f) => *f,
                other => return Err(format!("builtins.{}: expected a float but found {}", name, other.type_of())),
            };
            let r = if name == "ceil" { x.ceil() } else { x.floor() };
            // NaN, infinities and values beyond the 64-bit range are an error
            // rather than a silently clamped integer.
            if !(r >= -9223372036854775808.0 && r < 9223372036854775808.0) {
                return Err(format!("builtins.{}: {} does not fit in a 64-bit integer", name, x));
            }
            Ok(Value::Int(r as i64))
        }
        "isInt" => Ok(Value::Bool(matches!(args.first(), Some(Value::Int(_))))),
        "isBool" => Ok(Value::Bool(matches!(args.first(), Some(Value::Bool(_))))),
        "isFunction" => Ok(Value::Bool(matches!(args.first(), Some(Value::Lambda { .. }) | Some(Value::Builtin { .. })))),
        // Arguments reach a builtin already forced to weak head normal form,
        // so seq only has to return its second argument.
        "seq" => Ok(args[1].clone()),
        "deepSeq" => {
            deep_force(&args[0], force)?;
            Ok(args[1].clone())
        }
        "match" => {
            let (pattern, text) = match (&args[0], &args[1]) {
                (Value::Str(p), Value::Str(t)) => (p, t),
                (Value::Str(_), other) => {
                    return Err(format!("builtins.match: expected a string but found {}", other.type_of()))
                }
                (other, _) => {
                    return Err(format!("builtins.match: expected a string regex but found {}", other.type_of()))
                }
            };
            let found = run_match(pattern, text).map_err(|e| format!("builtins.match: {}", e))?;
            Ok(match found {
                Some(groups) => Value::List(groups.into_iter().map(|g| g.map_or(Value::Null, Value::Str)).collect()),
                None => Value::Null,
            })
        }
        "add" => arith::add(&args[0], &args[1]).map_err(|e| format!("builtins.add: {}", e)),
        "sub" => arith::sub(&args[0], &args[1]).map_err(|e| format!("builtins.sub: {}", e)),
        "mul" => arith::mul(&args[0], &args[1]).map_err(|e| format!("builtins.mul: {}", e)),
        "div" => arith::div(&args[0], &args[1]).map_err(|e| format!("builtins.div: {}", e)),
        "lessThan" => arith::less_than(&args[0], &args[1], force)
            .map(Value::Bool)
            .map_err(|e| format!("builtins.lessThan: {}", e)),
        "bitAnd" | "bitOr" | "bitXor" => match (&args[0], &args[1]) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(match name {
                "bitAnd" => a & b,
                "bitOr" => a | b,
                _ => a ^ b,
            })),
            (Value::Int(_), other) | (other, _) => {
                Err(format!("builtins.{}: expected an integer but found {}", name, other.type_of()))
            }
        },
        "getAttr" => {
            let key = string_arg(name, &args[0])?;
            attrs_arg(name, &args[1])?
                .get(key)
                .cloned()
                .ok_or_else(|| format!("builtins.getAttr: attribute '{}' missing", key))
        }
        "catAttrs" => {
            // Elements without the attribute are skipped; the collected
            // values stay unforced.
            let key = string_arg(name, &args[0])?;
            let mut out = Vec::new();
            for item in list_arg(name, &args[1])? {
                if let Some(v) = attrs_arg(name, &force(item)?)?.get(key) {
                    out.push(v.clone());
                }
            }
            Ok(Value::List(out))
        }
        "intersectAttrs" => {
            // The attributes of the second set whose names also occur in the first.
            let names = attrs_arg(name, &args[0])?;
            let attrs = attrs_arg(name, &args[1])?;
            Ok(Value::Attrs(
                attrs.iter().filter(|(k, _)| names.contains_key(*k)).map(|(k, v)| (k.clone(), v.clone())).collect(),
            ))
        }
        "functionArgs" => match &args[0] {
            // Formal argument names mapped to whether they have a default.
            Value::Lambda { pattern: Pattern::Formals { args: formals, .. }, .. } => Ok(Value::Attrs(
                formals.iter().map(|(arg, default)| (arg.clone(), Value::Bool(default.is_some()))).collect(),
            )),
            Value::Lambda { .. } | Value::Builtin { .. } => Ok(Value::Attrs(BTreeMap::new())),
            other => Err(format!("builtins.functionArgs: expected a function but found {}", other.type_of())),
        },
        "partition" => {
            // { right = elements the predicate accepts; wrong = the rest; },
            // both in their original order.
            let mut right = Vec::new();
            let mut wrong = Vec::new();
            for item in list_arg(name, &args[1])? {
                // Nix forces each element before testing it.
                force(item)?;
                if bool_result(name, force(&apply(&args[0], item.clone())?)?)? {
                    right.push(item.clone());
                } else {
                    wrong.push(item.clone());
                }
            }
            let mut out = BTreeMap::new();
            out.insert("right".to_string(), Value::List(right));
            out.insert("wrong".to_string(), Value::List(wrong));
            Ok(Value::Attrs(out))
        }
        "groupBy" => {
            // Groups elements under the string the function returns for
            // them, keeping their original order within each group.
            let mut groups: BTreeMap<String, Vec<Value>> = BTreeMap::new();
            for item in list_arg(name, &args[1])? {
                match force(&apply(&args[0], item.clone())?)? {
                    Value::Str(key) => groups.entry(key).or_default().push(item.clone()),
                    other => {
                        return Err(format!("builtins.groupBy: expected a string but found {}", other.type_of()))
                    }
                }
            }
            Ok(Value::Attrs(groups.into_iter().map(|(k, v)| (k, Value::List(v))).collect()))
        }
        "split" => {
            // [ before-1 [ groups-1 ] before-2 [ groups-2 ] ... after-last ]
            let pattern = string_arg(name, &args[0])?;
            let text = string_arg(name, &args[1])?;
            let (parts, rest) = run_split(pattern, text).map_err(|e| format!("builtins.split: {}", e))?;
            let mut out = Vec::with_capacity(parts.len() * 2 + 1);
            for (before, groups) in parts {
                out.push(Value::Str(before));
                out.push(Value::List(groups.into_iter().map(|g| g.map_or(Value::Null, Value::Str)).collect()));
            }
            out.push(Value::Str(rest));
            Ok(Value::List(out))
        }
        "isNull" => Ok(Value::Bool(matches!(args.first(), Some(Value::Null)))),
        "throw" => {
            let msg = coerce_to_string(&args[0], force, apply).map_err(|e| format!("builtins.throw: {}", e))?;
            Err(format!("{}{}", THROW_PREFIX, msg))
        }
        "abort" => {
            let msg = coerce_to_string(&args[0], force, apply).map_err(|e| format!("builtins.abort: {}", e))?;
            Err(format!("evaluation aborted with the following error message: '{}'", msg))
        }
        "baseNameOf" => {
            let s = coerce_to_string(&args[0], force, apply).map_err(|e| format!("builtins.baseNameOf: {}", e))?;
            let trimmed = s.strip_suffix('/').unwrap_or(&s);
            Ok(Value::Str(match trimmed.rfind('/') {
                Some(pos) => trimmed[pos + 1..].to_string(),
                None => trimmed.to_string(),
            }))
        }
        "dirOf" => {
            let s = coerce_to_string(&args[0], force, apply).map_err(|e| format!("builtins.dirOf: {}", e))?;
            Ok(Value::Str(match s.rfind('/') {
                Some(0) => "/".to_string(),
                Some(pos) => s[..pos].to_string(),
                None => ".".to_string(),
            }))
        }
        "typeOf" => {
            if let Some(val) = args.first() {
                Ok(Value::Str(val.type_of().to_string()))
            } else {
                Err("builtins.typeOf requires 1 argument".to_string())
            }
        }
        "toString" => {
            if let Some(val) = args.first() {
                coerce_to_string(val, force, apply)
                    .map(Value::Str)
                    .map_err(|e| format!("builtins.toString: {}", e))
            } else {
                Err("builtins.toString requires 1 argument".to_string())
            }
        }
        _ => Err(format!("Unknown or unhandled builtin: {}", name)),
    }
}

pub fn make_builtins_set() -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    let builtins = [
        "length", "elemAt", "head", "tail", "attrNames", "attrValues",
        "hasAttr", "stringLength", "substring", "concatStringsSep",
        "isAttrs", "isList", "isString", "isInt", "isBool", "isFunction",
        "typeOf", "toString", "map", "filter", "foldl'", "genList", "all",
        "any", "concatMap", "elem", "concatLists", "sort",
        "listToAttrs", "mapAttrs", "removeAttrs", "import", "genericClosure", "replaceStrings", "toJSON",
        "isNull", "throw", "abort", "baseNameOf", "dirOf",
        "seq", "deepSeq", "tryEval", "match", "isFloat",
        "compareVersions", "splitVersion", "parseDrvName", "ceil", "floor",
        "split", "fromJSON", "zipAttrsWith",
        "partition", "groupBy",
        "getAttr", "catAttrs", "intersectAttrs", "functionArgs",
        "add", "sub", "mul", "div", "lessThan", "bitAnd", "bitOr", "bitXor",
    ];
    for b in builtins {
        map.insert(
            b.to_string(),
            Value::Builtin {
                name: b.to_string(),
                arity: builtin_arity(b),
                args: Vec::new(),
            },
        );
    }
    map
}

/// Forces a value and everything reachable from it (list elements and
/// attribute values), as `builtins.deepSeq` requires.
fn deep_force(val: &Value, force: Force) -> Result<(), String> {
    match force(val)? {
        Value::List(items) => items.iter().try_for_each(|item| deep_force(item, force)),
        Value::Attrs(attrs) => attrs.values().try_for_each(|v| deep_force(v, force)),
        _ => Ok(()),
    }
}

/// Serializes a value as JSON, following Nix `builtins.toJSON`: attribute
/// names are emitted in sorted order, strings escape `"`, `\` and control
/// characters, and functions cannot be serialized.
fn to_json(val: &Value, force: Force, out: &mut String) -> Result<(), String> {
    match force(val)? {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if b { "true" } else { "false" }),
        Value::Int(n) => out.push_str(&n.to_string()),
        Value::Float(f) => out.push_str(&json_float(f)?),
        Value::Str(s) => json_escape(&s, out),
        Value::List(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                to_json(item, force, out)?;
            }
            out.push(']');
        }
        Value::Attrs(attrs) => {
            out.push('{');
            for (i, (k, v)) in attrs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_escape(k, out);
                out.push(':');
                to_json(v, force, out)?;
            }
            out.push('}');
        }
        Value::Lambda { .. } => return Err("builtins.toJSON: cannot convert a function to JSON".to_string()),
        Value::Builtin { name, .. } => {
            return Err(format!("builtins.toJSON: cannot convert the built-in function '{}' to JSON", name));
        }
        Value::Thunk(_) => unreachable!("force() never returns a thunk"),
    }
    Ok(())
}

/// JSON number for a float: shortest representation that round-trips, with
/// ".0" kept on whole numbers (9.8, 1.0, 0.1, 1e+20), as Nix writes them.
fn json_float(f: f64) -> Result<String, String> {
    if !f.is_finite() {
        return Err(format!("builtins.toJSON: cannot convert {} to JSON", f));
    }
    let s = format!("{:?}", f);
    // Exponents are written with a sign and at least two digits (1e+20, 1.5e-07).
    Ok(match s.split_once('e') {
        Some((mantissa, exp)) => {
            let (sign, digits) = match exp.strip_prefix('-') {
                Some(d) => ('-', d),
                None => ('+', exp),
            };
            format!("{}e{}{:0>2}", mantissa, sign, digits)
        }
        None => s,
    })
}

fn json_escape(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}
