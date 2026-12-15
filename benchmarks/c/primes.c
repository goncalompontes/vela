#include <stdio.h>

static int is_prime(int n) {
    if (n < 2) return 0;
    if (n == 2) return 1;
    if (n % 2 == 0) return 0;
    for (int d = 3; d * d <= n; d += 2) {
        if (n % d == 0) return 0;
    }
    return 1;
}

static int count_below(int limit) {
    int count = 0;
    for (int n = 2; n < limit; n++) {
        if (is_prime(n)) count++;
    }
    return count;
}

int main(void) {
    int total = 0;
    for (int rep = 0; rep < 5; rep++) total += count_below(200000 - rep);
    if (total != 89916) return 1;
    puts("primes ok");
    return 0;
}
