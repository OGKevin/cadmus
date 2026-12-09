<!-- i18n:skip-start -->

# E-ink update latency on the Kobo Libra Colour

Results of the `eink_update` benchmark on a Kobo Libra Colour, measured on
2026-12-19. The device is a Kobo Libra Colour, mark 13, with a 1264×1680 panel
at 32 bpp and the MediaTek `hwtcon` driver (`mediatek-hwtcon`), running
firmware 4.46.23852 and kernel 4.9.77. The benchmark itself is described in
[Benchmarks](../../benchmarks.md).

## Commands executed

Cadmus was frozen on the device with:

```sh
kill -STOP $(pidof cadmus)
```

The full matrix took about 37 minutes:

```sh
cadmuscli kobo bench --ip <device> --bench eink_update -- --force
```

The GL16 cases come from a separate rerun:

```sh
cadmuscli kobo bench --ip <device> --bench eink_update -- gl16/ --force
```

## Fields

- `call_ns`: time for the update call itself, from immediately before the call
  until it returns.
- `accepted_ns`: time from the start of the call through the driver's
  submission wait.
- `finished_ns`: time from the start of the call through the completion wait.

Each wait policy records only the fields it reaches:

- `wait_none`: `call_ns` only; `accepted_ns` and `finished_ns` are
  `not measured`.
- `wait_submission`: `call_ns` and `accepted_ns`; `finished_ns` is
  `not measured`.
- `wait_complete`: all three fields.

Unreached fields are written as the string `not measured` in
`eink_update_stages.json`.

Case names are `<waveform>/<dither>/<size>/<cfa>/<wait>`:

- `<waveform>`: `a2`, `a2_pen` (`a2` with `HWTCON_FLAG_FORCE_A2_OUTPUT`), `du`,
  `gl16`, or `gc16`.
- `<dither>`: `none` or one of the MediaTek Y8 modes.
- `<size>`: `small` (200×200 centred), `strip` (full width × 160), or `full`
  (whole screen).
- `<cfa>`: `cfa_on` (colour filter array processing on) or `cfa_off` (colour
  filter array processing skipped, `HWTCON_FLAG_CFA_SKIP`).
- `<wait>`: `wait_none` (times the update call only), `wait_submission` (adds
  the driver's submission wait), or `wait_complete` (adds the completion wait).

## Results

Median milliseconds for no dithering (`none`); `call` uses `wait_none`,
`accepted` uses `wait_submission`, and `finished` uses `wait_complete`:

| Waveform | Size  | CFA     | call | accepted | finished |
| -------- | ----- | ------- | ---- | -------- | -------- |
| A2       | small | cfa_on  | 0.21 | 10.62    | 115      |
| A2       | small | cfa_off | 1.35 | 10.78    | 115      |
| A2       | strip | cfa_on  | 0.25 | 13.47    | 114      |
| A2       | strip | cfa_off | 1.37 | 10.97    | 114      |
| A2       | full  | cfa_on  | 0.26 | 43.70    | 140      |
| A2       | full  | cfa_off | 1.37 | 13.16    | 115      |
| A2 + pen | small | cfa_on  | 0.21 | 10.58    | 115      |
| A2 + pen | small | cfa_off | 1.34 | 10.71    | 115      |
| A2 + pen | strip | cfa_on  | 0.24 | 13.42    | 116      |
| A2 + pen | strip | cfa_off | 1.37 | 10.99    | 115      |
| A2 + pen | full  | cfa_on  | 0.23 | 43.75    | 176      |
| A2 + pen | full  | cfa_off | 1.36 | 13.15    | 143      |
| DU       | small | cfa_on  | 0.21 | 10.61    | 209      |
| DU       | small | cfa_off | 1.35 | 10.76    | 208      |
| DU       | strip | cfa_on  | 0.25 | 13.48    | 207      |
| DU       | strip | cfa_off | 1.39 | 11.03    | 208      |
| DU       | full  | cfa_on  | 0.26 | 44.40    | 235      |
| DU       | full  | cfa_off | 1.37 | 13.30    | 209      |
| GL16     | small | cfa_on  | 0.22 | 10.72    | 291      |
| GL16     | small | cfa_off | 1.36 | 10.66    | 290      |
| GL16     | strip | cfa_on  | 0.24 | 13.48    | 290      |
| GL16     | strip | cfa_off | 1.37 | 10.97    | 288      |
| GL16     | full  | cfa_on  | 0.24 | 43.72    | 315      |
| GL16     | full  | cfa_off | 1.37 | 13.19    | 291      |
| GC16     | small | cfa_on  | 0.21 | 10.68    | 361      |
| GC16     | small | cfa_off | 1.35 | 10.87    | 361      |
| GC16     | strip | cfa_on  | 0.25 | 13.68    | 359      |
| GC16     | strip | cfa_off | 1.39 | 11.04    | 360      |
| GC16     | full  | cfa_on  | 0.25 | 44.47    | 394      |
| GC16     | full  | cfa_off | 1.38 | 13.24    | 363      |

```mermaid
%%{init: {"xyChart": {"width": 640, "height": 360, "xAxis": {"labelPadding": 8}, "yAxis": {"titlePadding": 14, "labelPadding": 12}}, "themeVariables": {"xyChart": {"plotColorPalette": "#f59e0b, #3b82f6"}}}}%%
xychart-beta
    title "Median finished (ms), cfa_on — blue: strip, orange: + full screen"
    x-axis ["A2", "A2+pen", "DU", "GL16", "GC16"]
    y-axis "ms" 0 --> 400
    bar [140, 176, 235, 315, 394]
    bar [114, 116, 207, 290, 359]
```

```mermaid
%%{init: {"xyChart": {"width": 640, "height": 360, "xAxis": {"labelPadding": 8}, "yAxis": {"titlePadding": 14, "labelPadding": 12}}, "themeVariables": {"xyChart": {"plotColorPalette": "#f59e0b, #3b82f6"}}}}%%
xychart-beta
    title "Full screen, median finished (ms) — blue: cfa_off, orange: + cfa_on"
    x-axis ["A2", "A2+pen", "DU", "GL16", "GC16"]
    y-axis "ms" 0 --> 400
    bar [140, 176, 235, 315, 394]
    bar [115, 143, 209, 291, 363]
```

- Waveform dominates: median finished time runs from 115 ms (A2) to 361 ms (GC16), and `small` and `strip` differ by at most 3 ms.
- The update call itself takes 0.21–0.26 ms with `cfa_on` and 1.34–1.39 ms with `cfa_off`.
- Colour processing costs 25–35 ms only on a full screen with `cfa_on` (A2 140 vs 115 ms, DU 235 vs 209 ms, GL16 315 vs 291 ms, GC16 394 vs 363 ms) and moves acceptance from ~13 ms to ~44 ms; on `small` and `strip` the effect is ≤ 3 ms.
- Dithering changes completion by ≤ 10 ms: 28 of 30 waveform/size/colour groups spread < 5 ms, worst 9.5 ms (GC16 full `cfa_on`). The benchmark measures timing only, not dithering quality.
- `a2_pen` ties A2 on `small` and `strip` (≤ 2 ms) but is slower on `full`: 176 vs 140 ms (`cfa_on`) and 143 vs 115 ms (`cfa_off`).

## Incidents

- **Freeze and reboot.** During the no-wait cases before the drain rule,
  the device froze and rebooted itself with no kernel log left. With every
  sample drained, the full ~37 min run completed without a reboot. The exact
  mechanism was not proven.

<!-- i18n:skip-end -->
