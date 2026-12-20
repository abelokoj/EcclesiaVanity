# Third-Party Notices

Ecclesia Vanity builds on the following open-source libraries and standards:

- **Native Shell (NSH)** (`nsh-core`, `nsh-base`, `nsh-engine`, `nsh-platform-*`) - Apache-2.0 - https://nsh.dev / https://github.com/longbridge/nsh
- **k256** (RustCrypto Elliptic Curves, secp256k1) - Apache-2.0 OR MIT - https://github.com/RustCrypto/elliptic-curves
- **sha2** & **hmac** (RustCrypto Hashes / MACs) - Apache-2.0 OR MIT - https://github.com/RustCrypto/hashes
- **tiny-keccak** (Keccak-256) - CC0-1.0 - https://github.com/debris/tiny-keccak
- **unicode-normalization** (UTF-8 NFKD normalization) - MIT OR Apache-2.0 - https://github.com/unicode-rs/unicode-normalization
- **rusqlite** & bundled **SQLite** - MIT / Public Domain - https://github.com/rusqlite/rusqlite
- **libloading** (dynamic OpenCL ICD loader) - ISC - https://github.com/nagisa/rust_libloading
- **rayon** (data parallelism) - MIT OR Apache-2.0 - https://github.com/rayon-rs/rayon
- **clap** (command-line parser) - MIT OR Apache-2.0 - https://github.com/clap-rs/clap
- **zeroize** (memory wiping for sensitive cryptographic buffers) - Apache-2.0 OR MIT - https://github.com/RustCrypto/utils
- **BIP-39 English Wordlist** (2048-word standard specification) - MIT - https://github.com/bitcoin/bips/blob/master/bip-0039.mediawiki

Full transitive license verification is configured in `deny.toml`.
