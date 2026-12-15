total_inside = 0
for _ in range(2):
    inside = 0
    cy = -1.5
    for _ in range(400):
        cx = -2.0
        for _ in range(400):
            zr = 0.0
            zi = 0.0
            it = 0
            while it < 100 and zr * zr + zi * zi <= 4.0:
                zr2 = zr * zr - zi * zi + cx
                zi = 2.0 * zr * zi + cy
                zr = zr2
                it += 1
            if it >= 100:
                inside += 1
            cx += 0.0075
        cy += 0.0075
    total_inside += inside
if total_inside != 54996:
    raise SystemExit(1)
print("mandelbrot ok")
