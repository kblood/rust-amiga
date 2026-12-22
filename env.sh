# Usage: . ./env.sh   Expects RUST_AMIGA_TOOLS to name the folder with rustup/, cargo/ and gcc-elf/.
: "${RUST_AMIGA_TOOLS:?set RUST_AMIGA_TOOLS to the tools folder}"
export RUSTUP_HOME="$RUST_AMIGA_TOOLS/rustup" CARGO_HOME="$RUST_AMIGA_TOOLS/cargo"
export CARGO_TARGET_DIR="$RUST_AMIGA_TOOLS/target/${1:-host}"
export RUSTUP_TOOLCHAIN=nightly
