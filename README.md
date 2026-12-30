# Lirel Flatpak (io.github.vekhyat.lirel)

Flatpak packaging and Rust release-sync tooling for [Lirel](https://github.com/vekhyat/lirel), maintained by **Sriram P G**.

## Highlights
- Builds both `libhybris` (`libhybris-core.so`, `hybris-linker/q.so`) and Lirel from source offline inside `org.freedesktop.Sdk//26.08`.
- Minimal sandbox permissions: Wayland/fallback-X11, DRI, network, native PipeWire (`xdg-run/pipewire-0`), keyring (`org.freedesktop.secrets`), tray, and MPRIS2.
- Does not redistribute proprietary Apple binaries; FairPlay libraries are fetched and SHA-256 verified at first launch inside the sandbox.
- Includes `lirel-flatpak-sync` (Rust CLI) and GitHub Actions to track upstream releases, regenerate `cargo-sources.json`, update metadata, and run CI builds automatically.

## Local Build

    flatpak install --user flathub \
      org.flatpak.Builder \
      org.freedesktop.Platform//26.08 \
      org.freedesktop.Sdk//26.08 \
      org.freedesktop.Sdk.Extension.rust-stable//26.08 \
      org.freedesktop.Sdk.Extension.llvm23//26.08

    flatpak run org.flatpak.Builder --force-clean --sandbox --user --install --repo=repo builddir io.github.vekhyat.lirel.yml
    flatpak run io.github.vekhyat.lirel

## Release Sync CLI

    cargo run --release
