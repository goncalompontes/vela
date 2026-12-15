fn is_prime(n: i32) -> bool {
    if n < 2 { return false; }
    if n == 2 { return true; }
    if n % 2 == 0 { return false; }
    let mut d = 3;
    while d * d <= n {
        if n % d == 0 { return false; }
        d += 2;
    }
    true
}

fn count_below(limit: i32) -> i32 {
    let mut count = 0;
    let mut n = 2;
    while n < limit {
        if is_prime(n) { count += 1; }
        n += 1;
    }
    count
}

fn main() {
    let mut total = 0;
    for rep in 0..5 {
        total += count_below(200000 - rep);
    }
    if total != 89916 {
        std::process::exit(1);
    }
    println!("primes ok");
}
