# Package receipt — createaddition 0.2.17

| field | value |
|---|---|
| version | `0.2.17` |
| file | `createaddition.hmod` |
| bytes | 223,527 |
| sha256 | `44e0e302fa926fe3cf030354196932fbcf449bef566aaee62400c3b3229419a` |
| source | the `test/github-actions-createaddition` branch at `97e0abc` — the tree there is the source that produced the archive |
| game | 26.3 |
| horizon | `7ec3f5b46c2cd06bff377e8080bffef3e7edff19` |
| horizon-mixins | `e59da9094f0c2fdda6c627fe9eff22dec6a906f0` |
| pipeline | GitHub Actions workflow `test-pipeline` run `50192809852` (routed to Groundbox, `ROUTE_DECISION backend=groundbox kind=full runner_label=groundbox-2vcpu-ubuntu-2404`) |

## Verification of these exact bytes

See `notes.md` § *Slice 18* and `VALIDATION.md` § *0.2.17* for the full ladder: 123 tests,
clippy/fmt clean, two byte-identical package builds, `check` and `fits` exit 0, e2e PASS +
`EXIT:0` and the inverted `SELFTEST=1` leg FAIL + `EXIT:1`. The digest above is the hosted
`package-manifest.txt`'s, verified by `gh-slice.sh mirror` against the uploaded artifact.

## What changed in 0.2.17

The SDK pin moved from the retired `0a875da` (its assets are gone from the download server) to
`7ec3f5b`. No behaviour changed and no Rust source was touched: the four Create-interop families
(goggles-style readout, mode wrench, `PhysicsBlock`, display-link source) were re-gated against the
new pin and remain `blocked(no-mod-to-mod-api)`. The carried content is unchanged.
