use std::collections::HashMap;

use vela_base::DiagSink;
use vela_types::check_types;

use crate::{MirProgram, build};

fn lower(src: &str) -> (MirProgram, Vec<String>) {
    let (checked, type_diags) = check_types(src, &HashMap::new());
    let type_messages = type_diags
        .into_iter()
        .map(|diag| diag.message)
        .collect::<Vec<_>>();
    assert!(
        type_messages.is_empty(),
        "unexpected type diagnostics: {type_messages:?}"
    );
    let checked = checked.expect("type checking produced no program");
    let mut diags = DiagSink::new();
    let program = build(checked, &mut diags);
    let messages = diags
        .into_vec()
        .into_iter()
        .map(|diag| diag.message)
        .collect();
    (program, messages)
}

fn lower_ok(src: &str) -> MirProgram {
    let (program, messages) = lower(src);
    assert!(
        messages.is_empty(),
        "unexpected MIR diagnostics: {messages:?}"
    );
    program
}

fn lower_err(src: &str, needle: &str) {
    let (_, messages) = lower(src);
    assert!(
        messages.iter().any(|message| message.contains(needle)),
        "expected diagnostic containing {needle:?}, got {messages:?}"
    );
}

#[test]
fn lowers_control_flow_and_arrays() {
    let program = lower_ok(
        "\
sum :: fn() -> i32 {
    values := [1, 2, 3]
    total := 0
    for value in values {
        total += value
    }
    while total < 10 {
        total += 1
    }
    if total == 10 {
        return total
    }
    return 0
}
",
    );
    assert_eq!(program.bodies.len(), 1);
}

#[test]
fn lowers_impl_method_calls() {
    let program = lower_ok(
        "\
Point :: data { x: i32 }
impl Point {
    get :: fn(self: ref Self) -> i32 => self.x
}
read :: fn(p: ref Point) -> i32 => p.get()
",
    );
    assert_eq!(program.bodies.len(), 2);
}

#[test]
fn checks_out_parameter_initialization_in_mir() {
    lower_ok(
        "\
init :: fn(o: out i32) {
    *o = 1
}
",
    );
}

#[test]
fn rejects_moving_immovable_borrowed_values() {
    lower_err(
        "\
@linear Token :: data [ Open ]
Holder :: data { token: Token }
read_token :: fn(r: ref Token) -> i32 => 0
bad :: fn() -> i32 {
    p := Holder.{ token: Token::Open }
    r := ref p.token
    q := p
    return read_token(r)
}
",
        "immovable",
    );
}

#[test]
fn renders_text_json_and_dot_dumps() {
    let program = lower_ok("add :: fn(a: i32, b: i32) -> i32 => a + b\n");
    let text = program.text();
    assert!(text.contains("mir add"));
    assert!(text.contains("bb0"));
    let json = program.json();
    assert!(json.as_array().is_some_and(|bodies| bodies.len() == 1));
    let dot = program.dot();
    assert!(dot.contains("digraph mir"));
}

#[test]
fn lowers_functions_and_monomorphizes_generic_calls() {
    let program = lower_ok(
        "\
id :: fn<T>(x: T) -> T => x
run :: fn() -> i32 => id(1)
",
    );
    assert_eq!(program.bodies.len(), 2);
    assert_eq!(program.roots.len(), 1);
    assert!(program.bodies.iter().all(|body| !body.blocks.is_empty()));
}

#[test]
fn lowers_record_patterns_and_row_polymorphism() {
    let program = lower_ok(
        "\
take_x :: fn<R>(user: { x: i32, ..R }) -> (i32, { ..R }) {
    { x, ..rest } := user
    return (x, rest)
}
run :: fn() -> i32 {
    res := take_x(.{ x: 1, y: 2 })
    (value, rest) := res
    return value
}
",
    );
    assert_eq!(program.bodies.len(), 2);
}

#[test]
fn lowers_enum_matches_payloads_and_constructors() {
    let program = lower_ok(
        "\
Color :: data [ Red(i32) | Green ]
sum :: fn(c: Color) -> i32 {
    match c {
        Color::Red(value) => return value,
        Color::Green => return 0,
    }
}
make :: fn() -> Color => Color::Red(7)
",
    );
    assert_eq!(program.bodies.len(), 2);
}

#[test]
fn inserts_drops_for_owned_parameters() {
    let program = lower_ok("sink :: fn(s: String) {}\n");
    let body = &program.bodies[0];
    assert!(body.blocks.iter().any(|block| {
        block
            .statements
            .iter()
            .any(|statement| matches!(statement.kind, crate::StatementKind::Drop(_)))
    }));
}

#[test]
fn rejects_implicit_drop_of_linear_values() {
    lower_err(
        "\
@linear Token :: data [ Open ]
leak :: fn(t: Token) {}
",
        "linear value",
    );
}

#[test]
fn allows_linear_values_to_be_consumed() {
    lower_ok(
        "\
@linear Token :: data [ Open ]
pass :: fn(t: Token) -> Token => t
",
    );
}

#[test]
fn rejects_use_after_move_of_linear_values() {
    lower_err(
        "\
@linear Token :: data [ Open ]
dup :: fn(t: Token) -> Token {
    first := t
    second := t
    return first
}
",
        "moved",
    );
}

#[test]
fn rejects_writes_while_a_shared_borrow_is_live() {
    lower_err(
        "\
hold :: fn() -> i32 {
    x := 1
    r := ref x
    x = 2
    return *r
}
",
        "borrowed",
    );
}

#[test]
fn allows_disjoint_field_borrows() {
    lower_ok(
        "\
Point :: data { x: i32, y: i32 }
use_two :: fn(a: mut i32, b: mut i32) {}
disjoint :: fn() {
    p := Point.{ x: 1, y: 2 }
    first := mut p.x
    second := mut p.y
    use_two(first, second)
}
",
    );
}

#[test]
fn rejects_overlapping_field_borrows() {
    lower_err(
        "\
Point :: data { x: i32, y: i32 }
use_two :: fn(a: mut i32, b: mut i32) {}
overlap :: fn() {
    p := Point.{ x: 1, y: 2 }
    first := mut p.x
    second := mut p.x
    use_two(first, second)
}
",
        "already borrowed",
    );
}

#[test]
fn rejects_returning_a_borrow_of_a_local() {
    lower_err(
        "\
bad :: fn() -> ref i32 {
    x := 1
    return ref x
}
",
        "does not live long enough",
    );
}
