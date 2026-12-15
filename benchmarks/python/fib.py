def fib(n):
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)


total = 0
for n in range(20, 36):
    total += fib(n)
if total != 24146871:
    raise SystemExit(1)
print("fib ok")
