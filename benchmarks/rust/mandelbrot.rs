fn main() {
    let mut total_inside = 0i32;
    for _ in 0..2 {
        let mut inside = 0i32;
        let mut cy = -1.5f64;
        for _ in 0..400 {
            let mut cx = -2.0f64;
            for _ in 0..400 {
                let mut zr = 0.0f64;
                let mut zi = 0.0f64;
                let mut iter = 0;
                while iter < 100 && zr * zr + zi * zi <= 4.0 {
                    let zr2 = zr * zr - zi * zi + cx;
                    zi = 2.0 * zr * zi + cy;
                    zr = zr2;
                    iter += 1;
                }
                if iter >= 100 { inside += 1; }
                cx += 0.0075;
            }
            cy += 0.0075;
        }
        total_inside += inside;
    }
    if total_inside != 54996 {
        std::process::exit(1);
    }
    println!("mandelbrot ok");
}
