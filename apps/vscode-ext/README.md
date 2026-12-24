# CircuitForge for VS Code

Lightweight split-pane 3D PCB, parametric enclosure, DRC/JLCDFM, and BYOK AI preview for declarative `.tsx` circuits inside VS Code.

## Usage
1. Build the local Rust workbench server once: `cargo build --release --bin cf-server` (the UI is embedded, so the binary runs from any folder).
2. Either start it yourself (`cargo run --release --bin cf-server`), or set **`circuitforge.serverPath`** to the binary and the extension starts it for you.
3. Open the Command Palette (`Ctrl+Shift+P` / `Cmd+Shift+P`) and run **`CircuitForge: Open Live 3D Circuit Preview`**.

## Settings
- `circuitforge.port` (default `47821`)
- `circuitforge.serverPath` (default `cf-server`)
- `circuitforge.autoStartServer` (default `true`)
