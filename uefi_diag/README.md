# uefi_diag

UEFI diagnostics utility. Includes a text-mode binary and a Ratatui-based TUI example.

## Build

- Requires nightly Rust and `x86_64-unknown-uefi` target. A `rust-toolchain.toml` is provided at the workspace root.

### Text-mode app

- Build: `cargo build -p uefi_diag --target x86_64-unknown-uefi`

### TUI example

- Build example: `cargo build -p uefi_diag --example uefi_tui --target x86_64-unknown-uefi`

The TUI example uses `uefi` 0.35 under an alias `uefi035` to interoperate with `ratatui-uefi` while the main binary uses `uefi` 0.28.
