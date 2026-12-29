# Opt-in Forge development cache

Menrva's normal Cargo toolchain, CI, and release jobs stay unchanged. This optional Linux development helper uses [Forge v0.2.4](https://github.com/0xtlt/forge/releases/tag/v0.2.4) by default as a local LLVM cache frontend. An explicit engine-only codegen experiment is separately gated below. Consult its [release signature verification instructions](https://github.com/0xtlt/forge/blob/v0.2.4/SECURITY.md) before provisioning the executable. The helper will neither install Forge nor fetch toolchains/dependencies; finish ordinary locked dependency setup first. Offline flags govern Cargo and Forge, not a separate sandbox for project build scripts.

```sh
export MENRVA_FORGE_BIN=/absolute/path/to/verified/forge
export FORGE_CARGO="$(rustup which cargo)"
export FORGE_RUSTC="$(rustup which rustc)"
tools/forge-dev.sh engine-check
tools/forge-dev.sh engine-test
tools/forge-dev.sh desktop-check
```

Use the same exact compiler binaries across comparisons. The helper isolates Forge's target directory from ordinary Cargo and keeps its private, versioned store under the local cache directory; set `MENRVA_FORGE_CACHE_ROOT` to the same trusted local absolute directory across worktrees to reuse it. Keep the store private and local; it contains compiled artifacts. Set `MENRVA_FORGE_JOBS` only within available memory. To inspect or collect this store, use the explicit `FORGE_HOME`/`FORGE_STORE` paths described in the helper; see [Forge cache maintenance](https://github.com/0xtlt/forge/blob/v0.2.4/docs/ci.md). Do not reuse a Forge target directory with plain Cargo. No global Rust default, repository hooks, CI, remote storage, or release scripts are changed.

## Initial controlled qualification

Measured 2026-12-27 on the same Linux x86-64 cloud worker, one Cargo job, Rust 1.100.0, one sample per fresh target, `check --locked --offline -p menrva-engine --tests`:

| Mode | Elapsed | Maximum child RSS |
| --- | ---: | ---: |
| Cargo / LLVM, cold target | 79.04 s | 839.7 MiB |
| Forge / LLVM, no store | 76.94 s | 838.7 MiB |
| Forge / LLVM, cold store | 74.08 s | 839.7 MiB |
| Forge / LLVM, warm store and fresh target | 1.06 s | 84.4 MiB |

The last run restored all 45 units and compiled zero; this is fresh-target cache reuse, not a measurement of ordinary incremental edits, GPU rendering or runtime throughput. The local store had about 30.6 MB apparent directory size (Forge reported 39.7 MB logical file contents). All four checks passed. The actual opt-in helper also completed fresh isolated cache targets in 2.48 s and 1.42 s with all 45 units reused and zero compiled. A separate LLVM native engine unit suite passed 732 tests, zero failed and 14 ignored.

## Experimental code generation is not release-qualified

On the same host and Rust 1.100.1, separate fresh targets, one job, no shared store; the project tested the complete engine unit-test binary with explicit no target fallback and LLVM host proc-macros. LLVM compiled in 235.96 s; Forge compiled in 97.38 s. The binaries were 14,200,152 and 11,910,600 bytes, respectively. Both exposed the same 746 tests. LLVM passed 732 with 14 ignored; Forge passed 731 with one failed performance assertion and 14 ignored. All Base64 decoded byte checks in the performance fixture succeeded, but the optimized decoder's fastest-of-12 comparison repeatedly failed its 2x speed requirement: five alternating repetitions yielded fast-decoder medians of 17.5 ms for LLVM and 59.3 ms for Forge. Do not weaken the test or automatically switch to Forge code generation. This is a development-profile engine test, not release, full-app or platform performance qualification. Official artifacts remain ordinary Cargo/LLVM.

## Engine-only codegen retest after the packed Base64 optimization

The revised decoder keeps the historical padding/invalid input behavior while using pre-shifted lookup banks. The complete native unit suite on matching Rust 1.100.1 now passes with actual Forge codegen: **733 passed, zero failed, 14 ignored**, the identical 747 registered selectors and result as the ordinary LLVM control. Target fallback was disabled; host proc-macros deliberately stayed on LLVM.

| Fresh target, development engine test binary | LLVM | Forge codegen |
| --- | ---: | ---: |
| Compile wall time | 235.36 s | 93.41 s |
| Native suite elapsed | 48.11 s | 53.08 s |
| Test binary bytes | 14,236,536 | 11,915,336 |
| Median optimized 16 MiB Base64 decode (5 alternating paired tests) | 9.1 ms | 8.5 ms |

Every paired performance gate passed on each backend; previous Forge median was 59.3 ms. The cold engine compiler speedup is about 2.52x, but overall engine test execution was still slower. This is not full-desktop, GPU, release-profile or native-device qualification.

To explicitly exercise only the experimental engine unit suite, provision a verified Forge v0.2.4 Linux x86-64 Rust 1.100.1 plugin from its signed release archive and select the exact compiler binaries. The helper checks the compiler commit, host and plugin SHA-256. Use the ordinary LLVM presets for the rest of development and official builds.

```sh
export FORGE_CARGO="$(rustup which --toolchain 1.100.1 cargo)"
export FORGE_RUSTC="$(rustup which --toolchain 1.100.1 rustc)"
export MENRVA_FORGE_CODEGEN_PLUGIN=/absolute/path/to/verified/1.100.1/librustc_codegen_forge.so
tools/forge-dev.sh engine-test-codegen
```

This fourth preset uses a separate target and cache namespace, no shared store reuse, no target LLVM fallback and no release build. Never change the ordinary Cargo defaults just to run this trial.
