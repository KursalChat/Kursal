# Vendored droidplug sources

`com/nonpolynomial/**` and `io/github/gedgygedgy/**` are **not** ours. They are
copied verbatim from the btleplug crate:

    ~/.cargo/registry/src/*/btleplug-<version>/src/droidplug/java/src/main/java/

Currently vendored from **btleplug 0.13.7**. Re-copy the tree whenever the
btleplug dependency in `Cargo.toml` changes. They need no dependencies beyond the
Android framework, and `proguard-rules.pro` keeps them from being stripped.
