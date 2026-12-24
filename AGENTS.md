# Working on this Horizon native mod

> **Build/test is hosted only:** use `ports/tools/gh-slice.sh` (`test/github-actions-<mod>`);
> the workflow runs fmt/clippy/test, package x2 + check/fits + e2e and uploads `hmod-package-<runid>`;
> `mirror` deploys the `.hmod`. Do not run local cargo/build/test/e2e; see `../_shared/github-actions-pipeline.md`.

This is a **flat SDK package** (mod API 0.2): `horizon-mod.toml` + `Cargo.toml` + `src/lib.rs`
(`impl mod_api::Hooks`) + `src/runtime.rs` (the pure rules and their tests) + `assets/` + `data/`.
Horizon retired the `.hnmod` container in the mod-API merge (#16941), so there is no
`compatibility.json`, `mixins/<id>/`, `horizon-mixin.toml`, plan/injection schema or
`rust-toolchain.toml` here, and none of them should be recreated.

- **`src/runtime.rs` is byte-identical to the retired bundle's `runtime.rs` and must stay so**
  (`cmp` it, and check the packaged entry with `unzip -p createaddition.hmod src/runtime.rs |
  sha256sum`). New rules go in `src/network.rs` **with a test**, never in `runtime.rs`.

- `src/rustfmt.toml` holds the campaign style (`tab_spaces = 2`). It lives in `src/` because the
  packer refuses a root `rustfmt.toml`; without it the hosted fmt check fails on `runtime.rs` and
  rustfmt would rewrite it. Use the hosted fmt check runs without touching `.horizon/sdk`.
  SDK).

- The energy moves go through the engine's `ENERGY` capability inside `host.transaction(…)`, a
  block's charge is the compound's `energy` int (`ModEnergyBuffer`'s own key), and the per-level
  pass is indexed by the positions `block_entity_tick` queues — a package cannot enumerate a level's
  block entities, and a block entity is out of the world during its own tick.

- Only the API the SDK publishes: `cargo horizon-mod hooks <text>` finds the exact method; never
  guess a name, and record an API gap in `notes.md` instead of faking one.

- Keep the port separate from Horizon and horizon-mixins; never modify the pin checkouts, never
  commit binaries, exported sources or Minecraft assets, and never put Mojang files in the tree.

- `python3 ports/tools/check-skills.py --notes ports/createaddition` must stay green, and `notes.md`
  records every claim with its command and output.
