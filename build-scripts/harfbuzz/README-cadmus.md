# HarfBuzz — Cadmus Build Notes

Kobo cross-build only. Upstream Meson normally resolves FreeType, libpng, and
zlib through `dependency()`; on Kobo those libraries are built as sibling trees
under `target/cadmus-build-deps/<target>/` with no pkg-config layout.

## Kobo patch

`kobo/000-kobo.patch` wires Meson to the vendored `.libs` outputs and include
paths for FreeType, libpng, bzip2, and zlib. See [Patch tiers](../README.md#patch-tiers)
for tier layout and apply order.

## Generic patches

`generic/010-graph-result-move.patch` is
[harfbuzz/harfbuzz#6272](https://github.com/harfbuzz/harfbuzz/pull/6272)
(`8de2e6e2`, Change-Id `7a4bec5b5418bd0921b273d8d4a1e79b`) carried
byte-for-byte. It makes the implicit `graph_t` to
`graph_result_t<graph_t>` conversion in `src/graph/graph.hh` explicit as
`return Ok (std::move (g));`, which HarfBuzz 14.5.0 needs to compile with the
Kobo toolchain `gcc-linaro-4.9.4-2017.01`.

**Drop this patch when `thirdparty/harfbuzz` reaches 14.5.1**, which carries
the fix upstream.

`generic/020-strict-aliasing-old-gcc.patch` suppresses GCC 4.9.4
`-Wstrict-aliasing` errors introduced by
[harfbuzz/harfbuzz#6780](https://github.com/harfbuzz/harfbuzz/pull/6780) in
HarfBuzz 15.2.0. It ignores `-Wstrict-aliasing` only on GCC versions older than
7 (Kobo uses `gcc-linaro-4.9.4-2017.01`), while newer GCC versions and Clang
keep the error. The fix comes from the pending upstream PR from
[OGKevin/harfbuzz `fix/strict-aliasing-gcc49`](https://github.com/OGKevin/harfbuzz/tree/fix/strict-aliasing-gcc49).

**Drop this patch when upstream releases the fix.**
