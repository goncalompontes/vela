#include <stdio.h>

static int fib(int n) {
    if (n < 2) return n;
    return fib(n - 1) + fib(n - 2);
}

int main(void) {
    int total = 0;
    for (int n = 20; n <= 35; n++) total += fib(n);
    if (total != 24146871) return 1;
    puts("fib ok");
    return 0;
}
