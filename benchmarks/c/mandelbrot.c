#include <stdio.h>

int main(void) {
    int total_inside = 0;
    for (int rep = 0; rep < 2; rep++) {
        int inside = 0;
        double cy = -1.5;
        for (int py = 0; py < 400; py++) {
            double cx = -2.0;
            for (int px = 0; px < 400; px++) {
                double zr = 0.0, zi = 0.0;
                int iter = 0;
                while (iter < 100 && zr * zr + zi * zi <= 4.0) {
                    double zr2 = zr * zr - zi * zi + cx;
                    zi = 2.0 * zr * zi + cy;
                    zr = zr2;
                    iter++;
                }
                if (iter >= 100) inside++;
                cx += 0.0075;
            }
            cy += 0.0075;
        }
        total_inside += inside;
    }
    if (total_inside != 54996) return 1;
    puts("mandelbrot ok");
    return 0;
}
