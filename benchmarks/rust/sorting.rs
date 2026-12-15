const N: usize = 4096;
const REPS: usize = 100;

fn swap(xs: &mut [i32], i: usize, j: usize) {
    let tmp = xs[i];
    xs[i] = xs[j];
    xs[j] = tmp;
}

fn sift_down(xs: &mut [i32], root: i32, end: i32) {
    let mut current = root;
    let mut done = false;
    while !done {
        let left = current * 2 + 1;
        if left > end {
            done = true;
        } else {
            let mut largest = left;
            let right = left + 1;
            if right <= end && xs[right as usize] > xs[left as usize] {
                largest = right;
            }
            if xs[current as usize] < xs[largest as usize] {
                swap(xs, current as usize, largest as usize);
                current = largest;
            } else {
                done = true;
            }
        }
    }
}

fn heap_sort(xs: &mut [i32], n: i32) {
    if n <= 1 { return; }
    let mut start = n / 2 - 1;
    while start >= 0 {
        sift_down(xs, start, n - 1);
        start -= 1;
    }
    let mut end = n - 1;
    while end > 0 {
        swap(xs, 0, end as usize);
        end -= 1;
        sift_down(xs, 0, end);
    }
}

fn main() {
    let mut data = [0i32; N];
    for rep in 0..REPS {
        let mut x = 1 + (rep as i32) * 7;
        let mut before = 0i32;
        for i in 0..N {
            x = (x * 73 + 41) % 9973;
            data[i] = x;
            before += x;
        }
        heap_sort(&mut data, N as i32);
        let mut sorted = true;
        let mut total = 0i32;
        for i in 0..N {
            if i > 0 && data[i - 1] > data[i] { sorted = false; }
            total += data[i];
        }
        if !sorted || total != before {
            std::process::exit(1);
        }
    }
    println!("sorting ok");
}
