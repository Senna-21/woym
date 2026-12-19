# Measuring WOYM against strace

WOYM costs about 330 ms per capture no matter how long the script runs. After that, each traced file open adds about 6 µs. strace starts almost instantly but adds 145 µs per open with its seccomp filter and 860 µs without it on this host. So strace finishes first on short scripts, and WOYM finishes first once a script opens more than about 2,000 files.

All numbers come from one machine: Debian 13.5 x86-64 under WSL 2, kernel 6.18.58.1, Python 3.13.5, strace 6.13. They were measured on 2026-12-19 with the `raw_syscalls` tracing that WOYM has used since the kernel 7.0 fix. WSL makes ptrace slower than it is on most bare-metal Linux machines, so strace's per-call cost here is likely higher than elsewhere.

## Three workloads

Each workload is a short Python script. The table gives median wall time in milliseconds over eight runs, from [raw-syscalls-original.json](benchmarks/raw-syscalls-original.json).

| Workload | Python | strace | strace with seccomp filter | WOYM |
|---|---:|---:|---:|---:|
| Print a banner through figlet | 25.9 | 116.4 | 44.7 | 381.7 |
| Open, read and close one small file 5,000 times | 49.7 | 4,009.8 | 587.6 | 380.6 |
| Import PyYAML and parse one setting | 28.8 | 116.5 | 44.5 | 375.3 |

The filtered strace command wins two of the three. Neither strace mode does what WOYM does after tracing: map files to Debian packages, write evidence and generate a Dockerfile. The strace numbers are the cost of tracing alone.

Before the kernel 7.0 fix, WOYM took 746–794 ms on these workloads. It now attaches four tracepoints instead of about a dozen, and closing each link was the largest part of the fixed cost (see [Earlier work](#earlier-work)).

## Where the crossover is

The sweep scales one loop from 100 to 1,000,000 iterations. `opens-N` opens, reads and closes a file N times. `stats-N` calls `os.stat` N times, which WOYM sees but does not record. `compute-N` does arithmetic with almost no system calls. Sizes up to 10,000 use five runs; larger sizes use three. Data is in [raw-syscalls-sweep.json](benchmarks/raw-syscalls-sweep.json).

Median wall time in milliseconds:

| Case | Python | strace | strace with seccomp filter | WOYM |
|---|---:|---:|---:|---:|
| opens-100 | 17.5 | 215.6 | 50.1 | 369.8 |
| opens-1,000 | 32.4 | 1,905.3 | 320.4 | 426.3 |
| opens-10,000 | 103.0 | 8,761.8 | 1,569.1 | 488.9 |
| opens-100,000 | 735.5 | 61,231.6 | 9,924.6 | 1,365.4 |
| opens-1,000,000 | 7,290.3 | not run | 95,736.4 | 10,691.4 |
| stats-100 | 10.8 | 64.2 | 21.8 | 343.5 |
| stats-1,000 | 17.1 | 160.5 | 24.6 | 340.2 |
| stats-10,000 | 31.3 | 1,009.6 | 40.0 | 340.2 |
| stats-100,000 | 170.8 | 7,106.1 | 182.8 | 513.5 |
| stats-1,000,000 | 1,526.4 | not run | 1,599.1 | 2,175.5 |
| compute, about 0.15 s | 147.6 | 192.4 | 177.9 | 471.7 |
| compute, about 1.4 s | 1,440.3 | 1,459.5 | 1,554.6 | 1,756.2 |
| compute, about 15 s | 14,884.6 | 15,151.3 | 15,105.2 | 16,209.7 |

The compute cases ran 3, 27 and 270 million iterations. Plain strace was skipped at 1,000,000 because it would have run for about ten minutes per round.

For file opens, WOYM overtakes plain strace between 100 and 1,000 opens and the filtered strace between 1,000 and 10,000. Fitting a fixed cost plus a per-open cost to the opens rows puts the second crossover near 2,000 opens. At 100,000 opens WOYM is about 7 times faster than filtered strace.

For `stat` calls and pure computation, WOYM never catches up. The filtered strace does not stop on `stat` at all, and the compute loop makes almost no calls, so strace has nothing to slow down. WOYM still pays its fixed cost on every run.

## The cost of watching every system call

The `raw_syscalls` tracepoints run on every system call on the machine. WOYM's eBPF program checks the syscall number and returns early for calls it does not track. The `stats` cases measure that check. The time inside the Python loop was the same with and without WOYM up to 10,000 calls. At 1,000,000 calls it rose from 1,515.7 ms to 1,856.0 ms, about 0.34 µs per untracked call.

Tracked calls cost more because each one is copied to WOYM. At 1,000,000 opens the loop took 10,390.8 ms under WOYM against 7,278.8 ms without it, 43% longer.

The 15-second compute case ran 6.8% slower under WOYM. That loop makes almost no system calls, so the tracepoints should not explain it. It was measured five times and not investigated further. Treat it as unexplained.

## Not measured yet

The full benchmark plan also compares ReproZip, repo2docker, pipreqs and hand-written Dockerfiles on image success, missed dependencies and image size. None of that is done. The numbers here cover tracing overhead only.

## Earlier work

On the first build a trivial capture spent 1.03 seconds in `close` calls. Timing each descriptor with `strace -T -y -e trace=close` showed 12 eBPF links taking 72–100 ms each to close. WOYM then started releasing links concurrently, which cut capture time by about 30%. Those runs are in [c0405da.json](benchmarks/c0405da.json), [parallel.json](benchmarks/parallel.json) and [yaml-serial.json](benchmarks/yaml-serial.json).

## Reproduce

Use the Rust prerequisites from [the README](README.md) and install the Debian packages `figlet`, `strace` and `python3-yaml`. Inspect the scripts and the binary before running them with sudo.

```sh
bash scripts/build.sh --release
sudo python3 -I scripts/benchmark.py target/release/woym --label local > original.json
sudo python3 -I scripts/benchmark.py target/release/woym --label small --rounds 5 \
  --sweep opens stats --sizes 100 1000 10000 > small.json
sudo python3 -I scripts/benchmark.py target/release/woym --label large --rounds 3 \
  --sweep opens stats --sizes 100000 > large.json
sudo python3 -I scripts/benchmark.py target/release/woym --label million --rounds 3 \
  --sweep opens stats --sizes 1000000 --modes plain strace-filter woym > million.json
sudo python3 -I scripts/benchmark.py target/release/woym --label compute --rounds 5 \
  --sweep compute --sizes 3000000 27000000 270000000 > compute.json
```

The [harness](scripts/benchmark.py) runs one warm-up round per mode, then rotates the order of modes for each measured round. Every invocation gets a fresh temporary directory, and Python runs as the same regular user with the same minimal environment in all modes. Both strace commands follow children and trace process, directory and open calls. The filtered one adds `--seccomp-bpf`. Times exclude compilation, sudo startup and fixture creation. Every WOYM run in these files reported the expected packages.
