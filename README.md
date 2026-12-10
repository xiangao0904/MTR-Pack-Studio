# MTR Pack Studio

A desktop editor for MTR resource packs. Each editable project is stored in one portable `.mtrpack` file. Studio includes train, rail, static eye candy and custom sign editors, a shared model/texture library, 3D preview, and ZIP export. Custom signs and MTR 4 vehicle behavior settings require the MTR 4 export target. PIDS remains planned. The interface supports English and Simplified Chinese.

## Stack

- Vue 3, TypeScript, Vite
- Tauri 2 and Rust
- Transactional `.mtrpack` project files with per-resource compression

## Development

```sh
pnpm install
pnpm tauri dev
```

Use `pnpm dev` for a browser preview of the interface. Browser preview uses local storage and does not create real project files. The Tauri app creates `.mtrpack` files on disk and tracks recently opened files in app configuration data.

```sh
pnpm build
cargo check --manifest-path src-tauri/Cargo.toml
```

Cargo defaults to one build job to reduce peak memory during native compilation. On machines with memory to spare, set `CARGO_BUILD_JOBS` to build more crates in parallel.

## Project format

Each project is a custom binary `.mtrpack` container with a fixed header, two recovery checkpoints, independently compressed objects, and a MessagePack content index. BLAKE3 content hashes provide integrity checks and resource deduplication. Updates append changed objects and a new index, then switch the active checkpoint. See [`docs/mtrpack-format-v1.md`](docs/mtrpack-format-v1.md) for the version 1 layout.

English is the default interface language. Change it in Settings. The app remembers your selection on this device. UI messages are maintained in `src/i18n`.

See [train workflows](docs/train-workflow-acceptance.md), [rail export](docs/rail-export-compatibility.md), and [eye candy workflows](docs/eye-candy-workflow.md) for editor behavior, export contracts and acceptance limits.

Train models can also be imported from Blockbench (`.bbmodel`). Projects using them offer native BBMODEL or OBJ conversion at export; see [BBMODEL compatibility](docs/bbmodel-compatibility.md).
