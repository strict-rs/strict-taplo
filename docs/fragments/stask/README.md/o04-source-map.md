## Source Map

```text
stask/
|-- Cargo.toml          # private workspace, runner dependencies, patches, and lints
|-- Cargo.lock          # resolved runner graph
|-- clippy.toml         # runner lint baseline and graph-specific allowances
|-- README.md           # generated from branch guidance plus local overlays
|-- AGENTS.md           # generated maintainer guidance
`-- src/
    |-- lib.rs          # local registry composition
    |-- main.rs         # thin call to stask::run()
    `-- extensions.rs   # repository-specific just-x registry
```
