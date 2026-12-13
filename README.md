# spryte

The front end and iOS app (**Spryte**, the App Store name) for the clean-room
3DO emulator whose core lives in the sibling repository
[spryte-core](https://github.com/CrownParkComputing/spryte-core).

> Source available for reading. Building, running, copying, modifying or
> redistributing requires prior written permission from Crown Park Computing
> - see [LICENSE](LICENSE).

## What is here

| Path | What it is |
|---|---|
| `crates/front` | The window, pad, disc picker, shelf GUI (egui/wgpu), audio and the in-app wiki. Binaries `retro3do-front` and `retro3do-gui`. |
| `crates/library` | The title library: catalogue, measurement records, the compatibility table's renderer. |
| `crates/spryte-ios` | The static library entry point of the iOS app: the shelf GUI behind one C symbol. |
| `tools/compat-gen` | The compatibility table's data, rendering and gate. |
| `assets/` | Console and case models, the icon, the boot animation, and the compatibility measurement records and frames. |
| `ios/` | The Xcode project spec, build script, provisioning profile fetcher and Linux type-check. |
| `tools/` | Library sweep and listing, PGO build, title probes, mutation checks. |
| `docs/`, `CLEAN-ROOM.md` | Copies of the core's documents that the in-app wiki embeds. Refresh with `tools/sync-core-docs.sh`; they are written in spryte-core. |

The emulation core is a git dependency:
`retro3do-core = { git = "https://github.com/CrownParkComputing/spryte-core", branch = "main" }`.
The clean-room provenance record (ledger, specification, corpus fetcher) is in
spryte-core. The compatibility catalogue and its document are there too;
`tools/compat-gen` reads them from a checkout at `$SPRYTE_CORE_DIR` (default
`../spryte-core`).

## Building

```
cargo build --release -p retro3do-front --bin retro3do-gui
cargo test -p retro3do-front
./ios/check-linux.sh         # type-check the iOS build on Linux
./ios/build-ios-macos.sh     # the real iOS build, on macOS
```

To build against a local checkout of the core instead of the git dependency,
put this in an uncommitted `.cargo/local.toml` and pass `--config
.cargo/local.toml` to cargo:

```toml
[patch."https://github.com/CrownParkComputing/spryte-core"]
retro3do-core = { path = "../spryte-core/crates/core" }
```

CI (`.github/workflows/ios.yml`) builds the simulator app unsigned and, on a
push to `main` or a manual run, archives and exports the App Store IPA and an
ad-hoc IPA (artifact `spryte-adhoc-ipa`). Signing uses the repository secrets
`DIST_P12_BASE64`, `DIST_P12_PASSWORD`, `ASC_KEY_ID`, `ASC_ISSUER_ID` and
`ASC_KEY_P8_BASE64`; the provisioning profiles are fetched from App Store
Connect by name. The upload to App Store Connect happens only on a push to
`main` or a manual run with `upload` set.

## Licence

Source available for reading. Building, running, copying, modifying or
redistributing requires prior written permission from Crown Park Computing -
see [LICENSE](LICENSE).
