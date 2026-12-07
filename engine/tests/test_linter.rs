use praxis_core::{parse_nix, Linter};

fn unused(src: &str) -> Vec<String> {
    let expr = parse_nix(src).expect("parse");
    Linter::new()
        .lint(&expr)
        .into_iter()
        .filter(|w| w.rule == "unused-let-binding")
        .map(|w| w.message)
        .collect()
}

#[test]
fn binding_used_by_another_binding_is_not_unused() {
    assert!(unused("let a = 1; b = a + 1; in b").is_empty());
}

#[test]
fn references_inside_lambdas_and_dynamic_names_count() {
    assert!(unused("let n = \"k\"; f = x: x + y; y = 2; in { ${n} = f 1; }").is_empty());
    assert!(unused("let d = 1; f = { a ? d }: a; in f { }").is_empty());
    assert!(unused("let s = { }; in with s; assert true; -s.x or 0").is_empty());
}

#[test]
fn genuinely_unused_bindings_are_reported_in_declaration_order() {
    let src = "let z = 1; y = 2; x = 3; w = 4; v = 5; in w";
    let expected: Vec<String> = ["z", "y", "x", "v"]
        .iter()
        .map(|n| format!("Variable '{}' declared in let-block is never referenced in body", n))
        .collect();
    for _ in 0..20 {
        assert_eq!(unused(src), expected);
    }
}
