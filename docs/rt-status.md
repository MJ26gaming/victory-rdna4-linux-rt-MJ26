# RT status: VIctory-based build on Linux / AMD (2026-11-29)

> **Update 2026-11-29, 02:00: BVH compacted-size race fixed.** The title copies each new structure's compacted size out of the builder's slot in the same command list. The layer did that copy at submission, before the builder's size program had run, so the title got an older structure's size. Compaction copies then overran their room and corrupted the next structure. `VICTORY_BVH_SIZE_COPY` (port of VIctory-NVIDIA `1788f11`, now on with the builder) does those copies after the list has run. Series X RT, diag build, 5-minute runs alternating: **off 8.92 / 9.16 fps, on 14.55 / 19.66 fps**. The frame-time climb during a run is gone and the picture is unchanged. A hard-edged dark patch on one wall still appears in some launches, with or without the fix. The sections below predate the fix.

## The build

- **What it is:** a private local fork of VIctory (Rust: HLE, shader translator to DXIL, D3D12 renderer), on the Marvisak/VIctory base. It includes merged changes from public forks (Vice-Tay, victory-rdna, DexNom's empty-slot BVH fix and others). It is not published.
- **Stack:** Linux, Proton GE, vkd3d-proton (D3D12 → Vulkan), RADV (Mesa 26.3.1). There is no AMD Windows driver, so there is no AGS or hardware BVH intrinsic. All RT runs the title's own BVH builder and traversal as translated compute, with the `image_bvh(64)_intersect_ray` node test emulated in shader code.
- **Hardware:** RX 9070 XT 16 GB (RDNA4), Ryzen 7 7700 (8C/16T), 32 GB RAM. One fixed save and camera, uncapped, frame generation off.
- **RT settings:** builder on, walks on (`VICTORY_BVH_BUILDER=1 VICTORY_RT_MISS=0`), `VICTORY_PORT_CBV=0`.

## Best results (5-minute runs, mean / median fps)

| Settings | Best | Typical on the current build |
|---|---|---|
| Series S, raster | ~49 | 42–49 (CPU-bound) |
| **Series S, RT** | **25.6 / 25.9** (lowest report 21.4) | 15–19 |
| **Series X, RT** | **18.4** | 9–14 |

- RT is **GPU-bound** and varies a lot between identical launches (Series X 6.9 to 14.6 fps, Series S 14.8 to 19.0 on the same build).
- The best Series S run was on an older build and probably a "fast" launch (see the noise section).

## Where the RT frame time goes (Series X)

Per-command GPU timestamps, with each list timed on its own:

- The card spends **110–117 ms per frame**.
- **Four single `ExecuteIndirect` compute dispatches take 70–78 ms of it.** These are almost certainly the title's software BVH traversal passes.

| Pass | ms per frame | Longest single dispatch |
|---|---|---|
| A (2 per frame) | 32 → **45** over a run | 25–28 ms |
| B | ~20 | 27–31 ms |
| C | ~8 | ~14 ms |
| D | 7–9 | 9–16 ms |

- Everything else (~2,700 kinds of command) shares the remaining ~40 ms.
- **The frame-time "climb" during a run is in pass A.** Clocks stay flat.

## Ruled out

- **GPU clocks and thermals:** SCLK flat at 2.7–2.85 GHz, junction 63–68 °C, 113–144 W of a 374 W cap.
  - The card reports ~100% busy at under half its power cap, with the memory controller 1–8% busy. That looks latency-bound: dependent node loads with too few waves to hide them.
  - The fastest launch drew the *least* power, so launch-to-launch variance is in the GPU work, not clocks.
- **VRAM eviction:** per-process evicted bytes 0, VRAM/GTT flat, Resizable BAR on.
- **Waterfall on the per-lane buffer index:** forcing a wave-uniform index for node fetches made RT *slower* (22.5 → 19.0 fps, Series S).
- **Our own GPU passes** (host-copy hashing and compares): ~0.3 ms per frame.

## Fixed or added (all switches off by default)

- **`VICTORY_FILL_PLACED_SOURCE=1`:** stops the CPU waiting on a small constants fill.
  - With RT on, the submitting thread waited ~24 ms per frame on a 32-byte upload fill. The fill read the destination of a copy from CPU upload memory, in the same command list, while earlier frames' lists were still in flight.
  - The fill now reads the copy's CPU source, which holds the same bytes, so the wait is gone and pictures are unchanged.
  - **No fps change:** the wait moves to the in-flight list limit, because the GPU is the bottleneck. This matches the class of wait in the Windows RX 9070 XT report (a 400-byte fill).
- **`VICTORY_BVH_INVERTED_MISS=1`:** the emulated node test enters inverted (empty) boxes on valid children, which RDNA2 hardware misses (published native probes). The switch makes them miss. It is picture-neutral, but 11 runs showed no reliable speed gain.
- **`VICTORY_BVH_HW_EXACT=1`:** a hardware-exact node test following measured RDNA2 rules. It is implemented, and host tests pass, but it has not been tested in game yet. It differs from the common emulation in four ways:
  - near/far planes chosen by the inverse direction's sign;
  - per-plane NaN handling;
  - an infinite inverse direction kept as is;
  - hardware sort order (02, 13, 01, 23, 12) and triangle facing.
  - These could matter for dark ground and skin patches.

## Linux-only: ±5 fps bimodal noise between launches

- A 185 MB block of title memory imported as a host heap becomes an amdgpu userptr. The driver re-walks its pages on every command submission.
- Under memory pressure during loading, the kernel splits about half of its 2 MB huge pages. The submit thread's kernel time then doubles (25 → 55% of a core): about 49 vs 43 fps on raster.
- Fixing it needs system changes (memlock limit, swappiness, the THP shrinker), which we have not made. Runs are tagged by mode instead.

## Next steps

1. Find out why passes A and B are slow. Options:
   - read the ACO ISA for those pipelines (VGPR count, scratch, waves per SIMD, the wait pattern in the loop);
   - take an RGP capture early and late in a run;
   - add per-wave counters (rays, node visits, maximum iterations) to separate "more work" from "slower work".
2. Picture and speed test of the hardware-exact node test at the dark-patch spots.
3. Test whether the growth in pass A follows changes in the title's BVH (refit vs rebuild, tree quality) or cache/TLB working-set growth.

*Findings were produced with Claude Opus 5.5 (Claude Code). The hardware audit, the hardware-exact implementation and the planning are by GPT-6.2 (Codex), reviewed and tested here. All runs are on one machine.*
