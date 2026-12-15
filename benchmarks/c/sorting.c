#include <stdio.h>

#define N 4096
#define REPS 100

static void swap(int *xs, int i, int j) {
    int tmp = xs[i];
    xs[i] = xs[j];
    xs[j] = tmp;
}

static void sift_down(int *xs, int root, int end) {
    int current = root;
    int done = 0;
    while (!done) {
        int left = current * 2 + 1;
        if (left > end) {
            done = 1;
        } else {
            int largest = left;
            int right = left + 1;
            if (right <= end && xs[right] > xs[left]) largest = right;
            if (xs[current] < xs[largest]) {
                swap(xs, current, largest);
                current = largest;
            } else {
                done = 1;
            }
        }
    }
}

static void heap_sort(int *xs, int n) {
    if (n <= 1) return;
    for (int start = n / 2 - 1; start >= 0; start--) sift_down(xs, start, n - 1);
    for (int end = n - 1; end > 0; end--) {
        swap(xs, 0, end);
        sift_down(xs, 0, end - 1);
    }
}

static int is_sorted(int *xs, int n) {
    for (int i = 1; i < n; i++) {
        if (xs[i - 1] > xs[i]) return 0;
    }
    return 1;
}

static int sum(int *xs, int n) {
    int total = 0;
    for (int i = 0; i < n; i++) total += xs[i];
    return total;
}

int main(void) {
    int data[N];
    for (int rep = 0; rep < REPS; rep++) {
        int x = 1 + rep * 7;
        int before = 0;
        for (int i = 0; i < N; i++) {
            x = (x * 73 + 41) % 9973;
            data[i] = x;
            before += x;
        }
        heap_sort(data, N);
        if (!is_sorted(data, N) || sum(data, N) != before) return 1;
    }
    puts("sorting ok");
    return 0;
}
