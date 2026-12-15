N = 4096
REPS = 100


def swap(xs, i, j):
    xs[i], xs[j] = xs[j], xs[i]


def sift_down(xs, root, end):
    current = root
    done = False
    while not done:
        left = current * 2 + 1
        if left > end:
            done = True
        else:
            largest = left
            right = left + 1
            if right <= end and xs[right] > xs[left]:
                largest = right
            if xs[current] < xs[largest]:
                swap(xs, current, largest)
                current = largest
            else:
                done = True


def heap_sort(xs, n):
    if n <= 1:
        return
    start = n // 2 - 1
    while start >= 0:
        sift_down(xs, start, n - 1)
        start -= 1
    end = n - 1
    while end > 0:
        swap(xs, 0, end)
        end -= 1
        sift_down(xs, 0, end)


data = [0] * N
for rep in range(REPS):
    x = 1 + rep * 7
    before = 0
    for i in range(N):
        x = (x * 73 + 41) % 9973
        data[i] = x
        before += x
    heap_sort(data, N)
    if any(data[i - 1] > data[i] for i in range(1, N)) or sum(data) != before:
        raise SystemExit(1)
print("sorting ok")
