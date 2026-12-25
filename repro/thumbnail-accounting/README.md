# CPU thumbnail accounting verification

Base: c8426a1ec4679199a8e58107d2f6518d1d52d7cb (Telegram GPUI telegram branch).
Candidate: parent commit of this verification commit.

The image-only headless gallery uses the production benchmark platform and CPU
renderer. It moves 12 or 24 cached 80 px thumbnails of opaque 640 px or 256 px
BGRA source images every frame. It verifies that all thumbnails are retained and
the image fingerprints change and match at the repeated two warmup scroll offsets.
Only the CPU full frame, from input update to completed headless presentation, is
measured, not the native Telegram interface. No test-support features enabled.
All results were collected on macOS 26.5.1, ARM64, Rust 1.100.0.

Copy `dot_thumbnail_frame_bench.rs` to `crates/gpui_renderer_cpu/tests/` in a
disposable checkout of the base and then the candidate. Keep the same harness
when comparing the two revisions. Build once on each revision:

```sh
cargo tree -p gpui_renderer_cpu -e normal,build,dev,features --features gpui/bench-support,headless-renderer --locked
cargo test --release -p gpui_renderer_cpu --features gpui/bench-support,headless-renderer --test dot_thumbnail_frame_bench --no-run --locked -j 2
```

Confirm no feature "test-support" occurs in the graph. Take the executable from
the cargo output and invoke it with the same environment, alternating baseline
and candidate and never running concurrently. For example (run each with
a five minute timeout):

```sh
BENCH_MEASUREMENT=wall-time DOT_BENCH_QUICK=0 DOT_BENCH_SIDE=640 DOT_BENCH_TILES=12 <binary> --ignored --exact timed_gallery --nocapture --test-threads=1
```

Smoke first with DOT_BENCH_QUICK=1. Repeat with source 256 / tiles 12 and
source 640 / tiles 24, then with BENCH_MEASUREMENT=foreground-instructions.
The paired-results.json contains p50 and p95 of individual measured runs
(including warmup/calibration), plus two FNV fingerprints. The
paired-instructions.json contains the per-run reported median instructions
(thousands). For the wall-clock control, 9 pairs were measured; the other
cases used 3 pairs. Instruction measurements used 3 pairs per case.
The 256 px control p95 varies across runs and its median rose by 0.708 us;
control instructions and median wall time are essentially unchanged.
