# victory-rdna4-linux-rt-MJ26

A fork of [VIctory](https://github.com/Marvisak/VIctory), by way of VI-BR-PORT. VIctory is a compatibility layer that runs a title's **Xbox Series X|S** build from your own files. It rewrites the console's system libraries (HLE) and recompiles the console GPU's shaders (RDNA2) to DXIL for a Direct3D 12 back end.

This fork targets **Linux on AMD RDNA4**: Proton GE, vkd3d-proton (D3D12 → Vulkan) and RADV, tested on an RX 9070 XT. It focuses on **ray tracing** and on CPU-side submit and copy work. tests using Windows and other hardware would be greatly appreciated.

**This repository holds no files, code or assets of the game.** You need your own copy. Nothing here is connected with, or endorsed by, the game's developer or publisher.

## Status (2026-11-30: hardware ray tracing)

| Settings | Best (5-minute run) | Typical |
|---|---|---|
| Series S, raster | ~49 fps | 42–49 (CPU-bound) |
| Series S, RT | 25.6 fps | 15–19 |
| Series X, RT, hardware (`VICTORY_HW_RT=1`) | 37.8 fps | 35.3–37.8 over 6 runs (mean 36.6), never slow; see below |
| Series X, RT | 29.2 fps | 10-min run in the cell with the RT settings below (5-min runs 27.7–29.0, one of 7 at 23.9); 23.6–28.7 before `VICTORY_REHYDRATE_PREP` and `VICTORY_MEMORY_UINT4`; ~16 in the city before them |

- **2026-11-30: hardware ray tracing** (`VICTORY_HW_RT=1`, port of VIctory-NVIDIA PR #3706). The card builds the ray-tracing structures (DXR 1.1) instead of the title's builder, and the title's traversal loops are rewritten as `RayQuery`, so RDNA4's ray-tracing hardware does the walk. Series X in the cell, 6 alternating pairs of 5-minute runs: **36.6 fps mean** against 26.2 for the software RT settings below in their normal runs (+40 %). The software path also had 2 of 6 runs drop to 6–11 fps (a slow mode still being investigated: GPU waits and copy-back both several times slower, not huge pages, no VRAM eviction recorded); hardware RT never did. Picture: matches the software path in side-by-side captures, about 1 % darker on average in the cell (6 of 60 traversal programs in that scene are not fully rewritten and use the old path). It needs about 1.1–1.5 GB more video memory for the structures. Work left: the remaining programs, packed geometry the CPU can't decode yet, structure compaction. Run `shaders` again with it set.
- The software RT path uses the title's own BVH builder and traversal, run as translated compute. The `image_bvh_intersect_ray` node test is emulated, because RADV has no hardware BVH intrinsic for this.
- With RT on, the frame is GPU-bound in the title's traversal passes.
- **2026-11-29: slow RT launches explained, one cause fixed** (`VICTORY_BVH_KEEP_REPLACED=1`). Some launches were 20–30 % slower than others on identical settings. Dumps showed static ray-tracing structures broken in GPU memory (unpacked into the wrong pages, or with zero inputs), whose instances get huge boxes that every ray walks into. The switch keeps a packed structure's pages in place when another replaces it at the same address (port of VIctory-NVIDIA `49269a7`): +5.2 fps in 4 of 4 A/B pairs, Series X RT. A second cause (inputs of the unpacking not yet in GPU memory) is addressed by `VICTORY_REHYDRATE_PREP=1`.
- **2026-11-29 (night): wider node loads** (`VICTORY_MEMORY_UINT4=1`, with `VICTORY_MEMORY_PEEL=2`). The ray walkers' 16-byte loads read a structured view of the same memory, which the driver loads in one instruction instead of four: about a third as many memory loads in the walk passes. +3.4 fps in 3 of 3 A/B pairs (28.6 vs 25.2), confirmed by a 10-minute run at 29.2. In the city no gain was measured (about 17–21 fps either way; streaming stalls dominate there). One GPU fault (device removed) was seen in 10 city launches before a fix to how the copy views of a re-created descriptor heap are found, none in the launches since: if you see "device removed" with `VICTORY_MEMORY_UINT4=1`, please report it with the scene. The unpacking hook behind `VICTORY_REHYDRATE_PREP` wraps the same builder import as BackseatDrivers-Unbound/VIctory-AMD-RT.
- **2026-11-29: the BVH compacted-size race is fixed** (`VICTORY_BVH_SIZE_COPY`, on with the builder). Series X RT went from ~9 to 14.6–19.7 fps, and the frame-time climb during a run is gone.

Details, measurements and next steps: [docs/rt-status.md](docs/rt-status.md).

## Switches added here (off by default unless noted)

| Switch | What it does |
|---|---|
| `VICTORY_HW_RT=1` | Hardware ray tracing (DXR 1.1, a card with ray-tracing tier 1.1): the title's `XboxBvhBuilder.dll` is replaced and its structures are built by the host card, and the title's traversal loops become `RayQuery`. Instead of `VICTORY_BVH_BUILDER` (which it turns off; `VICTORY_REHYDRATE_PREP`, `VICTORY_RT_MISS`, `VICTORY_MEMORY_PEEL` and `VICTORY_MEMORY_UINT4` are then not needed). 36.6 fps vs 26.2 on Series X (see Status). Changes shader translation: run `shaders` again. Port of VIctory-NVIDIA PR #3706. `VICTORY_HW_RT_REFIT=0` rebuilds instead of refitting; `VICTORY_HW_RT_LIFT=0` (diagnostic) lifts no loop. |
| `VICTORY_SKIP_INTRO=1` | The startup videos jump to their end; videos after the 3D world first appears (cutscenes) play as before. About 12 s less to the first 3D frame. Port of victory-amd's skip-intro (PR #60). |
| `VICTORY_MADV_COLLAPSE=<seconds>` / `=watch` | Diagnostic, Linux only: keeps the private graphics heap (`VICTORY_PORT_PRIVATE`) in 2 MiB pages with `madvise(MADV_COLLAPSE)` when the kernel splits them; `=watch` only logs. It works, but measured no fps change. |
| `VICTORY_BVH_SIZE_COPY` (on with `VICTORY_BVH_BUILDER=1`; `=0` off) | The title's copies of the builder's compacted sizes are done after their list has run, so they read the real size instead of an older structure's. Port of VIctory-NVIDIA `1788f11`. |
| `VICTORY_BVH_KEEP_REPLACED=1` | A packed ray-tracing structure replaced by another at the same address keeps its pages, so the builder unpacks the new one where the GPU reads it. Port of VIctory-NVIDIA `49269a7`. Recommended with RT. |
| `VICTORY_REHYDRATE_PREP=1` | Before the builder unpacks packed ray-tracing structures, the geometry it reads is made ready in GPU memory. Mean +3.5 fps over 4 pairs, fewer slow launches. Recommended with RT. |
| `VICTORY_MEMORY_UINT4=1` | With `VICTORY_MEMORY_PEEL`: the walkers' aligned 16-byte loads read a structured view of 16-byte elements (one load instead of four). +3.4 fps with RT. `=2` (alignment tested per wave) is slower. Changes shader translation: run `shaders` again. |
| `VICTORY_MEMORY_PEEL=2` | The ray walkers' loads take one uniform view per distinct memory copy in the wave. About +5 % and half the launch-to-launch spread with RT. Changes shader translation: run `shaders` again. |
| `VICTORY_FILL_PLACED_SOURCE=1` | A constants fill behind a copy from CPU upload memory reads the copy's source. This removes a ~24 ms/frame CPU wait with RT on. |
| `VICTORY_BVH_INVERTED_MISS=1` | The emulated node test misses inverted boxes on valid children, as RDNA2 hardware does. |
| `VICTORY_BVH_HW_EXACT=1` | Node test following measured RDNA2 rules: plane choice by direction sign, NaN handling, sort order, triangle facing. |
| `VICTORY_PORT_PRIVATE`, `VICTORY_PORT_CONSTANTS`, `VICTORY_PORT_CBV` | The GPU reads parts of title memory in place instead of from copies. |

Many more `VICTORY_*` switches come from upstream and merged forks. See the code and commit messages.

## Building

You need your own dump of the title's Xbox Series files. Nothing here provides it.

**On Linux** (cross-compiled for Windows with [cargo-xwin](https://github.com/rust-cross/cargo-xwin)). You need Rust stable (rustup), LLVM with clang and lld, and `cargo install cargo-xwin`. The first build downloads the Windows SDK headers that xwin needs.

```bash
cargo xwin build --locked --release --target x86_64-pc-windows-msvc -p victory
# -> target/x86_64-pc-windows-msvc/release/victory.exe
```

**On Windows**, with Rust stable (MSVC toolchain) and the Visual Studio Build Tools:

```powershell
cargo build --locked --release -p victory
# -> target\release\victory.exe
```

For logging and frame capture, build `--profile diag --features diagnostics` instead (slower).

## Running

1. **Point it at your files.** Copy `victory.example.toml` to `victory.toml` and set `game_dir`, or set `VICTORY_GAME_DIR`. Under Wine, paths are Windows-style: `Z:\home\you\game`.
2. **Translate the shaders once per build:** `victory.exe shaders <game dir>`. It takes a few minutes. Shader translation depends on some settings (the RT ones below among them), so run it with the same settings you'll play with, and run it again when you change them.
3. **Run:** `victory.exe run <game dir>\game_scarlett_master.exe --console series-x --execute` (or `--console series-s`; without `--execute` it stops after loading). At the player picker, press A (Enter on a keyboard) to resume your save.
4. **Optional:** after a first run, `victory.exe warm --used` builds ahead the pipelines that run used, so later runs stutter less.

The window title shows fps, ms per frame and draws per frame. The log prints a frame line every 5 seconds.

### Linux (Proton)

Use GE-Proton (vkd3d-proton included) and a dedicated prefix:

```bash
export STEAM_COMPAT_DATA_PATH=$HOME/victory-prefix
export STEAM_COMPAT_CLIENT_INSTALL_PATH=$HOME/.steam/steam
export VKD3D_FILTER_DEVICE_NAME='RX 9070 XT'   # only if an iGPU is also present: your card's name
PROTON=$HOME/.steam/root/compatibilitytools.d/GE-Proton<version>/proton
"$PROTON" run victory.exe shaders 'Z:\path\to\game'
"$PROTON" run victory.exe run 'Z:\path\to\game\game_scarlett_master.exe' --console series-x --execute
```

### Windows

This is untested on Windows: run the same commands from a normal (not administrator) PowerShell window. Please [report how it goes](#contributing-and-contact).

### Settings used for the results above

Set these as environment variables before steps 2 and 3. **Ray tracing** (the title's own builder and traversal):

```bash
VICTORY_BVH_BUILDER=1 VICTORY_RT_MISS=0 VICTORY_PORT_CBV=0 VICTORY_MEMORY_PEEL=2 VICTORY_BVH_KEEP_REPLACED=1 VICTORY_REHYDRATE_PREP=1 VICTORY_MEMORY_UINT4=1
```

(`VICTORY_MEMORY_PEEL` and `VICTORY_MEMORY_UINT4` change shader translation, so run step 2 with them set.)

**Hardware ray tracing** (faster; needs DXR 1.1 and about 1.5 GB more video memory), instead of the line above:

```bash
VICTORY_HW_RT=1 VICTORY_PORT_CBV=0
```

(Run step 2 again with it set.)

**Raster only** (faster; RT light is replaced by a stand-in): `VICTORY_RT_MISS=1 VICTORY_PORT_CBV=1`.

On top of either, our runs use:

```bash
VICTORY_HOLE_SKIP=1 VICTORY_PORT_GUARD=0 VICTORY_PLACED_ORDER=1 VICTORY_WC_NO_BACK=1 \
VICTORY_WC_NO_BACK_MIN_KB=1024 VICTORY_WC_BAR=1 VICTORY_THIN_THREADS=6 VICTORY_STORE_BESIDE=1 \
VICTORY_COPY_BESIDE=1 VICTORY_PORT_CONSTANTS=1 VICTORY_PORT_PRIVATE=1 VICTORY_FRAME_INTERVAL_MS=0 \
VICTORY_REFRESH_NOALLOC=1 VICTORY_THIN=1 VICTORY_CARD_STEPS=2 VICTORY_RELAY=2 \
VICTORY_UPSCALER=6 VICTORY_DISPLAY_MODE=1920x1080
```

Add `VICTORY_SKIP_INTRO=1` to skip the startup videos. Remove `VICTORY_FRAME_INTERVAL_MS=0` to keep the title's 30 fps cap. If something breaks, try without these extras first, then [open an issue](#contributing-and-contact) with the end of the log.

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
