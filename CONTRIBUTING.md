# Contributing to Ferrox

This guide covers Git branching, commit formatting, firmware rules, and verification commands for `ferrox`.

---

## 1. Branching Strategy

- `main`: Official stable releases and release tags only.
- `dev`: Integration branch for the next release. Pushes to `dev` publish rolling `dev-latest` builds.
- `release/<major>.<minor>`: Optional maintenance branch created from a stable tag if a patch release is needed after `dev` moves ahead.
- Task branches: Create a branch off `dev` for every feature, fix, refactor, or doc update.

### Branch Naming

Use `<prefix>/<kebab-case-description>`:

| Prefix | Purpose | Example |
| :--- | :--- | :--- |
| `feat/` | User-facing feature or protocol support | `feat/rf-isrm-pxx2` |
| `fix/` | Bug fix or hardware correction | `fix/qx7-lcd-mirror` |
| `refactor/` | Internal cleanup or architecture change | `refactor/uart-route-table` |
| `docs/` | Documentation updates | `docs/v1.0.0-cleanup` |
| `perf/` | Flash, SRAM, or timing optimization | `perf/crsf-ring-buffer` |
| `test/` | Unit tests or CI improvements | `test/storage-v3-migration` |
| `chore/` | Toolchain, Cargo, or workflow maintenance | `chore/bump-v1.0.0` |

### Starting Work

```bash
git checkout dev
git pull origin dev
git checkout -b <prefix>/<short-description>
```

---

## 2. Commit Messages

Follow [Conventional Commits](https://www.conventionalcommits.org/):

- `feat(rf): add FrSky ISRM PXX2 Phase 1 channel output`
- `fix(stm32f4): enable horizontal invert on Q X7 ST7567 display`
- `docs: update storage layout to SCHEMA_VERSION 3`
- `test(mixer): verify safety-after-reverse on CH3`

---

## 3. Firmware Rules

- **`no_std` only:** Do not allocate heap memory or pull in `alloc`.
- **Protect RF timing:** Keep RF interrupts (`TIM16`, `EXTI2`, high-speed UART RX) above USB and UI priorities. Never block the main flight loop on flash, SD, or LCD I/O.
- **Respect STM32F072 limits:** Keep default `ferrox-i6s` and `ferrox-i6x` builds inside 128 KB Flash and 16 KB SRAM. Gate optional STM32F4 features behind Cargo flags.
- **Build one board at a time:** Never run `cargo build --workspace` for bare-metal targets. Cargo unifies optional features across workspace members, which activates conflicting board profiles.

---

## 4. Verification Before Opening a PR

Run clippy, host unit tests, and bare-metal builds across both architectures before opening a pull request.

### Clippy (Zero Warnings)

```bash
cargo clippy -p ferrox-i6s --target thumbv6m-none-eabi -- -D warnings
cargo clippy -p ferrox-i6x --target thumbv6m-none-eabi -- -D warnings
cargo clippy -p ferrox-f4 --target thumbv7em-none-eabihf -- -D warnings
cargo clippy -p ferrox-f4 --no-default-features --features zorro,full --target thumbv7em-none-eabihf -- -D warnings
```

### Host Unit Tests

```bash
cargo test-host-i6s
cargo test-host-i6x
cargo test-host-pocket
cargo test-host-zorro
cargo test-host-gx12
```

All tests must pass with zero failures. Add unit tests in the relevant `ferrox-core` module whenever you change math, mixing, storage, or protocol parsing.

### Bare-Metal Builds

```bash
# STM32F0 (thumbv6m-none-eabi)
cargo build-i6s
cargo build-i6x

# STM32F4 (thumbv7em-none-eabihf)
cargo build-tx12
cargo build-tprov2
cargo build-pocket
cargo build-pocket-sd
cargo build-boxer
cargo build-zorro
cargo build-gx12
cargo build-t12
cargo build-qx7
cargo build-x9d
cargo build-x9e
cargo build-at9spro
```

For details on the host test harness and protocol mocks, see [docs/TESTING.md](docs/TESTING.md).
