# Third-Party Notices

Ecclesia Vanity builds on the following open-source libraries and standards:

- **Native Shell (NSH)** (`nsh-core`, `nsh-base`, `nsh-engine`, `nsh-platform-*`) - Apache-2.0 - https://nsh.dev / https://github.com/longbridge/nsh
- **k256** (RustCrypto Elliptic Curves, `secp256k1`) - Apache-2.0 OR MIT - https://github.com/RustCrypto/elliptic-curves
- **aes-gcm** (RustCrypto AES-256-GCM AEAD) - Apache-2.0 OR MIT - https://github.com/RustCrypto/AEADs
- **aes** & **ctr** (RustCrypto AES-128-CTR for Web3 Keystore V3 interoperability) - Apache-2.0 OR MIT - https://github.com/RustCrypto/block-ciphers / https://github.com/RustCrypto/block-modes
- **argon2** & **pbkdf2** (RustCrypto Password Hashing) - Apache-2.0 OR MIT - https://github.com/RustCrypto/password-hashes
- **hkdf** (RustCrypto HKDF-SHA512 Entropy Mixing) - Apache-2.0 OR MIT - https://github.com/RustCrypto/KDFs
- **sha2** & **hmac** (RustCrypto Hashes / MACs) - Apache-2.0 OR MIT - https://github.com/RustCrypto/hashes
- **subtle** (constant-time cryptographic equality) - BSD-3-Clause - https://github.com/dalek-cryptography/subtle
- **zeroize** (memory wiping for sensitive cryptographic buffers) - Apache-2.0 OR MIT - https://github.com/RustCrypto/utils
- **getrandom** (OS CSPRNG interface) - MIT OR Apache-2.0 - https://github.com/rust-random/getrandom
- **tiny-keccak** (Keccak-256) - CC0-1.0 - https://github.com/debris/tiny-keccak
- **unicode-normalization** (UTF-8 NFKD normalization) - MIT OR Apache-2.0 - https://github.com/unicode-rs/unicode-normalization
- **regex** & **fancy-regex** (RE2 DFA, PCRE, and Oniguruma vanity pattern matching) - MIT OR Apache-2.0 - https://github.com/rust-lang/regex / https://github.com/fancy-regex/fancy-regex
- **rusqlite** & bundled **SQLite** - MIT / Public Domain - https://github.com/rusqlite/rusqlite
- **libloading** (dynamic OpenCL ICD loader) - ISC - https://github.com/nagisa/rust_libloading
- **fontdb** (cross-platform system font discovery for Ethereum address typography) - MIT OR Apache-2.0 - https://github.com/linebender/fontdb
- **clap** (command-line parser) - MIT OR Apache-2.0 - https://github.com/clap-rs/clap
- **BIP-39 English Wordlist** (2048-word standard specification) - MIT - https://github.com/bitcoin/bips/blob/master/bip-0039.mediawiki

Full transitive license and advisory verification is configured in `deny.toml`.
