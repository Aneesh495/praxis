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
        }
    }
}

#[test]
fn test_eval_interpolation_requires_string() {
    assert!(eval_nix_source(r#""${1}""#).is_err());
    assert!(eval_nix_source(r#""open ${ x""#).is_err());
}

#[test]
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
        }
    }
}

#[test]
fn test_eval_conflicting_attr_paths_are_rejected() {
    assert!(eval_nix_source("{ a = 1; a.b = 2; }").is_err());
    assert!(eval_nix_source("{ a.b = 1; a.b = 2; }").is_err());
    assert!(eval_nix_source("{ a = 1; a = 2; }").is_err());
}

fn eval_str(src: &str) -> String {
    eval_nix_source(src)
        .unwrap_or_else(|e| panic!("eval of {:?} failed: {}", src, e))
        .to_string_repr()
}

#[test]
fn test_eval_logical_or_after_attr_select() {
    // `||` after an attribute selection is boolean OR, not a select default.
    let src = "let v = { a = false; }; in v.a || true";
    assert_eq!(eval_str(src), "true");

    let src = "let v = { a = true; }; in !v.a || !v.a";
    assert_eq!(eval_str(src), "false");

    let src = "let t = { check = x: x == 1; }; u = { check = x: x == 2; }; in t.check 2 || u.check 2";
    assert_eq!(eval_str(src), "true");
}

#[test]
fn test_eval_select_or_default() {
    let src = "let v = { b = 1; }; in v.a or 7";
    assert_eq!(eval_str(src), "7");

    let src = "let v = { a = 3; }; in v.a or 7";
    assert_eq!(eval_str(src), "3");

    let src = "let v = { }; d = { x = 5; }; in v.a.b or d.x";
    assert_eq!(eval_str(src), "5");

    let src = "let v = { a = false; }; in (v.a or true) || false";
    assert_eq!(eval_str(src), "false");
}

// Regression: the right-hand side of `?` was evaluated as an expression, so
// `{ a = 1; } ? a` failed with "Undefined variable: 'a'". It is an attribute
// path, as in Nix.
#[test]
fn test_eval_has_attr_operator() {
    let cases = [
        ("{ a = 1; } ? a", true),
        ("{ a = 1; } ? b", false),
        ("{ a = 1; } ? \"a\"", true),
        ("{ a.b = 1; } ? a.b", true),
        ("{ a.b = 1; } ? a.c", false),
        ("{ a = 1; } ? a.b", false),
        ("5 ? a", false),
        ("let a = \"b\"; s = { b = 1; }; in s ? a", false),
        ("let s = { x = 1; }; in s ? x && !(s ? y)", true),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(Value::Bool(b)) => assert_eq!(b, expected, "{}", src),
            other => panic!("{}: expected bool, got {:?}", src, other.map(|v| v.to_string_repr())),
        }
    }
}

// Regression: builtins received list elements as unevaluated thunks.
// concatStringsSep rejected any literal list ("list element is not a
// string") and toString printed "[ <THUNK> <THUNK> ]". toString also used
// the debug representation instead of Nix's coercion rules.
#[test]
fn test_eval_builtins_force_list_elements() {
    let cases = [
        ("builtins.concatStringsSep \",\" [ \"a\" \"b\" ]", "a,b"),
        ("let l = [ \"x\" ]; in builtins.concatStringsSep \"\" (l ++ [ \"y\" ])", "xy"),
        ("builtins.toString [ 1 2 ]", "1 2"),
        ("toString [ 1 [ \"a\" null ] true ]", "1 a  1"),
        ("toString true", "1"),
        ("toString false", ""),
        ("toString null", ""),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(Value::Str(s)) => assert_eq!(s, expected, "{}", src),
            other => panic!("{}: expected string, got {:?}", src, other.map(|v| v.to_string_repr())),
        }
    }
    assert!(eval_nix_source("toString { }").is_err(), "a set cannot be coerced");
    assert!(eval_nix_source("builtins.concatStringsSep \",\" [ \"a\" 1 ]").is_err());
}

// Regression: formal defaults were evaluated in the scope where the lambda
// was defined, so `{ a, b ? a * 2 }: ...` failed with "Undefined variable"
// (or silently picked up an outer `a`), and the `...` marker was ignored, so
// unexpected arguments were accepted.
#[test]
fn test_eval_formals_defaults_and_unexpected_args() {
    let cases = [
        ("let f = { a, b ? a * 2 }: a + b; in f { a = 3; }", 9),
        ("let a = 100; f = { a, b ? a }: b; in f { a = 1; }", 1),
        ("({ a ? b, b ? 2 }: a) { }", 2),
        ("({ a, b ? x.a }@x: b) { a = 5; }", 5),
        ("let x = 7; in ({ a ? x }: a) { }", 7),
        ("({ a, ... }: a) { a = 1; b = 2; }", 1),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(Value::Int(n)) => assert_eq!(n, expected, "{}", src),
            other => panic!("{}: expected int, got {:?}", src, other.map(|v| v.to_string_repr())),
        }
    }
    let err = eval_nix_source("({ a }: a) { a = 1; b = 2; }").err();
    assert!(
        err.as_deref().map_or(false, |e| e.contains("unexpected argument 'b'")),
        "got {:?}",
        err
    );
}

// Regression: only the suffix form `{ ... }@args:` parsed. The prefix form
// `args@{ ... }:`, which is just as common in Nix code, was a parse error
// ("Expected token CloseParen, found At").
#[test]
fn test_eval_prefix_at_pattern() {
    let cases = [
        ("(args@{ a, ... }: args.b) { a = 1; b = 2; }", 2),
        ("(args@{ a, b ? args.a }: b) { a = 4; }", 4),
        ("let f = x@{ y }: x.y + y; in f { y = 3; }", 6),
        ("({ a, ... }@args: args.b) { a = 1; b = 2; }", 2),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(Value::Int(n)) => assert_eq!(n, expected, "{}", src),
            other => panic!("{}: expected int, got {:?}", src, other.map(|v| v.to_string_repr())),
        }
    }
    assert!(eval_nix_source("(x@{ a } + 1)").is_err());
}

// Builtins that take a function (map, filter, foldl', genList, all, any,
// concatMap) were missing ("Attribute 'map' not found"). Expected values
// were taken from nix-instantiate --eval --strict.
#[test]
fn test_eval_higher_order_list_builtins() {
    let cases = [
        ("builtins.map (x: x * 2) [ 1 2 3 ]", "[ 2 4 6 ]"),
        ("builtins.filter (x: x > 1) [ 1 2 3 ]", "[ 2 3 ]"),
        ("builtins.foldl' (a: b: a + b) 0 [ 1 2 3 4 ]", "10"),
        ("builtins.foldl' (acc: s: acc + s) \"\" [ \"a\" \"b\" \"c\" ]", "\"abc\""),
        ("builtins.genList (i: i * i) 4", "[ 0 1 4 9 ]"),
        ("builtins.genList (i: i) 0", "[ ]"),
        ("builtins.all (x: x > 0) [ 1 2 3 ]", "true"),
        ("builtins.all (x: x > 1) [ 1 2 3 ]", "false"),
        ("builtins.any (x: x == 2) [ 1 2 3 ]", "true"),
        ("builtins.any (x: x == 9) [ ]", "false"),
        ("builtins.concatMap (x: [ x x ]) [ 1 2 ]", "[ 1 1 2 2 ]"),
        ("let inc = builtins.map (x: x + 1); in builtins.length (inc [ 1 2 3 ])", "3"),
        ("builtins.map builtins.toString [ 1 true null ]", "[ \"1\" \"1\" \"\" ]"),
        (
            "builtins.concatStringsSep \",\" (builtins.map (n: \"v\" + builtins.toString n) (builtins.genList (i: i) 3))",
            "\"v0,v1,v2\"",
        ),
        ("builtins.map ({ a, ... }: a) [ { a = 1; b = 2; } ]", "[ 1 ]"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in [
        "builtins.filter (x: x) [ true 1 ]",
        "builtins.genList (i: i) (-1)",
        "builtins.map (x: x) 5",
        "builtins.concatMap (x: x) [ 1 ]",
    ] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

#[test]
fn test_eval_elem_concat_lists_and_sort() {
    let cases = [
        ("builtins.elem 2 [ 1 2 3 ]", "true"),
        ("builtins.elem \"x\" [ \"a\" \"b\" ]", "false"),
        ("builtins.elem [ 1 ] [ [ 1 ] [ 2 ] ]", "true"),
        ("builtins.elem { a = 1; } [ { a = 1; } ]", "true"),
        ("builtins.elem 1 [ ]", "false"),
        ("builtins.concatLists [ [ 1 2 ] [ ] [ 3 ] ]", "[ 1 2 3 ]"),
        ("builtins.concatLists [ ]", "[ ]"),
        ("builtins.sort (a: b: a < b) [ 3 1 2 5 4 ]", "[ 1 2 3 4 5 ]"),
        ("builtins.sort (a: b: a > b) [ 3 1 2 ]", "[ 3 2 1 ]"),
        ("builtins.sort (a: b: a < b) [ \"b\" \"c\" \"a\" ]", "[ \"a\" \"b\" \"c\" ]"),
        // Stable: equal keys keep their input order, as in Nix.
        (
            "builtins.map (e: e.v) (builtins.sort (a: b: a.k < b.k) [ { k = 2; v = \"x\"; } { k = 1; v = \"y\"; } { k = 2; v = \"z\"; } { k = 1; v = \"w\"; } ])",
            "[ \"y\" \"w\" \"x\" \"z\" ]",
        ),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in [
        "builtins.elem 2 5",
        "builtins.concatLists [ [ 1 ] 2 ]",
        "builtins.sort (a: b: 1) [ 2 1 ]",
    ] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

#[test]
fn test_eval_attrset_builtins() {
    let cases = [
        ("builtins.listToAttrs [ { name = \"a\"; value = 1; } { name = \"b\"; value = 2; } ]", "{ a = 1; b = 2; }"),
        // First occurrence of a name wins, as in Nix.
        ("builtins.listToAttrs [ { name = \"a\"; value = 1; } { name = \"a\"; value = 2; } ]", "{ a = 1; }"),
        // Values are not forced while building the set.
        ("(builtins.listToAttrs [ { name = \"x\"; value = throw \"lazy\"; } { name = \"y\"; value = 3; } ]).y", "3"),
        (
            "builtins.listToAttrs (builtins.map (n: { name = n; value = builtins.stringLength n; }) [ \"ab\" \"cde\" ])",
            "{ ab = 2; cde = 3; }",
        ),
        ("builtins.mapAttrs (n: v: v * 10) { a = 1; b = 2; }", "{ a = 10; b = 20; }"),
        ("builtins.mapAttrs (n: v: n + \"=\" + v) { x = \"1\"; y = \"2\"; }", "{ x = \"x=1\"; y = \"y=2\"; }"),
        ("builtins.removeAttrs { a = 1; b = 2; c = 3; } [ \"a\" \"c\" ]", "{ b = 2; }"),
        ("builtins.removeAttrs { a = 1; } [ \"zzz\" ]", "{ a = 1; }"),
        (
            "builtins.attrNames (builtins.removeAttrs (builtins.mapAttrs (n: v: v + 1) { a = 1; b = 2; }) [ \"b\" ])",
            "[ \"a\" ]",
        ),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in [
        "builtins.listToAttrs [ { name = 1; value = 2; } ]",
        "builtins.listToAttrs [ { value = 2; } ]",
        "builtins.listToAttrs [ 5 ]",
        "builtins.mapAttrs (n: v: v) [ 1 ]",
        "builtins.removeAttrs { a = 1; } [ 1 ]",
        "builtins.removeAttrs [ ] [ \"a\" ]",
    ] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

#[test]
fn test_import_resolves_paths_from_the_importing_file() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("praxis-import-{}", std::process::id()));
    let sub = root.join("sub");
    fs::create_dir_all(&sub).unwrap();
    // a.nix imports sub/b.nix, which imports ../c.nix relative to itself.
    fs::write(root.join("a.nix"), "{ x = import ./sub/b.nix; p = ./sub/b.nix; }").unwrap();
    fs::write(sub.join("b.nix"), "import ../c.nix 5").unwrap();
    fs::write(root.join("c.nix"), "n: n * 2").unwrap();
    fs::write(sub.join("default.nix"), "{ v = \"dir\"; }").unwrap();

    let a = praxis_core::eval_nix_file(&root.join("a.nix")).expect("eval a.nix");
    let expected_p = sub.join("b.nix");
    assert_eq!(
        a.to_string_repr(),
        format!("{{ p = \"{}\"; x = 10; }}", expected_p.display())
    );

    let r = root.display();
    let cases = [
        (format!("(import \"{}/a.nix\").x", r), "10".to_string()),
        (format!("(import \"{}/sub\").v", r), "\"dir\"".to_string()),
        (format!("builtins.import \"{}/c.nix\" 21", r), "42".to_string()),
        (format!("let f = import; in f \"{}/c.nix\" 4", r), "8".to_string()),
    ];
    for (src, expected) in &cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(&v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    assert!(eval_nix_source(&format!("import \"{}/missing.nix\"", r)).is_err());
    assert!(eval_nix_source("import 5").is_err());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_eval_dynamic_attribute_names() {
    let cases = [
        ("let m = { a = 1; }; c = \"a\"; in m.${c}", "1"),
        ("let c = \"a\"; in { a = 1; }.\"${c}\"", "1"),
        ("let c = \"a\"; in { ${c} = 2; }", "{ a = 2; }"),
        ("let c = \"a\"; in { \"${c}x\" = 2; }", "{ ax = 2; }"),
        ("let k = \"b\"; in { a.${k} = 1; a.c = 2; }", "{ a = { b = 1; c = 2; }; }"),
        ("let c = \"a\"; in { a = 1; } ? ${c}", "true"),
        ("let c = \"z\"; in { a = 1; } ? ${c}", "false"),
        ("let c = \"z\"; in { a = 1; }.${c} or 7", "7"),
        ("{ ${null} = 1; b = 2; }", "{ b = 2; }"),
        (
            "builtins.foldl' (acc: n: acc // { ${n} = builtins.stringLength n; }) { } [ \"x\" \"yy\" ]",
            "{ x = 1; yy = 2; }",
        ),
        ("let ${\"a\"} = 1; in a", "1"),
        ("rec { a = \"x\"; ${a} = 1; }", "{ a = \"x\"; x = 1; }"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in [
        "{ ${1} = 2; }",
        "{ a = 1; }.${null}",
        "let c = \"a\"; in let ${c} = 1; in a",
        "rec { a = \"x\"; ${a} = 1; b = x; }",
        "{ ${\"a\"} = 1; a = 2; }",
    ] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

// builtins.genericClosure was missing. Expected values were taken from
// nix-instantiate --eval --strict.
#[test]
fn test_eval_generic_closure() {
    let cases = [
        (
            "builtins.genericClosure { startSet = [ { key = 1; } ]; operator = x: if x.key < 5 then [ { key = x.key + 1; } ] else [ ]; }",
            "[ { key = 1; } { key = 2; } { key = 3; } { key = 4; } { key = 5; } ]",
        ),
        (
            "builtins.map (x: x.key) (builtins.genericClosure { startSet = [ { key = 1; } { key = 2; } ]; operator = x: if x.key < 4 then [ { key = x.key * 2; } { key = x.key + 2; } ] else [ ]; })",
            "[ 1 2 3 4 6 5 ]",
        ),
        (
            "builtins.map (x: x.key) (builtins.genericClosure { startSet = [ { key = \"a\"; } ]; operator = x: [ { key = \"a\"; } ]; })",
            "[ \"a\" ]",
        ),
        ("builtins.length (builtins.genericClosure { startSet = [ ]; operator = x: [ ]; })", "0"),
        (
            "builtins.map (x: x.v) (builtins.genericClosure { startSet = [ { key = 3; v = 1; } { key = 3; v = 2; } ]; operator = x: [ ]; })",
            "[ 1 ]",
        ),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in [
        "builtins.genericClosure { startSet = [ { a = 1; } ]; operator = x: [ ]; }",
        "builtins.genericClosure { operator = x: [ ]; }",
        "builtins.genericClosure { startSet = [ { key = 1; } ]; operator = x: 5; }",
    ] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

// Absolute path literals (/etc/foo) failed with "Unexpected token in
// expression: Divide". Paths are represented as strings, like relative ones.
// Division, `//` and comments must keep lexing as operators.
#[test]
fn test_eval_absolute_path_literals() {
    let cases = [
        ("/etc/foo", "\"/etc/foo\""),
        ("[ /a/b /c ]", "[ \"/a/b\" \"/c\" ]"),
        ("builtins.length [ /a/b.c-d_e ]", "1"),
        ("6 / 2", "3"),
        ("let a = 8; in a / 2", "4"),
        ("{ a = 1; } // { b = 2; }", "{ a = 1; b = 2; }"),
        ("/* c */ 3", "3"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
}

// builtins.replaceStrings was missing (and lib/shell_gen.nix uses it to
// escape single quotes). Expected values were taken from
// nix-instantiate --eval --strict.
#[test]
fn test_eval_replace_strings() {
    let cases = [
        (r#"builtins.replaceStrings ["a"] ["b"] "banana""#, r#""bbnbnb""#),
        (r#"builtins.replaceStrings ["a" "b"] ["b" "c"] "ab""#, r#""bc""#),
        (r#"builtins.replaceStrings [""] ["-"] "ab""#, r#""-a-b-""#),
        (r#"builtins.replaceStrings ["" "a"] ["-" "+"] "ab""#, r#""-a-b-""#),
        (r#"builtins.replaceStrings ["a" ""] ["+" "-"] "ab""#, r#""+-b-""#),
        (r#"builtins.replaceStrings [""] ["-"] """#, r#""-""#),
        (r#"builtins.replaceStrings ["a"] [""] "banana""#, r#""bnn""#),
        (r#"builtins.replaceStrings ["ab" "a"] ["x" "y"] "ab""#, r#""x""#),
        (r#"builtins.replaceStrings ["a" "ab"] ["y" "x"] "ab""#, r#""yb""#),
        (r#"builtins.replaceStrings [] [] "abc""#, r#""abc""#),
        (r#"builtins.replaceStrings ["foo" "bar"] ["bar" "foo"] "foobar""#, r#""barfoo""#),
        (r#"let f = builtins.replaceStrings ["x"]; in f ["y"] "xyx""#, r#""yyy""#),
        // A replacement that is never used is not type-checked.
        (r#"builtins.replaceStrings ["a"] [1] "b""#, r#""b""#),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in [
        r#"builtins.replaceStrings ["a"] [1] "a""#,
        r#"builtins.replaceStrings [1] ["b"] "a""#,
        r#"builtins.replaceStrings ["a"] ["b" "c"] "a""#,
        r#"builtins.replaceStrings { } ["b"] "a""#,
        r#"builtins.replaceStrings ["a"] ["b"] 5"#,
    ] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

// &&, || and -> evaluated both operands eagerly, so a guarded expression such
// as `false && (builtins.head 1 == 1)` failed instead of short-circuiting.
// Expected values were taken from nix-instantiate --eval --strict.
#[test]
fn test_eval_short_circuit_boolean_operators() {
    let cases = [
        ("false && (builtins.head 1 == 1)", "false"),
        ("true || (builtins.head 1 == 1)", "true"),
        ("false -> (builtins.head 1 == 1)", "true"),
        ("false && 1", "false"),
        ("true || 1", "true"),
        ("false -> 1", "true"),
        ("true && false", "false"),
        ("false || true", "true"),
        ("true -> false", "false"),
        ("false -> true", "true"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in ["1 && true", "true && 1", "1 || true", "false || 1", "true -> 1"] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

// builtins.toJSON was missing, so lib/toml.nix could not quote string values.
// Expected values are the JSON text itself; they were taken from
// nix-instantiate --eval --strict (compared after decoding its string repr).
#[test]
fn test_eval_to_json() {
    let cases = [
        ("builtins.toJSON 1", "1"),
        ("builtins.toJSON (-5)", "-5"),
        ("builtins.toJSON true", "true"),
        ("builtins.toJSON null", "null"),
        (r#"builtins.toJSON """#, r#""""#),
        ("builtins.toJSON []", "[]"),
        ("builtins.toJSON { }", "{}"),
        (
            r#"builtins.toJSON { b = 1; a = [ 1 "x\"y" true null ]; }"#,
            r#"{"a":[1,"x\"y",true,null],"b":1}"#,
        ),
        (r#"builtins.toJSON "tab\there\nnewline\\end""#, r#""tab\there\nnewline\\end""#),
        (r#"builtins.toJSON [ { a = null; } ]"#, r#"[{"a":null}]"#),
        (r#"builtins.toJSON { z = { y = [ ]; }; a = false; }"#, r#"{"a":false,"z":{"y":[]}}"#),
        (r#"builtins.toJSON "é""#, r#""é""#),
    ];
    for (src, expected_json) in cases {
        match eval_nix_source(src) {
            Ok(Value::Str(json)) => assert_eq!(json, expected_json, "{}", src),
            Ok(other) => panic!("{}: expected a string, got {}", src, other.to_string_repr()),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in ["builtins.toJSON (x: x)", "builtins.toJSON { a = x: x; }"] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

// Nix binds map, removeAttrs, isNull, throw, abort, baseNameOf and dirOf in
// the global scope; praxis only had toString and import, so lib code using a
// bare `throw` failed with "Undefined variable". Expected values are from
// nix-instantiate --eval --strict.
#[test]
fn test_eval_global_builtins() {
    let cases = [
        ("map (x: x + 1) [ 1 2 ]", "[ 2 3 ]"),
        (r#"removeAttrs { a = 1; b = 2; } [ "a" ]"#, "{ b = 2; }"),
        ("isNull null", "true"),
        ("isNull 0", "false"),
        ("builtins.isNull null", "true"),
        (r#"baseNameOf "/a/b.nix""#, r#""b.nix""#),
        (r#"baseNameOf "/a/b/""#, r#""b""#),
        (r#"baseNameOf """#, r#""""#),
        (r#"dirOf "/a/b.nix""#, r#""/a""#),
        (r#"dirOf "a/b/""#, r#""a/b""#),
        (r#"dirOf "b""#, r#"".""#),
        (r#"dirOf "/a""#, r#""/""#),
        (r#"(x: if x then 1 else throw "bad") true"#, "1"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    let err = eval_nix_source(r#"throw "boom""#).err().expect("should fail");
    assert_eq!(err, "throw: boom");
    let err = eval_nix_source(r#"builtins.throw "boom""#).err().expect("should fail");
    assert_eq!(err, "throw: boom");
    let err = eval_nix_source(r#"abort "boom""#).err().expect("should fail");
    assert_eq!(err, "evaluation aborted with the following error message: 'boom'");
}

// builtins.seq and builtins.deepSeq were missing, so lib/modules.nix
// (evalModules forces its assertion check with seq) could not evaluate.
// Expected values are from nix-instantiate --eval --strict.
#[test]
fn test_eval_seq_deep_seq() {
    let cases = [
        ("builtins.seq 1 2", "2"),
        (r#"builtins.seq [ (throw "lazy") ] 2"#, "2"),
        (r#"builtins.seq { a = throw "lazy"; } 2"#, "2"),
        ("builtins.deepSeq [ 1 { a = 2; } ] 3", "3"),
        (r#"builtins.seq (x: x) "ok""#, r#""ok""#),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for (src, msg) in [
        (r#"builtins.seq (throw "forced") 2"#, "throw: forced"),
        (r#"builtins.deepSeq [ (throw "deep") ] 2"#, "throw: deep"),
        (r#"builtins.deepSeq { a = { b = throw "deep"; }; } 2"#, "throw: deep"),
    ] {
        assert_eq!(eval_nix_source(src).err().as_deref(), Some(msg), "{}", src);
    }
}

// builtins.tryEval was missing, so tests/nix/test_modules.nix could not
// check that bad option values are rejected. Expected values are from
// nix-instantiate --eval --strict.
#[test]
fn test_eval_try_eval() {
    let cases = [
        ("builtins.tryEval 1", "{ success = true; value = 1; }"),
        (r#"builtins.tryEval (throw "x")"#, "{ success = false; value = false; }"),
        ("builtins.tryEval (assert false; 1)", "{ success = false; value = false; }"),
        (r#"(builtins.tryEval { a = throw "lazy"; }).success"#, "true"),
        // A thunk that threw must throw again when forced a second time.
        (
            r#"let x = throw "again"; in [ (builtins.tryEval x).success (builtins.tryEval x).success ]"#,
            "[ false false ]",
        ),
        (
            r#"builtins.map (v: (builtins.tryEval (if v > 1 then throw "big" else v)).success) [ 1 2 ]"#,
            "[ true false ]",
        ),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    // Only throw and assert are catchable; abort and other errors propagate.
    for src in [
        r#"builtins.tryEval [ (throw "lazy") ]"#,
        r#"builtins.tryEval (abort "fatal")"#,
        r#"builtins.tryEval (1 + "a")"#,
        "builtins.tryEval ({ }.missing)",
    ] {
        assert!(eval_nix_source(src).is_err(), "{} should fail", src);
    }
}

// builtins.match was missing, so six pure Nix suites (cgroup, database,
// semver, systemd, toml, yaml) and lib/semver.nix could not run under praxis.
// Expected values are from nix-instantiate --eval --strict.
#[test]
fn test_eval_match() {
    let cases = [
        (r#"builtins.match "ab" "abc""#, "null"),
        (r#"builtins.match "a(b)c" "abc""#, r#"[ "b" ]"#),
        (r#"builtins.match "(a)|(b)" "b""#, r#"[ null "b" ]"#),
        (r#"builtins.match "(a*)(a*)" "aaa""#, r#"[ "aaa" "" ]"#),
        (r#"builtins.match "(a|ab)(c|bcd)(d*)" "abcd""#, r#"[ "a" "bcd" "" ]"#),
        (r#"builtins.match ".*=$" "key=v""#, "null"),
        (r#"builtins.match "[ 	]*(.*[^ 	])?[ 	]*" "  1.2.3  ""#, r#"[ "1.2.3" ]"#),
        (r#"builtins.match "[ 	]*(.*[^ 	])?[ 	]*" "   ""#, "[ null ]"),
        (r#"builtins.match "([0-9]+)\\.([0-9]+)\\.([0-9]+)" "10.2.33""#, r#"[ "10" "2" "33" ]"#),
        (r#"builtins.match "[[:alpha:]]+[[:digit:]]{2,3}" "abc1234""#, "null"),
        (r#"builtins.match "x(y)?z" "xz""#, "[ null ]"),
        (r#"builtins.match "((a)|b)+" "ab""#, r#"[ "b" "a" ]"#),
        (r#"builtins.match "(a+)+b" "aaab""#, r#"[ "aaa" ]"#),
        (r#"builtins.match "(a)(b)?" "a""#, r#"[ "a" null ]"#),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    // Patterns that match without groups give an empty list.
    for src in [
        r#"builtins.match "[[:alpha:]]+[[:digit:]]{2,3}" "abc123""#,
        r#"builtins.match "a{2,}" "aaaa""#,
        r#"builtins.match "[^a-c]+" "def""#,
        r#"builtins.match "[]a]+" "]a]""#,
        r#"builtins.match "[a-]+" "a-a""#,
        r#"builtins.match ".*[[]server[]].*" "x\n[server]\ny""#,
        r#"builtins.match "^abc$" "abc""#,
        r#"builtins.match "a|" """#,
    ] {
        match eval_nix_source(src) {
            Ok(Value::List(items)) => assert!(items.is_empty(), "{}", src),
            Ok(v) => panic!("{}: expected [ ], got {}", src, v.to_string_repr()),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in [
        r#"builtins.match "a{" "a""#,
        r#"builtins.match "(" "a""#,
        r#"builtins.match "*a" "a""#,
        r#"builtins.match "[a" "a""#,
        r#"builtins.match 1 "a""#,
        r#"builtins.match "a" 1"#,
    ] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

// Matching recurses per atom; it runs on a large-stack worker thread so long
// inputs work, and inputs past the backtracking limit fail cleanly.
#[test]
fn test_eval_match_long_input() {
    let src = r#"let s = builtins.concatStringsSep "" (builtins.genList (i: "ab") 50000); in builtins.match "(ab)*" s"#;
    assert_eq!(eval_nix_source(src).ok().map(|v| v.to_string_repr()).as_deref(), Some(r#"[ "ab" ]"#));
    let src = r#"let s = builtins.concatStringsSep "" (builtins.genList (i: "ab") 300000); in builtins.match "(ab)*" s"#;
    let err = eval_nix_source(src).err().expect("should hit the backtracking limit");
    assert!(err.contains("backtracking limit"), "{}", err);
}

// Float literals were not parsed (9.8 was read as 9 followed by a selection
// of attribute 8), so tests/nix/test_cve.nix (cvss = 9.8) could not run.
// Expected values are from nix-instantiate --eval --strict.
#[test]
fn test_eval_floats() {
    let cases = [
        ("9.8", "9.8"),
        ("1.0", "1"),
        ("2.5e3", "2500"),
        ("1.5e-7", "1.5e-07"),
        ("123456789.0", "1.23457e+08"),
        ("123456.0", "123456"),
        ("0.1 + 0.2", "0.3"),
        ("3.14159265358979", "3.14159"),
        ("1 + 0.5", "1.5"),
        ("2 * 1.5", "3"),
        ("1 / 2.0", "0.5"),
        ("7 / 2", "3"),
        ("(-1.5)", "-1.5"),
        ("(-0.0)", "0"),
        ("1 == 1.0", "true"),
        ("1.5 < 2", "true"),
        ("2 > 1.5", "true"),
        ("1.5 <= 1.5", "true"),
        ("builtins.typeOf 1.5", r#""float""#),
        ("builtins.isFloat 1.5", "true"),
        ("builtins.isFloat 1", "false"),
        ("builtins.isInt 1.0", "false"),
        ("toString 1.5", r#""1.500000""#),
        ("builtins.toJSON 9.8", r#""9.8""#),
        ("builtins.toJSON 1.0", r#""1.0""#),
        ("builtins.toJSON [ 1.5 2 ]", r#""[1.5,2]""#),
        ("builtins.toJSON 1.0e20", r#""1e+20""#),
        ("builtins.toJSON 1.5e-7", r#""1.5e-07""#),
        ("{ cvss = 9.8; }.cvss >= 9.0", "true"),
        ("builtins.sort (a: b: a < b) [ 2.5 1 1.5 ]", "[ 1 1.5 2.5 ]"),
        ("builtins.elem 1.0 [ 1 ]", "true"),
        ("{ a.b = 1; }.a.b", "1"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    // Like Nix: no float + string, and floats are not interpolated.
    for bad in [r#"1.5 + "a""#, r#""x${1.5}""#, "1.0 / 0"] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

#[test]
fn test_eval_value_printing() {
    // Expected strings are nix-instantiate --eval --strict output.
    let cases: &[(&str, &str)] = &[
        ("[ ]", "[ ]"),
        ("{ }", "{ }"),
        ("{ a = [ ]; b = { }; }", "{ a = [ ]; b = { }; }"),
        (r#""a\"b""#, r#""a\"b""#),
        (r#""back\\slash""#, r#""back\\slash""#),
        (r#""x\ny\tz\rw""#, r#""x\ny\tz\rw""#),
        (r#""\${x}""#, r#""\${x}""#),
        (r#""$x a$b{c $$""#, r#""$x a$b{c $$""#),
        (r#"{ "a b" = 1; x-y = 2; "1a" = 3; _u = 4; "a'" = 5; "" = 6; }"#, r#"{ "" = 6; "1a" = 3; _u = 4; "a b" = 1; a' = 5; x-y = 2; }"#),
        (r#"{ "if" = 1; "or" = 2; "true" = 3; "inherit" = 4; }"#, r#"{ "if" = 1; "inherit" = 4; or = 2; true = 3; }"#),
        (r#"{ "x\"y" = [ "q\n" ]; }"#, r#"{ "x\"y" = [ "q\n" ]; }"#),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), *expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
}

// Integer arithmetic that leaves the 64-bit range is an error in Nix; praxis
// used to wrap around silently, and i64::MIN / -1 panicked the evaluator.
// Expected messages are from nix-instantiate --eval --strict.
#[test]
fn test_eval_integer_overflow() {
    let errors = [
        ("9223372036854775807 + 1", "integer overflow in adding 9223372036854775807 + 1"),
        ("(-9223372036854775807) - 2", "integer overflow in subtracting -9223372036854775807 - 2"),
        ("4611686018427387904 * 2", "integer overflow in multiplying 4611686018427387904 * 2"),
        ("(-9223372036854775807 - 1) / (-1)", "integer overflow in dividing -9223372036854775808 / -1"),
        ("let m = -9223372036854775807 - 1; in -m", "integer overflow in subtracting 0 - -9223372036854775808"),
    ];
    for (src, expected) in errors {
        match eval_nix_source(src) {
            Err(e) => assert!(e.contains(expected), "{}: unexpected error {}", src, e),
            Ok(v) => panic!("{}: expected an overflow error, got {}", src, v.to_string_repr()),
        }
    }
    let values = [
        ("9223372036854775807 + 0", "9223372036854775807"),
        ("(-9223372036854775807 - 1) + 1", "-9223372036854775807"),
        ("-(-9223372036854775807)", "9223372036854775807"),
        ("(-7) / 2", "-3"),
        ("9223372036854775807 + 1.0", "9.22337e+18"),
    ];
    for (src, expected) in values {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    assert!(eval_nix_source("1 / 0").is_err());
}

// Arithmetic, comparison and bitwise builtins. Expected values are from
// nix-instantiate --eval --strict.
#[test]
fn test_eval_arithmetic_builtins() {
    let cases = [
        ("builtins.add 1 2", "3"),
        ("builtins.add 1 0.5", "1.5"),
        ("builtins.sub 1 2.5", "-1.5"),
        ("builtins.mul 2.5 2", "5"),
        ("builtins.div 7 2", "3"),
        ("builtins.div (-7) 2", "-3"),
        ("builtins.div 7.0 2", "3.5"),
        ("builtins.lessThan 1 1.5", "true"),
        ("builtins.lessThan \"b\" \"a\"", "false"),
        ("builtins.bitAnd 12 10", "8"),
        ("builtins.bitOr 12 10", "14"),
        ("builtins.bitXor 12 10", "6"),
        ("builtins.bitAnd (-1) 5", "5"),
        ("builtins.sort builtins.lessThan [ 3 1 2 ]", "[ 1 2 3 ]"),
        ("builtins.foldl' builtins.add 0 [ 1 2 3 4 ]", "10"),
        ("map (builtins.mul 2) [ 1 2 3 ]", "[ 2 4 6 ]"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in [
        "builtins.div 1 0",
        "builtins.add 9223372036854775807 1",
        "builtins.add \"a\" \"b\"",
        "builtins.lessThan 1 \"a\"",
        "builtins.bitAnd 1.0 1",
    ] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

// getAttr, catAttrs, intersectAttrs and functionArgs. Expected values are
// from nix-instantiate --eval --strict.
#[test]
fn test_eval_attr_builtins() {
    let cases = [
        (r#"builtins.getAttr "a" { a = 1; b = 2; }"#, "1"),
        (r#"builtins.getAttr ("a" + "b") { ab = [ 1 ]; }"#, "[ 1 ]"),
        (r#"builtins.getAttr "y" { x = throw "lazy"; y = 1; }"#, "1"),
        (r#"builtins.catAttrs "a" [ { a = 1; } { b = 0; } { a = 2; } ]"#, "[ 1 2 ]"),
        (r#"builtins.length (builtins.catAttrs "a" [ { a = throw "lazy"; } ])"#, "1"),
        (r#"builtins.intersectAttrs { a = 0; b = 0; } { b = 2; c = 3; a = 1; }"#, "{ a = 1; b = 2; }"),
        (r#"builtins.attrNames (builtins.intersectAttrs { x = throw "names only"; } { x = 1; })"#, r#"[ "x" ]"#),
        ("builtins.functionArgs ({ a, b ? 1, ... }: a)", "{ a = false; b = true; }"),
        ("builtins.functionArgs (args@{ pkgs, lib ? null }: 1)", "{ lib = true; pkgs = false; }"),
        ("builtins.functionArgs (x: x)", "{ }"),
        ("builtins.functionArgs builtins.map", "{ }"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in [
        r#"builtins.getAttr "z" { a = 1; }"#,
        "builtins.getAttr 1 { }",
        r#"builtins.catAttrs "a" [ 1 ]"#,
        "builtins.functionArgs 1",
    ] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

// partition and groupBy. Expected values are from
// nix-instantiate --eval --strict.
#[test]
fn test_eval_partition_group_by() {
    let cases = [
        ("builtins.partition (x: x > 2) [ 1 3 2 4 ]", "{ right = [ 3 4 ]; wrong = [ 1 2 ]; }"),
        ("builtins.partition (x: true) [ ]", "{ right = [ ]; wrong = [ ]; }"),
        (
            r#"builtins.groupBy (s: builtins.substring 0 1 s) [ "apple" "avocado" "banana" "cherry" "blueberry" ]"#,
            r#"{ a = [ "apple" "avocado" ]; b = [ "banana" "blueberry" ]; c = [ "cherry" ]; }"#,
        ),
        (
            r#"builtins.groupBy (x: x.k) [ { k = "b"; v = 1; } { k = "a"; v = 2; } { k = "b"; v = 3; } ]"#,
            r#"{ a = [ { k = "a"; v = 2; } ]; b = [ { k = "b"; v = 1; } { k = "b"; v = 3; } ]; }"#,
        ),
        ("builtins.groupBy (x: x) [ ]", "{ }"),
        (r#"builtins.length (builtins.groupBy (x: "a") [ (throw "lazy") ]).a"#, "1"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in [
        r#"builtins.length (builtins.partition (x: true) [ (throw "lazy") ]).right"#,
        "builtins.partition (x: 1) [ 1 ]",
        "builtins.partition (x: x > 2) 1",
        "builtins.groupBy (x: 1) [ 1 ]",
    ] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

// Lists are ordered lexicographically by <, <=, >, >= and builtins.lessThan,
// as in Nix 2.26. Expected values are from nix-instantiate --eval --strict.
#[test]
fn test_eval_list_ordering() {
    let cases = [
        ("[ 1 2 ] < [ 1 3 ]", "true"),
        ("[ 1 3 ] < [ 1 2 ]", "false"),
        ("[ 1 ] < [ 1 2 ]", "true"),
        ("[ ] < [ ]", "false"),
        ("[ [ 1 ] ] < [ [ 2 ] ]", "true"),
        ("[ 1 2.5 ] < [ 1 3 ]", "true"),
        ("[ 1 (x: x) ] < [ 2 (x: x) ]", "true"),
        (r#"[ 1 (throw "lazy") ] < [ 2 (throw "lazy") ]"#, "true"),
        ("[ 1 2 ] <= [ 1 2 ]", "true"),
        ("[ 1 2 ] > [ 1 ]", "true"),
        ("[ 2 ] >= [ 1 5 ]", "true"),
        ("builtins.lessThan [ 1 ] [ 2 ]", "true"),
        ("builtins.sort builtins.lessThan [ [ 2 1 ] [ 1 5 ] [ 1 ] ]", "[ [ 1 ] [ 1 5 ] [ 2 1 ] ]"),
        ("2 <= 2", "true"),
        ("1.5 >= 2", "false"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in ["[ (x: x) ] < [ (x: x) ]", r#"[ 1 ] < [ "a" ]"#, "null < null", "{ } < { }", r#"1 < "a""#] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

// builtins.split. Expected values are from nix-instantiate --eval --strict,
// including its leftmost-longest matching and empty-match stepping.
#[test]
fn test_eval_split() {
    let cases = [
        (r#"builtins.split "(a)b" "abc""#, r#"[ "" [ "a" ] "c" ]"#),
        (r#"builtins.split "(a)|(c)" "abc""#, r#"[ "" [ "a" null ] "b" [ null "c" ] "" ]"#),
        (r#"builtins.split "," "a,b,,c""#, r#"[ "a" [ ] "b" [ ] "" [ ] "c" ]"#),
        (r#"builtins.split "x" """#, r#"[ "" ]"#),
        (r#"builtins.split "a*" "bab""#, r#"[ "" [ ] "b" [ ] "" [ ] "b" [ ] "" ]"#),
        (r#"builtins.split "" "ab""#, r#"[ "" [ ] "a" [ ] "b" [ ] "" ]"#),
        (r#"builtins.split "a|ab" "xabx""#, r#"[ "x" [ ] "x" ]"#),
        (r#"builtins.split "^a" "aaa""#, r#"[ "" [ ] "aa" ]"#),
        (r#"builtins.split "(x)?y" "yxy""#, r#"[ "" [ null ] "" [ "x" ] "" ]"#),
        (r#"builtins.split "(b)*" "abbc""#, r#"[ "" [ null ] "a" [ "b" ] "" [ null ] "c" [ null ] "" ]"#),
        (r#"builtins.filter builtins.isString (builtins.split "\\." "1.2.3")"#, r#"[ "1" "2" "3" ]"#),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in [r#"builtins.split "(" "a""#, r#"builtins.split 1 "a""#] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
    // A long input splits without hitting the backtracking limit.
    let long = r#"builtins.length (builtins.split "," (builtins.concatStringsSep "," (builtins.genList (i: "ab") 20000)))"#;
    assert_eq!(eval_nix_source(long).ok().map(|v| v.to_string_repr()).as_deref(), Some("39999"));
}

// builtins.substring bounds, checked against nix-instantiate: a negative
// length means "to the end", and a negative start is an error.
#[test]
fn test_eval_substring_bounds() {
    let cases = [
        (r#"builtins.substring 1 (-1) "abc""#, r#""bc""#),
        (r#"builtins.substring 0 (-5) "abc""#, r#""abc""#),
        (r#"builtins.substring 2 (-9223372036854775807) "abcd""#, r#""cd""#),
        (r#"builtins.substring 1 (-1) """#, r#""""#),
        (r#"builtins.substring 1 0 "abc""#, r#""""#),
        (r#"builtins.substring 5 2 "abc""#, r#""""#),
        (r#"builtins.substring 1 2 "abcd""#, r#""bc""#),
        (r#"builtins.substring 0 9223372036854775807 "abc""#, r#""abc""#),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in [r#"builtins.substring (-1) 2 "abc""#, r#"builtins.substring (-1) 0 "abc""#] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

// builtins.fromJSON. Expected values are from nix-instantiate --eval --strict.
#[test]
fn test_eval_from_json() {
    let cases = [
        (r#"builtins.fromJSON "{\"a\": [1, 2.5, true, null, \"x\"]}""#, r#"{ a = [ 1 2.5 true null "x" ]; }"#),
        (r#"builtins.fromJSON " [ 1 , 2 ] ""#, "[ 1 2 ]"),
        (r#"builtins.fromJSON "{\"b\":1,\"a\":{\"c\":[]}}""#, "{ a = { c = [ ]; }; b = 1; }"),
        (r#"builtins.fromJSON "{\"a\":1,\"a\":2}""#, "{ a = 2; }"),
        (r#"builtins.fromJSON "{}""#, "{ }"),
        (r#"builtins.fromJSON "null""#, "null"),
        (r#"builtins.fromJSON "1e3""#, "1000"),
        (r#"builtins.typeOf (builtins.fromJSON "1e3")"#, r#""float""#),
        (r#"builtins.fromJSON "1.5E-2""#, "0.015"),
        (r#"builtins.fromJSON "-0""#, "0"),
        (r#"builtins.fromJSON "9223372036854775807""#, "9223372036854775807"),
        (r#"builtins.fromJSON "18446744073709551616""#, "1.84467e+19"),
        (r#"builtins.fromJSON "-9223372036854775809""#, "-9.22337e+18"),
        (r#"builtins.fromJSON "\"\\u00e9\\n\\/\"""#, "\"\u{e9}\\n/\""),
        (r#"builtins.fromJSON "\"\\ud83d\\ude00x\"""#, "\"\u{1F600}x\""),
        (r#"builtins.fromJSON "{\"a b\":2}""#, r#"{ "a b" = 2; }"#),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    let bad = [
        "01", "1.", ".5", "+1", "-", "2.5e", "[1,]", "{\"a\" 1}", "nul", "true false", "",
        "\"\\x\"", "\"\\ud800\"", "\"\\u00\"", "\"\\u0000\"", "1e400", "9223372036854775808",
    ];
    for doc in bad {
        let src = format!("builtins.fromJSON {:?}", doc);
        assert!(eval_nix_source(&src).is_err(), "{} should fail", src);
    }
    // A raw control character inside a JSON string is rejected too.
    assert!(eval_nix_source("builtins.fromJSON \"\\\"a\tb\\\"\"").is_err());
    // Deep nesting parses without overflowing the stack.
    let deep = format!("builtins.length (builtins.fromJSON \"{}{}\")", "[".repeat(1000), "]".repeat(1000));
    assert_eq!(eval_nix_source(&deep).map(|v| v.to_string_repr()), Ok("1".to_string()));
}

// builtins.zipAttrsWith. Expected values are from nix-instantiate --eval --strict.
#[test]
fn test_eval_zip_attrs_with() {
    let cases = [
        ("builtins.zipAttrsWith (n: v: v) [ { a = 1; } { a = 2; b = 3; } ]", "{ a = [ 1 2 ]; b = [ 3 ]; }"),
        ("builtins.zipAttrsWith (n: v: n) [ { b = 1; } { a = 2; } ]", r#"{ a = "a"; b = "b"; }"#),
        ("builtins.zipAttrsWith (n: v: builtins.length v) [ { a = 1; b = 2; } { a = 3; } { a = 4; c = 5; } ]", "{ a = 3; b = 1; c = 1; }"),
        ("builtins.zipAttrsWith (n: v: v) [ ]", "{ }"),
        ("builtins.zipAttrsWith (n: v: v) [ { } { } ]", "{ }"),
        ("builtins.zipAttrsWith (n: builtins.foldl' (a: b: a + b) 0) [ { x = 1; y = 10; } { x = 2; } { y = 20; } ]", "{ x = 3; y = 30; }"),
        // The collected values stay lazy.
        (r#"builtins.length (builtins.zipAttrsWith (n: v: v) [ { a = throw "lazy"; } ]).a"#, "1"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    for bad in [
        "builtins.zipAttrsWith (n: v: v) [ 1 ]",
        "builtins.zipAttrsWith (n: v: v) { a = 1; }",
        "builtins.zipAttrsWith 1 [ { a = 1; } ]",
    ] {
        assert!(eval_nix_source(bad).is_err(), "{} should fail", bad);
    }
}

// builtins.substring counts bytes, like stringLength and Nix itself.
// Expected values are from nix-instantiate --eval --strict (Nix 2.26.3).
#[test]
fn test_eval_substring_counts_bytes() {
    let cases = [
        (r#"builtins.substring 1 2 "héllo""#, r#""é""#),
        (r#"builtins.substring 3 2 "héllo""#, r#""ll""#),
        (r#"builtins.substring 0 3 "日本""#, r#""日""#),
        (r#"builtins.substring 3 (-1) "日本""#, r#""本""#),
        (r#"builtins.stringLength (builtins.substring 1 2 "héllo")"#, "2"),
        (r#"let s = "naïve"; in builtins.substring 0 (builtins.stringLength s) s"#, r#""naïve""#),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
}

// In a double-quoted string, a backslash before any character other than
// n, r or t yields that character. Expected values are from
// nix-instantiate --eval --strict (Nix 2.26.3).
#[test]
fn test_eval_unknown_string_escapes() {
    let cases = [
        (r#""a\qb""#, r#""aqb""#),
        (r#""\u00e9""#, r#""u00e9""#),
        (r#""a\{b""#, r#""a{b""#),
        (r#""a\'b""#, r#""a'b""#),
        (r#"builtins.stringLength "\a""#, "1"),
        (r#""\\" + "\"" + "\$""#, r#""\\\"$""#),
        (r#""a\nb\tc""#, r#""a\nb\tc""#),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
}

// Escapes inside indented strings: ''\n, ''\r, ''\t and ''\x.
// Expected values are from nix-instantiate --eval --strict (Nix 2.26.3).
#[test]
fn test_eval_indented_string_escapes() {
    let cases = [
        (r#"''a''\nb''"#, r#""a\nb""#),
        (r#"''a''\tb''"#, r#""a\tb""#),
        (r#"''a''\rb''"#, r#""a\rb""#),
        (r#"''x''\\y''"#, r#""x\\y""#),
        (r#"''x''\qy''"#, r#""xqy""#),
        (r#"''x''\'y''"#, r#""x'y""#),
        (r#"''a'''b''$c''"#, r#""a''b$c""#),
        (r#"builtins.stringLength ''''\n''"#, "1"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    assert!(eval_nix_source(r#"''a''\"#).is_err());
}

// Indented strings strip their common indentation like Nix. Expected
// values are from nix-instantiate --eval --strict (Nix 2.26.3).
#[test]
fn test_eval_indented_string_indentation() {
    let cases = [
        ("''\n  a\n    b\n''", r#""a\n  b\n""#),
        ("''  a\n  b''", r#""a\nb""#),
        ("''\n\ta\n''", r#""\ta\n""#),
        ("''\n  a\n  ''", r#""a\n""#),
        ("''\n  a\n  b''", r#""a\nb""#),
        ("''\n\n  a\n\n''", r#""\na\n\n""#),
        ("''   \n  a''", r#""a""#),
        ("''\n    x\n  ''\\ y\n''", r#""  x\n y\n""#),
        // An escaped newline starts a new line for stripping, as in Nix.
        ("''\n  a ''\\n  b\n''", r#""a \nb\n""#),
        ("''''", r#""""#),
        ("''\n''", r#""""#),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{:?}", src),
            Err(e) => panic!("{:?}: {}", src, e),
        }
    }
    // Interpolations count as line content for the minimum indentation.
    let src = "let x = \"v\"; in ''\n    INTERP\n  y\n''".replace("INTERP", &format!("{}{{x}}", '$'));
    assert_eq!(eval_nix_source(&src).unwrap().to_string_repr(), r#""  v\ny\n""#);
}

// Float literals in every form Nix accepts: 1., .5, 1.e2 and friends.
// Expected values are from nix-instantiate --eval --strict (Nix 2.26.3).
#[test]
fn test_eval_float_literal_forms() {
    let cases = [
        ("1.5 + .5", "2"),
        ("builtins.typeOf 1.", r#""float""#),
        ("1. + 1", "2"),
        (".25e2", "25"),
        ("1.e2", "100"),
        ("10.", "10"),
        ("[ 1. 2 ]", "[ 1 2 ]"),
        ("[ .5 ]", "[ 0.5 ]"),
        ("builtins.toJSON .125", r#""0.125""#),
        ("0 - .5", "-0.5"),
        ("let a = { b = 2; }; in a.b", "2"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    // 0. is not a float in Nix: the dot starts an attribute selection.
    assert!(eval_nix_source("0.").is_err());
}

// Strings nested inside an interpolation keep their own escapes and
// interpolations, so a quote or brace inside them does not end the outer
// ${ ... }. Expected values are from nix-instantiate --eval --strict (Nix 2.26.3).
#[test]
fn test_eval_interpolation_nested_strings() {
    let d = '$';
    let cases = [
        ("\"D{ ''a'''b'' }\"", r#""a''b""#),
        ("\"D{ ''a''D{\"x\"}b'' }\"", r#""a\D{\"x\"}b""#),
        ("\"D{ ''a''\\nb'' }\"", r#""a\nb""#),
        ("\"D{ \"aD{ \"}\" }b\" }\"", r#""a}b""#),
        ("\"D{ ''aD{ ''}'' }b'' }\"", r#""a}b""#),
        ("\"D{ ''xD{ \"''\" }y'' }\"", r#""x''y""#),
        ("''D{ ''in'''ner'' }''", r#""in''ner""#),
        ("\"D{ /* } */ \"ok\" }\"", r#""ok""#),
        ("\"D{ \"D{ \"D{ \"deep\" }\" }\" }\"", r#""deep""#),
    ];
    for (src, expected) in cases {
        let src = src.replace('D', &d.to_string());
        let expected = expected.replace('D', &d.to_string());
        match eval_nix_source(&src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
}

// $$ is plain text in both string forms and never starts an interpolation,
// so "$${x}" is the literal text $${x}. Expected values are from
// nix-instantiate --eval --strict (Nix 2.26.3).
#[test]
fn test_eval_double_dollar_is_text() {
    let cases = [
        ("\"DD{x}\"", r#""D\D{x}""#),
        ("''DD{x}''", r#""D\D{x}""#),
        ("\"a\" + \"DD\"", r#""aDD""#),
        ("let x = \"v\"; in \"D{x}DD{x}\"", r#""vD\D{x}""#),
        ("let x = \"v\"; in \"DDDD{x}\"", r#""DDD\D{x}""#),
        ("let x = \"v\"; in ''DDDD{x}''", r#""DDD\D{x}""#),
        ("\"DDDDD{\"y\"}\"", r#""DDDDy""#),
        ("builtins.stringLength \"DD{x}\"", "5"),
        ("\"D{ \"DD{x}\" }\"", r#""D\D{x}""#),
    ];
    for (src, expected) in cases {
        let src = src.replace('D', "$");
        let expected = expected.replace('D', "$");
        match eval_nix_source(&src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
}

// builtins.ceil / builtins.floor return integers, converting an integer
// argument to a float first. Expected values are from
// nix-instantiate --eval --strict (Nix 2.26.3).
#[test]
fn test_eval_ceil_floor() {
    let cases = [
        ("builtins.ceil 1.5", "2"),
        ("builtins.ceil (-1.5)", "-1"),
        ("builtins.floor 1.5", "1"),
        ("builtins.floor (-1.5)", "-2"),
        ("builtins.ceil 3", "3"),
        ("builtins.ceil (-0.5)", "0"),
        ("builtins.typeOf (builtins.floor 2.5)", r#""int""#),
        ("builtins.ceil 9007199254740993", "9007199254740992"),
        ("map builtins.floor [ 1.1 2.9 ]", "[ 1 2 ]"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
    assert!(eval_nix_source("builtins.ceil \"1\"").is_err());
    assert!(eval_nix_source("builtins.ceil (1.0e308 * 10)").is_err());
}

// Version builtins follow Nix's component rules: numbers compare
// numerically, "pre" sorts first, and 2.3a < 2.3.1. Expected values are
// from nix-instantiate --eval --strict (Nix 2.26.3).
#[test]
fn test_eval_version_builtins() {
    let cases = [
        (r#"builtins.compareVersions "1.0" "2.3""#, "-1"),
        (r#"builtins.compareVersions "2.3a" "2.3.1""#, "-1"),
        (r#"builtins.compareVersions "2.3pre1" "2.3""#, "-1"),
        (r#"builtins.compareVersions "1.2.10" "1.2.3""#, "1"),
        (r#"builtins.compareVersions "1.0.0" "1-0-0""#, "0"),
        (r#"builtins.compareVersions "99999999999" "1""#, "-1"),
        (r#"builtins.splitVersion "1.2.3pre4""#, r#"[ "1" "2" "3" "pre" "4" ]"#),
        (r#"builtins.splitVersion "--1..2--""#, r#"[ "1" "2" ]"#),
        (r#"builtins.parseDrvName "nix-0.12pre12876""#, r#"{ name = "nix"; version = "0.12pre12876"; }"#),
        (r#"builtins.parseDrvName "firefox-esr-115.0""#, r#"{ name = "firefox-esr"; version = "115.0"; }"#),
        (r#"builtins.parseDrvName "foo-bar""#, r#"{ name = "foo-bar"; version = ""; }"#),
        (
            r#"builtins.sort (a: b: builtins.compareVersions a b < 0) [ "1.10" "1.9" "1.9pre" "1.9.1" "2" ]"#,
            r#"[ "1.9pre" "1.9" "1.9.1" "1.10" "2" ]"#,
        ),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
}

// Identifiers, numbers and path literals are ASCII-only in Nix:
// [a-zA-Z_][a-zA-Z0-9_'-]*, [0-9]+ and [a-zA-Z0-9._+-]. Other letters and
// digits are a syntax error, while strings may hold any text.
#[test]
fn test_lexer_ascii_only_identifiers_and_numbers() {
    for src in ["let café = 1; in café", "let x\u{663} = 2; in x\u{663}", "\u{663}", "1\u{663}", "let \u{1c5} = 1; in 1"] {
        match eval_nix_source(src) {
            Err(e) => assert!(e.contains("Unexpected character"), "{}: {}", src, e),
            Ok(v) => panic!("{} should not parse, got {}", src, v.to_string_repr()),
        }
    }
    let cases = [
        ("let a'-_9 = 4; in a'-_9", "4"),
        (r#"let s = "été"; in builtins.stringLength s"#, "5"),
        (r#"{ "é" = 1; }."é""#, "1"),
        ("12 + 30", "42"),
    ];
    for (src, expected) in cases {
        match eval_nix_source(src) {
            Ok(v) => assert_eq!(v.to_string_repr(), expected, "{}", src),
            Err(e) => panic!("{}: {}", src, e),
        }
    }
}

#[test]
fn test_to_string_coerces_set_output_or_conversion_hook() {
    for (source, expected) in [
        (r#"toString { outPath = "/result"; unused = throw "do not force"; }"#, r#""/result""#),
        (r#"toString { outPath = throw "lower precedence"; value = 41; __toString = self: toString (self.value + 1); }"#, r#""42""#),
        (r#"toString [ { outPath = "/a"; } { outPath = "/b"; } ]"#, r#""/a /b""#),
    ] {
        let result = eval_nix_source(source).unwrap_or_else(|err| panic!("{source}: {err}"));
        assert_eq!(result.to_string_repr(), expected, "{source}");
    }
    assert!(eval_nix_source(r#"toString { outPath = "/a"; __toString = false; }"#).is_err());
}
