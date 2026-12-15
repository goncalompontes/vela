N = 64
REPS = 300


def matmul(a, b, out, n):
    for i in range(n):
        for j in range(n):
            total = 0.0
            for k in range(n):
                total += a[i * n + k] * b[k * n + j]
            out[i * n + j] = total


a = [0.0] * (N * N)
b = [0.0] * (N * N)
out = [0.0] * (N * N)
av = -2.0
bv = 0.5
for i in range(N * N):
    a[i] = av
    b[i] = bv
    av += 0.125
    if av > 5.0:
        av = -2.0
    bv += 0.0625
    if bv > 3.0:
        bv = -1.0
shift = 0.0
for _ in range(REPS):
    a[0] = -2.0 + shift
    matmul(a, b, out, N)
    shift += 0.0009765625
fro = sum(v * v for v in out)
if abs(fro - 56827014.078280896) >= 1.0:
    raise SystemExit(1)
print("matrix ok")
