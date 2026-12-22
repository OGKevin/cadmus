<!-- i18n:skip-start -->

# Benchmarks

Performance work is measured with [criterion](https://crates.io/crates/criterion)
benchmarks. A host number says little about a Kobo's CPU, flash and RAM, so the
same benchmarks can also be run on a real device.

## Setup

Benchmarks live in `crates/core/benches/`. Each one is a criterion target with
`harness = false`, declared in `crates/core/Cargo.toml`, so a new benchmark is a
new file plus a `[[bench]]` entry.

## Running on the host

```sh
cadmuscli bench
```

This runs `cargo bench --features bench` for the workspace. Criterion writes its
reports to `target/criterion/`. Arguments to criterion, such as a name filter,
are easiest to pass by calling `cargo bench` directly.

## Running on a Kobo

```sh
# Run the `dictionary_bench` benchmark on the device.
cadmuscli kobo bench --ip 192.168.1.128 --bench dictionary_bench

# Arguments after `--` reach the benchmark binary unchanged.
cadmuscli kobo bench --bench dictionary_bench -- normalize/sorted_no_transform_10k
```

`--bench` takes any bench target of the workspace (`cargo metadata` lists them).
An unknown name fails before building and prints the available ones. The SSH
options, the `KOBO_IP` default and the first-connect host key handling are the
same as for `kobo deploy`; see [SSH](ssh.md).

The benchmark gets these environment variables:

- `CADMUS_BENCH_DIR` points at `<name>/scratch` on flash. `/tmp` is RAM on a
  Kobo, so a large fixture must never go there. The directory is wiped before
  the run and removed afterwards, even when the benchmark fails. The free space
  on the device is printed first.
- On the host, `CADMUS_BENCH_DIR` defaults to the system temporary directory.
  Point it at a larger filesystem for the log viewer benchmark, which writes a
  1 GiB fixture there by default and needs that plus a 64 MiB margin free.
  `CADMUS_BENCH_LOG_BYTES` lowers the fixture and
  `CADMUS_BENCH_BUNDLE_BYTES` (16 MiB by default) caps the slice the deflate
  cases compress.
- `CRITERION_HOME` points at `<name>/criterion`, which is wiped before each run.
- `LD_LIBRARY_PATH` points at the synced `libs/`.

Plots are not generated on the device: `--noplot` is passed by default, since
rendering is slow on a Kobo. After the run, the criterion output is transferred
back from the device to `target/kobo-bench/<name>/criterion/` on the host. If
the benchmark fails, the output of the benchmarks that finished is still copied
back before the command reports the failure. The numbers are in
`target/kobo-bench/<name>/criterion/<group>/<bench>/new/estimates.json`, and the
command prints how to render the HTML report on your machine from that data:

```sh
CRITERION_HOME=target/kobo-bench/<name>/criterion \
  cargo bench -p <package> --features deviceless,bench --bench <name> -- \
  --load-baseline new --baseline base
```

`--load-baseline` makes criterion analyse the copied samples instead of
measuring again, so the report shows the Kobo's numbers; the host only builds
and starts the benchmark. Criterion panics for a benchmark that has no copied
sample, so the printed command repeats the filters you passed to the device run.
It leaves out `--noplot`, which would also suppress the HTML report.
Open `target/kobo-bench/<name>/criterion/report/index.html` afterwards.

### Writing a benchmark that runs on the device

The benchmark binary runs on the Kobo, away from the source tree. The rules for
fixtures and scratch data are in `crates/core/benches/AGENTS.md`.

## E-ink update benchmark

`eink_update` measures raw panel update latency on a Kobo: the time from update
submission to completion for each combination of waveform, region size, colour
processing and dithering. It is a criterion target with `harness = false` and
`required-features = ["kobo", "bench"]`, and it runs only on Kobos with the
MediaTek `hwtcon` driver. It is not part of `cadmuscli bench` on the host.

On the device, freeze Cadmus with `kill -STOP $(pidof cadmus)`, then run the
full matrix from the host and resume Cadmus with `kill -CONT $(pidof cadmus)`
afterwards:

```sh
cadmuscli kobo bench --bench eink_update -- --force
```

Measured results are in [Results](benchmarks/results.md).

<!-- i18n:skip-end -->
