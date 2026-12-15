fn fib(n: i32) -> i32 {
    if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}

fn main() {
    let mut total = 0i32;
    for n in 20..=35 {
        total += fib(n);
    }
    if total != 24146871 {
        std::process::exit(1);
    }
    println!("fib ok");
}
