use super::{check_err, check_ok};

#[test]
fn checks_multi_argument_generics_in_parameters_and_fields() {
    check_ok(
        "\
Result<T, E> :: data [ Ok(T) | Err(E) ]
Pair<A, B> :: data { a: A, b: B }
unwrap :: fn<T, E>(r: Result<T, E>, fallback: T) -> T {
    match r {
        Result::Ok(v) => return v,
        Result::Err(_) => return fallback,
    }
}
make :: fn() -> Result<Pair<i32, i32>, i32> => Result::Ok(Pair.{ a: 1, b: 2 })
",
    );
}

#[test]
fn checks_numeric_casts_and_rejects_invalid_casts() {
    check_ok(
        "\
convert :: fn(n: i32) -> i64 {
    f := n as f64
    return f as i64
}
",
    );
    check_err(
        "bad :: fn(b: bool) -> i32 => b as i32\nbad2 :: fn(n: i32) -> bool => n as bool\n",
        "cannot cast",
    );
}

#[test]
fn checks_never_inference_and_divergence_rules() {
    check_ok(
        "\
never_fn :: fn() -> i32 => panic(\"boom\")
from_block :: fn() -> i32 {
    panic(\"dead\")
    42
}
from_if :: fn(c: bool) -> i32 {
    if c { return 1 } else { return 2 }
}
from_loop :: fn() -> i32 {
    x := loop { break 42 }
    return x
}
forever :: fn() -> i32 {
    loop { }
}
from_ops :: fn() -> i32 => never_fn() + 1
from_while :: fn(c: bool) -> i32 {
    while c { return 7 }
    return 0
}
",
    );
    check_err("to_never :: fn() -> ! => 42\n", "type mismatch");
}

#[test]
fn checks_traits_coherence_bounds_and_signatures() {
    check_ok(
        "\
Show :: trait { show: fn(ref Self) -> i32 }
Data :: data { x: i32 }
impl Show for Data {
    show :: fn(self: ref Self) -> i32 => self.x
}
use_show :: fn<T>(value: ref T) -> i32 where T: Show => value.show()
",
    );
    check_err(
        "\
Show :: trait { show: fn(ref Self) -> i32 }
Data :: data { x: i32 }
impl Show for Data {
    show :: fn(self: ref Self) -> bool => true
}
",
        "mismatched signature",
    );
    check_err(
        "\
Show :: trait { show: fn(ref Self) -> i32 }
Data :: data { x: i32 }
impl Show for Data {
    show :: fn(self: ref Self) -> i32 => self.x
    extra :: fn(self: ref Self) -> i32 => 1
}
",
        "not a member of trait",
    );
    check_err(
        "\
Show :: trait { show: fn(ref Self) -> i32 }
Data :: data { x: i32 }
use_show :: fn<T>(value: ref T) -> i32 where T: Show => value.show()
main :: fn() -> i32 { d := Data.{ x: 1 }; return use_show(d) }
",
        "does not implement trait",
    );
}

#[test]
fn checks_row_polymorphism_and_structural_variant_patterns() {
    check_ok(
        "\
get_x :: fn<R>(r: ref { x: i32, ..R }) -> i32 => r.x
handle :: fn<R>(v: [ Ok(i32) | Err(i32) | ..R ]) -> i32 {
    match v {
        Ok(x) => return x,
        Err(e) => return e,
        _ => return 0,
    }
}
use_it :: fn() -> i32 {
    r := .{ x: 1, y: 2 }
    v: [ Ok(i32) | Err(i32) | Blue ] = Ok(7)
    return get_x(r) + handle(v)
}
",
    );
    check_err(
        "\
closed :: fn(v: [ Red | Green ]) -> i32 {
    match v {
        Red => return 1,
    }
}
",
        "non-exhaustive",
    );
}

#[test]
fn requires_annotations_for_unconstrained_generic_constructors() {
    check_err(
        "Option<T> :: data [ Some(T) | None ]\nmain :: fn() -> i32 { x := Option::None; return 0 }\n",
        "type annotations needed",
    );
}
