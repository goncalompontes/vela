use std::collections::HashMap;

use vela_base::DiagSink;

use crate::{CheckedProgram, check_program};

fn check(src: &str) -> (CheckedProgram, Vec<String>) {
    let mut diags = DiagSink::new();
    let program = check_program(src, &HashMap::new(), &mut diags);
    let messages = diags
        .into_vec()
        .into_iter()
        .map(|diag| diag.message)
        .collect();
    (program, messages)
}

fn check_ok(src: &str) {
    let (_, messages) = check(src);
    assert!(messages.is_empty(), "unexpected diagnostics: {messages:?}");
}

fn check_err(src: &str, needle: &str) {
    let (_, messages) = check(src);
    assert!(
        messages.iter().any(|message| message.contains(needle)),
        "expected diagnostic containing {needle:?}, got {messages:?}"
    );
}

#[test]
fn checks_functions_calls_and_local_inference() {
    check_ok(
        "\
add :: fn(a: i32, b: i32) -> i32 => a + b
run :: fn() -> i32 {
    x := 1
    y := add(x, 2)
    return y
}
",
    );
}

#[test]
fn rejects_implicit_numeric_conversion() {
    check_err(
        "\
bad :: fn() -> i64 {
    n: i32 = 1
    return n
}
",
        "type mismatch",
    );
}

#[test]
fn checks_arrays_loops_and_field_auto_deref() {
    check_ok(
        "\
move_right :: fn<R>(p: mut { x: f64, ..R }, dx: f64) {
    p.x += dx
}
sum :: fn() -> i32 {
    total := 0
    values := [1, 2, 3]
    for value in values {
        total += value
    }
    while total < 10 {
        total += 1
    }
    loop {
        break
    }
    return total
}
",
    );
}

#[test]
fn checks_row_polymorphic_record_patterns() {
    check_ok(
        "\
take_x :: fn<R>(user: { x: i32, ..R }) -> (i32, { ..R }) {
    { x, ..rest } := user
    return (x, rest)
}
use_it :: fn() -> i32 {
    res: (i32, { y: i32 }) = take_x(.{ x: 1, y: 2 })
    (value, rest) := res
    return value
}
",
    );
}

#[test]
fn checks_variant_subtyping_and_assignment_widening() {
    check_ok(
        "\
Color :: data [ Red | Green | Blue ]
base :: fn() -> Color => Color::Red
widen_ok :: fn() -> Color {
    c := Color::Red
    c = Color::Blue
    return c
}
same_ok :: fn() -> Color::Red {
    c := Color::Red
    c = Color::Red
    return c
}
",
    );
    check_err(
        "\
Color :: data [ Red | Green | Blue ]
not_variant :: fn(c: Color) -> Color::Red => c
",
        "variant mismatch",
    );
    check_err(
        "\
Color :: data [ Red | Green | Blue ]
widen_still_refined :: fn() -> Color::Red {
    c := Color::Red
    c = Color::Blue
    return c
}
",
        "variant mismatch",
    );
}

#[test]
fn checks_reference_refinement_and_mut_contracts() {
    check_ok(
        "\
Color :: data [ Red | Green | Blue ]
refine :: fn(r: ref Color) -> Color::Red {
    match *r {
        Color::Red => { return *r }
        ..other => { return Color::Red }
    }
}
mutate :: fn(r: mut Color) -> i32 {
    match *r {
        Color::Red => { *r = Color::Blue; return 0 }
        Color::Green => { *r = Color::Red; return 1 }
        Color::Blue => { *r = Color::Green; return 2 }
    }
}
",
    );
    check_err(
        "\
Color :: data [ Red | Green | Blue ]
contract :: fn(r: mut Color::Red) {
    *r = Color::Blue
}
",
        "widened beyond its declared type",
    );
    check_err(
        "\
Color :: data [ Red | Green | Blue ]
shared_write :: fn(r: ref Color) {
    *r = Color::Red
}
",
        "shared reference",
    );
}

#[test]
fn checks_out_parameter_initialization() {
    check_ok(
        "\
Color :: data [ Red | Green | Blue ]
set_red :: fn(o: out Color::Red) {
    *o = Color::Red
}
",
    );
    check_err(
        "\
Color :: data [ Red | Green | Blue ]
forgot :: fn(o: out Color) {
}
",
        "must be initialized",
    );
    check_err(
        "\
Color :: data [ Red | Green | Blue ]
wrong_out :: fn(o: out Color::Red) {
    *o = Color::Blue
}
",
        "widened beyond its declared type",
    );
}

#[test]
fn checks_traits_impls_and_method_calls() {
    check_ok(
        "\
Clone :: trait {
    clone: fn(ref Self) -> Self
}
Color :: data [ Red | Green | Blue ]
impl Clone for Color {
    clone :: fn(self: ref Self) -> Self => *self
}
copy_color :: fn(c: Color) -> Color => c.clone()
copy_variant :: fn(c: Color::Red) -> Color => c.clone()
",
    );
    check_err(
        "\
Clone :: trait {
    clone: fn(ref Self) -> Self
}
Color :: data [ Red | Green | Blue ]
impl Clone for Color {
    clone :: fn(self: ref Self) -> Self => *self
}
missing_other :: fn(c: Color) -> Color => c.other()
",
        "unknown method or field",
    );
}

#[test]
fn checks_modules_imports_paths_and_visibility() {
    check_ok(
        "\
math :: mod {
    pub Point :: data { x: i32 }
    pub add :: fn(a: i32, b: i32) -> i32 => a + b
    hidden :: fn() -> i32 => 1
}
use math.{ Point, add }
make :: fn() -> math::Point => Point.{ x: add(1, 2) }
direct :: fn() -> i32 => math::add(2, 3)
",
    );
    check_err(
        "\
math :: mod {
    hidden :: fn() -> i32 => 1
}
use math.{ hidden }
",
        "private",
    );
}

#[test]
fn checks_enum_exhaustiveness_and_unknown_variants() {
    check_ok(
        "\
Color :: data [ Red | Green ]
handle :: fn(c: Color) -> i32 {
    match c {
        Color::Red => return 1,
        Color::Green => return 2,
    }
}
",
    );
    check_err(
        "\
Color :: data [ Red | Green ]
missing :: fn(c: Color) -> i32 {
    match c {
        Color::Red => return 1,
    }
}
",
        "non-exhaustive",
    );
}

#[test]
fn checks_file_modules_and_single_item_imports() {
    let mut files = HashMap::new();
    files.insert(
        "math.vl".to_owned(),
        "pub add :: fn(a: i32, b: i32) -> i32 => a + b\n".to_owned(),
    );
    let mut diags = DiagSink::new();
    let _program = check_program(
        "math :: mod \"math.vl\"\nuse math::add\nrun :: fn() -> i32 => add(1, 2)\n",
        &files,
        &mut diags,
    );
    let messages: Vec<_> = diags
        .into_vec()
        .into_iter()
        .map(|diag| diag.message)
        .collect();
    assert!(messages.is_empty(), "unexpected diagnostics: {messages:?}");
}

#[test]
fn checks_generic_enum_constructors_and_structural_variant_width() {
    check_ok(
        "\
Option<T> :: data [ Some(T) | None ]
wrap :: fn(x: i32) -> Option<i32> => Option::Some(x)
empty :: fn() -> Option<i32> => Option::None
widen_variant :: fn(v: [ Red | Green ]) -> [ Red | Green | Blue ] => v
",
    );
    check_err(
        "\
Option<T> :: data [ Some(T) | None ]
bad :: fn(x: bool) -> Option<i32> => Option::Some(x)
",
        "type mismatch",
    );
}

#[test]
fn widening_mut_variant_arguments_updates_caller_place() {
    check_ok(
        "\
Color :: data [ Red | Green ]
reset :: fn(c: mut Color) {
    *c = Color::Red
}
ok :: fn() -> Color {
    c := Color::Green
    reset(mut c)
    return c
}
",
    );
    check_err(
        "\
Color :: data [ Red | Green ]
reset :: fn(c: mut Color) {
    *c = Color::Red
}
bad :: fn() -> Color::Green {
    c := Color::Green
    reset(mut c)
    return c
}
",
        "variant mismatch",
    );
}

#[test]
fn requires_function_parameter_annotations() {
    check_err(
        "bad :: fn(a) -> i32 => 1\n",
        "parameter requires a type annotation",
    );
}

mod feature_tests;
