# NeoC vendor module `rusqlite`

Implements `require("vnd:rusqlite")` in the [NeoC Luau runtime](https://github.com/flying-dice/neoc).
The crate shares NeoC's Cargo workspace, toolchain and lockfile. NeoC tracks this repository at
`crates/neoc-vm-vnd/rusqlite`.

## Develop and test

Clone [NeoC](https://github.com/flying-dice/neoc) with `--recurse-submodules`, or run
`git submodule update --init --recursive` in an existing clone. Work on this crate from
`crates/neoc-vm-vnd/rusqlite`. Run its tests from the NeoC root.

```sh
cargo test --locked -p neoc-vm-vnd-rusqlite
```

Push module changes to this repository first, then update the module commit in NeoC.
See the [vendor plugin migration requirements](https://github.com/flying-dice/neoc/blob/main/crates/neoc/requirements/designs/007-vendored-native-plugins.md).
