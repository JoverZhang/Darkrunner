# Dependency review

[Cargo.toml](Cargo.toml) declares the direct packages. [Cargo.lock](Cargo.lock) records every direct, transitive and build dependency, including version, crates.io source, graph and SHA-256. Reproduce the selected graph with `cargo tree --locked --offline -e normal,build`. The first build used the existing crates.io cache. Before compilation, all 32 crate archives matched their lockfile hashes and their members matched the local extracted sources byte for byte. These comparisons detect changes relative to the resolved registry metadata. They do not establish author identity.

## Precompile inspection on Linux

| Code inspected | Enabled behavior |
| --- | --- |
| serde, serde_core, serde_json | Build scripts generate private modules under Cargo's output directory and inspect target or compiler settings. |
| serde_derive, syn, quote, proc-macro2, unicode-ident | The only procedural macro expands serialization and deserialization code. The quote and proc-macro2 scripts check rustc and run local feature probes. |
| libc, generic-array, version_check, zmij | Build scripts inspect compiler versions and target configuration. Platform probes for other systems are outside this build. |
| rusqlite and libsqlite3-sys | System SQLite with pre-generated bindings and runtime limits. The build script uses pkg-config on Linux and copies local bindings. No bundled C build, bindgen, extension loading feature or SQLCipher. The vcpkg path targets MSVC. |
| sha2, md-5, digest and helpers | SHA-256 for stable keys, anchors and objects. MD5 only selects a synthetic table. |
| base64, hex and remaining runtime helpers | Local encoding, containers, numeric formatting and iteration. |

Checked the build scripts, macro entry points and source references to subprocesses, network calls and downloads. The compiler and local pkg-config are the active external tools identified. No downloader or networking path was found in these hooks. This is a scoped source check, without a full audit of transitive source, system binaries or other targets.

The host uses Arch Linux packages verified with `pacman -Qkk sqlite pkgconf glibc gcc` (no altered package files, local locale configuration differs). The native SQLite package is 3.53.4-1 with shared library SHA-256 `72aa8cecbe62288fabfa2c1ee1715c0195b0e5bcee20c60c10246710003606e2`. pkgconf 3.0.7-1 supplies pkg-config with SHA-256 `6b445a4786f5ac89bfcbf0aeab5ee80b10cafb8aebeb0d5e24237f99545423fe`. The linker toolchain uses GCC 16.2.1+r23+gd564253eb6c8-1 and glibc 2.44+r50+g1848099f063e-1. Review local equivalents before using another environment. Trust the local compiler, linker, pkg-config search paths and system libraries.

## Fictional inputs

The pinned [examples](https://github.com/labazhou2024/chatlog-keeper/tree/014d9d18621c12e578af41170e229cdbcdf8a72c/examples) and [MIT license](acceptance/fixtures/LICENSE-chatlog-keeper.txt) are from chatlog-keeper. The English files under `examples/` translate the two examples. [The preparation script](scripts/kit.py) pins the exact digests of the two ignored originals, license and project-owned verifier. It can fetch only the two data files on explicit request. The preparation script runs no upstream program.

The [reader references](PLAN.md#existing-readers) pin the same chatlog-keeper revision for the Linux QQ discovery marker and the WeChat and QQ test table definitions. The lab reuses these fixture values under the same MIT license. The tests run offline without installing the upstream tools.

## Isolated reader

Only the [reader adapter](lab/keeper.py) imports chatlog-keeper. It targets the Python interfaces at commit `014d9d18621c12e578af41170e229cdbcdf8a72c`, including private paging functions. Review changes to those functions and reader defaults before updating the pin. The [interoperability check](lab/README.md#receive-a-text-window) exercised the pinned framing and paging code with synthetic pages. The Rust binaries and offline suite have no dependency on that installation.

## Final feature check

Before compiling the final JSON feature set, the T0 check ran again. The cached serde_json 1.0.157 archive still matched the lockfile. The `raw_value` and `arbitrary_precision` features preserve input tokens. The `float_roundtrip` feature uses the crate's local lexical conversion routines for correctly rounded SQLite REAL values. It adds no package, build hook or external tool.

On this host `ldd` on the release CLI identified system SQLite, glibc (including libm and the loader) and libgcc 16.2.1+r23+gd564253eb6c8-1. The package database identified the owners with `pacman -Qo`. The libgcc integrity check reported seven files with zero alterations.
