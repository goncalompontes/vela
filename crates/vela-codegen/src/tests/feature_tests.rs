use super::{emit, run_generated_c};

#[test]
fn executes_casts_never_values_and_break_values() {
    let c = emit(
        "\
choose :: fn(flag: bool) -> i32 {
    loop {
        if flag { break 40 }
        break 1
    }
}
maybe :: fn(flag: bool) -> i32 {
    if flag { 4 } else { panic(\"never\") }
}
main :: fn() -> i32 {
    n := 1
    if choose(true) != 40 { return 1 }
    if maybe(true) != 4 { return 2 }
    f := 3.9
    i := f as i32
    big := n as i64
    return big as i32 + i + choose(true) - 2
}
",
    )
    .expect("codegen");
    assert!(run_generated_c(&c).0 == 42);
}

#[test]
fn executes_function_values_lambdas_and_generic_methods() {
    let c = emit(
        "\
Option<T> :: data [ Some(T) | None ]
impl<T> Option<T> {
    pub map :: fn<U>(self: Self, f: fn(T) -> U) -> Option<U> {
        match self {
            Option::Some(inner) => return Option::Some(f(inner)),
            Option::None => return Option::None,
        }
    }
}
inc :: fn(x: i32) -> i32 => x + 1
apply :: fn(f: fn(i32) -> i32, x: i32) -> i32 => f(x)
main :: fn() -> i32 {
    a := apply(inc, 20)
    b := apply(fn(x: i32) -> i32 => x + 2, 19)
    mapped := Option::Some(20).map(inc)
    c := match mapped {
        Option::Some(v) => v,
        Option::None => 0,
    }
    return a + b + c - 21
}
",
    )
    .expect("codegen");
    assert!(run_generated_c(&c).0 == 42);
}

#[test]
fn executes_generic_trait_dispatch_and_structural_variant_coercion() {
    let c = emit(
        "\
Show :: trait {
    show: fn(ref Self) -> i32
}
Color :: data [ Red | Green ]
impl Show for Color {
    show :: fn(self: ref Self) -> i32 {
        match *self {
            Color::Red => return 20,
            Color::Green => return 22,
        }
    }
}
show_all :: fn<T>(x: ref T) -> i32 where T: Show => x.show()
widen :: fn(v: [Red | Green]) -> [Red | Green | Blue] => v
classify :: fn(v: [Red | Green | Blue]) -> i32 {
    match v {
        Red => return 20,
        Green => return 22,
        Blue => return 99,
    }
}
main :: fn() -> i32 {
    c := Color::Green
    if show_all(c) != 22 { return 1 }
    if classify(Red) != 20 { return 2 }
    narrow: [Red | Green] = Green
    wide := widen(narrow)
    if classify(wide) != 22 { return 3 }
    return 42
}
",
    )
    .expect("codegen");
    assert!(run_generated_c(&c).0 == 42);
}

#[test]
fn executes_multi_argument_generics() {
    let c = emit(
        "\
Result<T, E> :: data [ Ok(T) | Err(E) ]
unwrap_or :: fn<T, E>(r: Result<T, E>, fallback: T) -> T {
    match r {
        Result::Ok(v) => return v,
        Result::Err(_) => return fallback,
    }
}
main :: fn() -> i32 {
    r: Result<i32, i32> = Result::Ok(42)
    return unwrap_or(r, 0)
}
",
    )
    .expect("codegen");
    assert!(run_generated_c(&c).0 == 42);
}

#[test]
fn executes_multi_payload_structural_variants() {
    let c = emit(
        "\
main :: fn() -> i32 {
    v: [ Pair(i32, i32) | Empty ] = Pair(20, 22)
    match v {
        Pair(a, b) => return a + b,
        Empty => return 0,
    }
}
",
    )
    .expect("codegen");
    assert!(run_generated_c(&c).0 == 42);
}
