"""Threads, queues with timeouts, asyncio and a child process."""
import asyncio, queue, subprocess, threading, time
q = queue.Queue(); t0 = time.monotonic()
def el(): return f"{time.monotonic() - t0:.4f}"
def producer(name, period, n):
    for i in range(n): time.sleep(period); q.put((name, i))
for a in (("a", 0.3, 10), ("b", 0.5, 6), ("c", 0.3, 10)): threading.Thread(target=producer, args=a).start()
empty = 0
while empty < 2:
    try: print(el(), *q.get(timeout=1), flush=True)
    except queue.Empty: empty += 1; print(el(), "empty", flush=True)
async def job(n, d): await asyncio.sleep(d); print(el(), "async", n, flush=True)
async def main(): await asyncio.gather(*(job(i, 0.1 * (5 - i)) for i in range(5)))
asyncio.run(main())
print(el(), subprocess.run(["sh", "-c", "sleep 2; date -u +%FT%T"], capture_output=True, text=True).stdout.strip(), flush=True)
