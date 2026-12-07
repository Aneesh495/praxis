// Praxis Execution Engine Tests: Evaluator

use praxis_core::evaluator::{eval_nix_source, Value};

#[test]
fn test_eval_arithmetic() {
    let res = eval_nix_source("10 + 20 * 3").expect("Eval failed");
    if let Value::Int(n) = res {
        assert_eq!(n, 70);
    } else {
        panic!("Expected integer 70");
    }
}

#[test]
fn test_eval_let_in() {
    let res = eval_nix_source("let x = 5; y = 10; in x * y").expect("Eval failed");
    if let Value::Int(n) = res {
        assert_eq!(n, 50);
    } else {
        panic!("Expected integer 50");
    }
}

#[test]
fn test_eval_higher_order_lambda() {
    let res = eval_nix_source("let f = x: y: x + y; in f 12 30").expect("Eval failed");
    if let Value::Int(n) = res {
        assert_eq!(n, 42);
    } else {
        panic!("Expected integer 42");
    }
}

#[test]
fn test_eval_attrset_update() {
    let res = eval_nix_source("let a = { x = 1; y = 2; }; b = { y = 99; z = 3; }; in a // b")
        .expect("Eval failed");
    if let Value::Attrs(attrs) = res {
        assert_eq!(attrs.len(), 3);
        if let Some(Value::Int(y_val)) = attrs.get("y") {
            assert_eq!(*y_val, 99);
        } else {
            panic!("Expected y = 99 in updated attrset");
        }
    } else {
        panic!("Expected attribute set");
    }
}

#[test]
fn test_eval_builtins() {
    let res = eval_nix_source(r#"builtins.stringLength "praxis""#).expect("Eval failed");
    if let Value::Int(len) = res {
        assert_eq!(len, 6);
    } else {
        panic!("Expected stringLength 6");
    }

    let res = eval_nix_source(r#"builtins.substring 0 4 "praxis""#).expect("Eval failed");
    if let Value::Str(sub) = res {
        assert_eq!(sub, "prax");
    } else {
        panic!("Expected substring 'prax'");
    }
}

#[test]
<<<<<<< HEAD
fn test_eval_nested_attr_paths() {
    let cases = [
        ("{ a.b = 1; }.a.b", 1),
        ("let s = { a.b = 1; a.c = 2; }; in s.a.b + s.a.c", 3),
        ("{ x.y.z = 4; x.w = 5; }.x.y.z", 4),
        ("rec { cfg.port = 80; out = cfg.port + 1; }.out", 81),
        ("let net.port = 22; in net.port", 22),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src).unwrap_or_else(|e| panic!("{}: {}", src, e)) {
            Value::Int(n) => assert_eq!(n, expected, "source: {}", src),
            other => panic!("{}: expected an int, got {}", src, other.to_string_repr()),
=======
fn test_eval_string_interpolation() {
    let cases = [
        (r#"let name = "world"; in "hello ${name}!""#, "hello world!"),
        (r#""port=${toString (8000 + 80)}""#, "port=8080"),
        (r#""a${"b${"c"}"}d""#, "abcd"),
        (r#"let s = { x = "q"; }; in "${s.x}-${if true then "}" else "{"}""#, "q-}"),
        (r#""\${literal}""#, "${literal}"),
        ("''tag ${builtins.toString 7} ''${raw}''", "tag 7 ${raw}"),
    ];
    for (src, expected) in cases {
        let val = eval_nix_source(src).unwrap_or_else(|e| panic!("{}: {}", src, e));
        match val {
            Value::Str(s) => assert_eq!(s, expected, "source: {}", src),
            other => panic!("{}: expected a string, got {}", src, other.to_string_repr()),
>>>>>>> origin/main
        }
    }
}

#[test]
<<<<<<< HEAD
fn test_eval_conflicting_attr_paths_are_rejected() {
    assert!(eval_nix_source("{ a = 1; a.b = 2; }").is_err());
    assert!(eval_nix_source("{ a.b = 1; a.b = 2; }").is_err());
    assert!(eval_nix_source("{ a = 1; a = 2; }").is_err());
=======
fn test_eval_interpolation_requires_string() {
    assert!(eval_nix_source(r#""${1}""#).is_err());
    assert!(eval_nix_source(r#""open ${ x""#).is_err());
>>>>>>> origin/main
}
