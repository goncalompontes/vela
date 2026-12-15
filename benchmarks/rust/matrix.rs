const N: usize = 64;
const REPS: usize = 300;
const NN: usize = N * N;

fn matmul(a: &[f64], b: &[f64], out: &mut [f64], n: usize) {
    for i in 0..n {
        for j in 0..n {
            let mut sum = 0.0;
            for k in 0..n {
                sum += a[i * n + k] * b[k * n + j];
            }
            out[i * n + j] = sum;
        }
    }
}

fn main() {
    let mut a = [0.0f64; NN];
    let mut b = [0.0f64; NN];
    let mut out = [0.0f64; NN];
    let mut av = -2.0f64;
    let mut bv = 0.5f64;
    for i in 0..NN {
        a[i] = av;
        b[i] = bv;
        av += 0.125;
        if av > 5.0 { av = -2.0; }
        bv += 0.0625;
        if bv > 3.0 { bv = -1.0; }
    }
    let mut shift = 0.0f64;
    for _ in 0..REPS {
        a[0] = -2.0 + shift;
        matmul(&a, &b, &mut out, N);
        shift += 0.0009765625;
    }
    let mut fro = 0.0f64;
    for v in out {
        fro += v * v;
    }
    if !((fro - 56827014.078280896).abs() < 1.0) {
        std::process::exit(1);
    }
    println!("matrix ok");
}
