def is_prime(n):
    if n < 2:
        return False
    if n == 2:
        return True
    if n % 2 == 0:
        return False
    d = 3
    while d * d <= n:
        if n % d == 0:
            return False
        d += 2
    return True


def count_below(limit):
    count = 0
    for n in range(2, limit):
        if is_prime(n):
            count += 1
    return count


total = 0
for rep in range(5):
    total += count_below(200000 - rep)
if total != 89916:
    raise SystemExit(1)
print("primes ok")
