# Measuring WOYM on Debian under WSL 2

These numbers predate the switch from per-call syscall tracepoints to the generic `raw_syscalls` tracepoints, which run for every system call on the machine. Measure again before relying on them.

**Once tracing was active, the 5,000-read loop took 43 ms with WOYM and 35 ms normally.** The complete WOYM command took 770 ms. For short programs the cost of attaching and removing tracing can matter much more than the slowdown inside the program.

## End-to-end wall time

Median milliseconds for eight measured runs per cell, rounded to one decimal. All four columns below come from [the same run](benchmarks/parallel.json). Each run starts a fresh process.

| Workload | Python | strace | strace with seccomp filter | WOYM |
|---|---:|---:|---:|---:|
| Print a banner through figlet | 21.0 | 89.2 | 35.7 | 793.7 |
| Open, read and close one small file 5,000 times | 44.5 | 3,057.2 | 501.0 | 769.7 |
| Import PyYAML and parse one setting | 23.2 | 84.7 | 34.3 | 746.1 |

The filtered strace command finished sooner on every workload. Only WOYM also identifies Debian packages, writes evidence, stages approved files and generates a Dockerfile. Both strace modes discard trace text. This comparison does not measure a complete strace-based dependency resolver.

## Time inside Python

The timer starts immediately before workload imports or the file loop. It stops before writing the timing result. This excludes interpreter startup, most tracer setup, package lookup and teardown. Small differences on short workloads can be noise.

| Workload | Python | strace | strace with seccomp filter | WOYM |
|---|---:|---:|---:|---:|
| Banner | 10.2 | 48.5 | 18.3 | 10.2 |
| 5,000 reads | 34.7 | 3,018.3 | 483.4 | 42.9 |
| YAML | 12.5 | 45.4 | 17.0 | 12.8 |

## What changed

On [the original build](benchmarks/c0405da.json) a separate diagnostic run of a trivial script spent 1.03 seconds in `close` calls. Timing individual descriptors with `strace -T -y -e trace=close` identified 12 eBPF links, each taking about 72–100 ms to close. WOYM now releases the links concurrently after collecting events and waits for every cleanup thread before generating files.

| WOYM workload | Serial cleanup, median (range) in ms | Concurrent cleanup, median (range) in ms | Reduction |
|---|---:|---:|---:|
| Banner | 1,130 (1,082–1,204) | 794 (723–820) | 30% |
| 5,000 reads | 1,123 (1,064–1,166) | 770 (749–803) | 31% |
| YAML with package detection | 1,095 (1,056–1,152) | 746 (707–788) | 32% |

The original build missed `python3-yaml` eight times out of eight. The YAML comparison uses the [corrected resolver with serial cleanup](benchmarks/yaml-serial.json) to keep the work comparable. All 24 measured WOYM runs with concurrent cleanup produced the expected package and input lists. This checks those lists, not full event coverage or a clean image replay.

## Reproduce

Test host was Debian 13.5 x86-64, WSL 2 kernel 6.18.58.1, Python 3.13.5 and strace 6.13. Use the Rust prerequisites from [the README](README.md) and install Debian packages `figlet`, `strace` and `python3-yaml`. Inspect the trusted scripts and binary before invoking sudo.

```sh
bash scripts/build.sh --release
sudo python3 -I scripts/benchmark.py target/release/woym --label local > local.json
```

The [harness](scripts/benchmark.py) runs a warm-up per mode, then rotates the order for eight rounds. It uses a fresh Linux temporary directory for each invocation. Python runs under the same regular user with the same minimal environment in all modes. Each workload checks its result. Both strace commands follow children and select process, directory and open calls. The filtered variant additionally uses `--seccomp-bpf`. Measurements exclude compilation, sudo startup and fixture creation.

Raw JSON includes elapsed command time, workload time and cumulative child CPU time in milliseconds. CPU time excludes work billed to unrelated kernel tasks. Results are from a single host with warm caches, measured in separate batches before and after the change. No claim about other kernels or projects follows from this sample.
