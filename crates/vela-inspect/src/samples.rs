//! Built-in example programs for the playground and CLI.

pub struct Sample {
    pub name: &'static str,
    pub expects_errors: bool,
    pub source: &'static str,
}

pub const SAMPLES: &[Sample] = &[
    Sample {
        name: "Basics",
        expects_errors: false,
        source: "\
Point :: data { x: f64, y: f64 }
add :: fn(a: i32, b: i32) -> i32 {
    return a + b
}
double :: fn(a: i32) -> i32 => a * 2
p := Point.{ x: 1.0, y: 2.0 }
total := add(1, double(2))
",
    },
    Sample {
        name: "Hygienic macros",
        expects_errors: false,
        source: "\
unless :: macro ($cond: expr, $body: brace) {
    if !($cond) $body
}
inc :: macro ($e: expr) {
    $e + 1
}
two_plus :: macro ($e: expr) {
    inc $e + 1
}
x := 0
unless x == 0 {
    println(\"non-zero\")
}
y := two_plus 3
",
    },
    Sample {
        name: "Rows and patterns",
        expects_errors: false,
        source: "\
take_name :: fn<R>(user: { name: String, ..R }) -> (String, { ..R }) {
    { name, ..rest } := user
    return (name, rest)
}
Clone :: trait {
    clone: fn(ref Self) -> Self
}
",
    },
    Sample {
        name: "Control flow",
        expects_errors: false,
        source: "\
classify :: fn(n: i32) -> i32 {
    if n < 0 {
        return -1
    } else {
        return 1
    }
}
choose :: fn(flag: bool) -> i32 {
    match flag {
        true => 1,
        false => 2,
    }
}
",
    },
    Sample {
        name: "Error recovery",
        expects_errors: true,
        source: "\
broken :: fn(a: i32) -> i32 {
    return a + (1 *
}
",
    },
];
