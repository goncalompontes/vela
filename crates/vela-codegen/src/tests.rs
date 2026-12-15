use std::collections::HashMap;

use vela_base::DiagSink;
use vela_types::check_types;

fn emit(src: &str) -> Result<String, super::CodegenError> {
    let (checked, diagnostics) = check_types(src, &HashMap::new());
    assert!(
        diagnostics.is_empty(),
        "unexpected type diagnostics: {diagnostics:?}"
    );
    let checked = checked.expect("type checking produced no program");
    let mut mir_diags = DiagSink::new();
    let program = vela_mir::build(checked, &mut mir_diags);
    assert!(
        mir_diags.into_vec().is_empty(),
        "unexpected MIR diagnostics"
    );
    super::emit_c(&program)
}

#[test]
fn emits_c_for_main_and_arithmetic() {
    let c = emit("main :: fn() -> i32 => 40 + 2\n").expect("codegen");
    assert!(c.contains("int main(void)"));
    assert!(c.contains("return (int)(vela_fn_0())"));
    assert!(c.contains("+"));
}

#[test]
fn emits_c_for_records_and_enum_matches() {
    let c = emit(
        "\
Point :: data { x: i32, y: i32 }
Color :: data [ Red | Green ]
pick :: fn(c: Color) -> i32 {
    match c {
        Color::Red => return 1,
        Color::Green => return 2,
    }
}
main :: fn() -> i32 {
    p := Point.{ x: 1, y: 2 }
    return pick(Color::Green) + p.x
}
",
    )
    .expect("codegen");
    assert!(c.contains("struct"));
    assert!(c.contains(".tag"));
    assert!(c.contains(".f_"));
}

#[test]
fn emits_c_for_println() {
    let c = emit("main :: fn() { println(\"hello\") }\n").expect("codegen");
    assert!(c.contains("vela_println"));
    assert!(c.contains("vela_str_0"));
}

#[test]
fn emits_c_for_generic_data_and_structural_variants() {
    let c = emit(
        "Box<T> :: data { value: T }
Pair<A, B> :: data { a: A, b: B }
main :: fn() -> i32 {
    p := Pair.{ a: Box.{ value: 20 }, b: Box.{ value: 22 } }
    return p.a.value + p.b.value
}
",
    )
    .expect("codegen");
    assert!(c.contains("struct vela_data"));
    compile_object(&c);

    let variants = emit("same :: fn(v: [ Red | Green ]) -> [ Red | Green ] => v\n")
        .expect("structural variant codegen");
    compile_object(&variants);
    let width = emit("wrap :: fn(v: [ Red | Green ]) -> [ Red | Green | Blue ] => v\n")
        .expect("structural variant width coercion codegen");
    assert!(width.contains("vela_conv_"));
    compile_object(&width);
}

#[test]
fn emits_c_drop_helpers_for_nested_owned_fields() {
    let c = emit("Holder :: data { name: String, n: i32 }\nsink :: fn(h: Holder) { x := h }\n")
        .expect("codegen");
    assert!(c.contains("vela_drop_"));
    assert!(c.contains("vela_string_drop"));
    compile_object(&c);
}

pub(super) fn run_generated_c(source: &str) -> (i32, String) {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let dir = std::env::temp_dir().join(format!("vela-codegen-run-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("main.c");
    let binary = dir.join("program");
    std::fs::write(&path, source).expect("write C");
    let output = std::process::Command::new("cc")
        .args(["-std=c11", "-O2", "-o"])
        .arg(&binary)
        .arg(&path)
        .output()
        .expect("cc");
    assert!(
        output.status.success(),
        "cc failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let run = std::process::Command::new(&binary)
        .output()
        .expect("run generated binary");
    let _ = std::fs::remove_dir_all(&dir);
    (
        run.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&run.stdout).into_owned(),
    )
}

#[test]
fn emits_c_for_remainder_and_mut_slice_assignment() {
    let c = emit(
        "\
set_first :: fn(xs: mut [i32]) {
    xs[0] = 9
}
sum :: fn(xs: ref [i32], n: i32) -> i32 {
    mut total := 0
    mut i := 0
    while i < n {
        total += xs[i]
        i += 1
    }
    return total
}
main :: fn() -> i32 {
    mut vals := [1, 2, 3]
    set_first(mut vals)
    if sum(vals, 3) != 14 { return 1 }
    return 17 % 5
}
",
    )
    .expect("codegen");
    assert!(run_generated_c(&c).0 == 2);
}

#[test]
fn supports_generic_methods_rvalue_fields_and_non_place_borrows() {
    let c = emit(
        "\
Option<T> :: data [ Some(T) | None ]
impl<T> Option<T> {
    pub unwrap_or :: fn(self: Self, fallback: T) -> T {
        match self {
            Option::Some(inner) => return inner,
            Option::None => return fallback,
        }
    }
}
Point :: data { x: i32, y: i32 }
impl Point {
    pub shifted :: fn(self: ref Self, d: i32) -> Point {
        return Point.{ x: self.x + d, y: self.y + d }
    }
}
sum :: fn(xs: ref [i32], n: i32) -> i32 {
    mut total := 0
    mut i := 0
    while i < n {
        total += xs[i]
        i += 1
    }
    return total
}
main :: fn() -> i32 {
    p := Point.{ x: 10, y: 20 }
    return Option::Some(40).unwrap_or(0) + sum([1, 2], 2) - p.shifted(30).x + p.shifted(0).y + p.shifted(0).x + 9
}
",
    )
    .expect("codegen");
    assert!(run_generated_c(&c).0 == 42);
}

#[test]
fn compiles_diverging_match_returns_and_large_array_literals() {
    let zeros = vec!["0"; 300].join(", ");
    let c = emit(&format!(
        "\
Option<T> :: data [ Some(T) | None ]
choose :: fn(o: Option<i32>) -> Option<i32> {{
    match o {{
        Option::Some(v) => return Option::Some(v + 1),
        Option::None => return Option::None,
    }}
}}
at_end :: fn(xs: ref [i32]) -> i32 => xs[299]
main :: fn() -> i32 {{
    data := [{zeros}]
    match choose(Option::Some(41)) {{
        Option::Some(v) => return v + at_end(data) - 42,
        Option::None => return 1,
    }}
}}
"
    ))
    .expect("codegen");
    assert!(run_generated_c(&c).0 == 0);
}

fn compile_object(source: &str) {
    let dir = std::env::temp_dir().join(format!(
        "vela-codegen-obj-{}-{}",
        std::process::id(),
        source.len()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("main.c");
    let object = dir.join("main.o");
    std::fs::write(&path, source).expect("write C");
    let output = std::process::Command::new("cc")
        .args(["-std=c11", "-c", "-o"])
        .arg(&object)
        .arg(&path)
        .output()
        .expect("cc");
    assert!(
        output.status.success(),
        "cc failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn compiles_and_runs_generated_c() {
    let c = emit("main :: fn() -> i32 {\n    println(\"vela e2e\")\n    return 42\n}\n")
        .expect("codegen");
    let dir = std::env::temp_dir().join(format!("vela-codegen-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("main.c");
    let binary = dir.join("program");
    std::fs::write(&source, c).expect("write C");
    let status = std::process::Command::new("cc")
        .args(["-std=c11", "-O2", "-o"])
        .arg(&binary)
        .arg(&source)
        .status()
        .expect("cc");
    assert!(status.success(), "cc failed");
    let output = std::process::Command::new(&binary)
        .output()
        .expect("run generated binary");
    assert_eq!(output.status.code(), Some(42));
    assert!(String::from_utf8_lossy(&output.stdout).contains("vela e2e"));
    let _ = std::fs::remove_dir_all(&dir);
}

mod feature_tests;
