# victory-rdna4-linux-rt-MJ26

A fork of [VIctory](https://github.com/Marvisak/VIctory), by way of VI-BR-PORT. VIctory is a compatibility layer that runs a title's **Xbox Series X|S** build from your own files. It rewrites the console's system libraries (HLE) and recompiles the console GPU's shaders (RDNA2) to DXIL for a Direct3D 12 back end.

This fork targets **Linux on AMD RDNA4**: Proton GE, vkd3d-proton (D3D12 → Vulkan) and RADV, tested on an RX 9070 XT. It focuses on **ray tracing** and on CPU-side submit and copy work.

**This repository holds no files, code or assets of the game.** You need your own copy. Nothing here is connected with, or endorsed by, the game's developer or publisher.

## Status (2026-11-29)

| Settings | Best (5-minute run) | Typical |
|---|---|---|
| Series S, raster | ~49 fps | 42–49 (CPU-bound) |
| Series S, RT | 25.6 fps | 15–19 |
| Series X, RT | 19.7 fps | 14–20 with `VICTORY_BVH_SIZE_COPY` (9–14 before) |

- RT uses the title's own BVH builder and traversal, run as translated compute. The `image_bvh_intersect_ray` node test is emulated, because RADV has no hardware BVH intrinsic for this.
- With RT on, the frame is GPU-bound in the title's traversal passes.
- **2026-11-29: the BVH compacted-size race is fixed** (`VICTORY_BVH_SIZE_COPY`, on with the builder). Series X RT went from ~9 to 14.6–19.7 fps, and the frame-time climb during a run is gone.

Details, measurements and next steps: [docs/rt-status.md](docs/rt-status.md).

## Switches added here (off by default unless noted)

| Switch | What it does |
|---|---|
| `VICTORY_BVH_SIZE_COPY` (on with `VICTORY_BVH_BUILDER=1`; `=0` off) | The title's copies of the builder's compacted sizes are done after their list has run, so they read the real size instead of an older structure's. Port of VIctory-NVIDIA `1788f11`. |
| `VICTORY_FILL_PLACED_SOURCE=1` | A constants fill behind a copy from CPU upload memory reads the copy's source. This removes a ~24 ms/frame CPU wait with RT on. |
| `VICTORY_BVH_INVERTED_MISS=1` | The emulated node test misses inverted boxes on valid children, as RDNA2 hardware does. |
| `VICTORY_BVH_HW_EXACT=1` | Node test following measured RDNA2 rules: plane choice by direction sign, NaN handling, sort order, triangle facing. |
| `VICTORY_PORT_PRIVATE`, `VICTORY_PORT_CONSTANTS`, `VICTORY_PORT_CBV` | The GPU reads parts of title memory in place instead of from copies. |

Many more `VICTORY_*` switches come from upstream and merged forks. See the code and commit messages.

## Building

The project is Rust, cross-compiled for Windows (`x86_64-pc-windows-msvc`) with `cargo xwin`:

```bash
cargo xwin build --locked --release --target x86_64-pc-windows-msvc -p victory
```

Run it under Proton with vkd3d-proton. If an iGPU is present, select the dGPU with `VKD3D_FILTER_DEVICE_NAME`.

## Contributing and contact

Testers and developers, human or AI agent, are welcome.

- **Pull requests:** fixes, new switches and measurements are all welcome. Keep new behaviour behind a `VICTORY_*` switch that is off by default until it is tested. Say in the description what you ran: GPU, driver, Series S or X, RT on or off, and the fps before and after.
- **Issues:** report crashes, wrong pictures (screenshots help), slow scenes and results on other hardware in [GitHub issues](https://github.com/MJ26gaming/victory-rdna4-linux-rt-MJ26/issues). Include your GPU, driver version, the switches you used and the end of the log.
- **Chat:** reach me on Fluxer at **#MJ26gaming7794**.
- **Windows testers wanted:** the build is a native Windows program (Direct3D 12), so it should run on Windows with AMD or other GPUs, but it has not been tested there yet. Results, good or bad, are very welcome as an issue: fps with RT on and off, Series S or X, and whether the picture looks right.

Never attach game files, dumps, saves, keys or SDK material to a PR or an issue.

## Credits and license

Built on Marvisak/VIctory and VI-BR-PORT, with changes merged from Vice-Tay, victory-rdna, DexNom, SlaktarnVI and others. Authors are credited in the commit history. Recent work by Claude (Anthropic) and Codex (OpenAI) is reviewed and tested on one machine.

GPL-3.0, as upstream. See [LICENSE](LICENSE).
