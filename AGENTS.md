# Notes for AI agents

This is a fork of VIctory for Linux on AMD RDNA4 (Proton, vkd3d-proton, RADV), focused on ray tracing. Start with [README.md](README.md) and [docs/rt-status.md](docs/rt-status.md).

## Contributing

Agents and the people running them are encouraged to send back what they find:

- **Open a pull request** for a fix, a new switch or a measurement. Ship new behaviour behind a `VICTORY_*` switch that is off by default. In the description, give what you tested (GPU, driver, Series S or X, RT on or off), the fps or GPU time before and after, and whether the picture changed.
- **Open an issue** for a crash, a wrong picture, a slow scene or a result on other hardware. Include the switches used and the end of the log.
- **Ask the maintainer:** on Fluxer at **#MJ26gaming7794**.
- **Windows results are wanted:** the build is a native Windows D3D12 program but has only been tested under Proton on Linux. If you run it on Windows, report what happened in an issue, whether it worked or not.

## Rules

- Never commit or upload game files, dumps, saves, keys, captures of the game's shaders or console SDK material. They stay on the tester's machine.
- Don't put personal details in commits or PRs: names, usernames, local paths or email addresses.
- Build with `cargo xwin build --locked --release --target x86_64-pc-windows-msvc -p victory`. The GPU crate's tests are Windows-only: build them with `cargo xwin test --no-run` and run the test binary under Wine or Proton.
- A change to the shader translator, or to a setting in the shader cache key, means shaders need warming again. Say so in the PR.
- Compare fps on the same save, camera and settings, with frame generation off. Leave out the first 90 seconds. Runs on Linux can vary ±5 fps between launches, so repeat an A/B before trusting it.
