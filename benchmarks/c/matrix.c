#include <stdio.h>
#include <math.h>

#define N 64
#define REPS 300
#define NN (N * N)

static void matmul(const double *a, const double *b, double *out, int n) {
    for (int i = 0; i < n; i++) {
        for (int j = 0; j < n; j++) {
            double sum = 0.0;
            for (int k = 0; k < n; k++) sum += a[i * n + k] * b[k * n + j];
            out[i * n + j] = sum;
        }
    }
}

int main(void) {
    double a[NN], b[NN], out[NN];
    double av = -2.0, bv = 0.5;
    for (int i = 0; i < NN; i++) {
        a[i] = av;
        b[i] = bv;
        av += 0.125;
        if (av > 5.0) av = -2.0;
        bv += 0.0625;
        if (bv > 3.0) bv = -1.0;
    }
    double shift = 0.0;
    for (int rep = 0; rep < REPS; rep++) {
        a[0] = -2.0 + shift;
        matmul(a, b, out, N);
        shift += 0.0009765625;
    }
    double fro = 0.0;
    for (int i = 0; i < NN; i++) fro += out[i] * out[i];
    double diff = fabs(fro - 56827014.078280896);
    if (!(diff < 1.0)) return 1;
    puts("matrix ok");
    return 0;
}
