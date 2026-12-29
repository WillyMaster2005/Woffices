# Licencias de terceros — Woffices Docs

Este documento enumera los componentes de terceros incluidos o enlazados en las compilaciones de Windows x64 de **Woffices Docs**. Los textos completos de las licencias nativas y de fuentes se distribuyen en `licenses/` y `licenses/fonts/` junto a la instalación (en el repositorio, las fuentes OFL viven en `assets/fonts/`).

Generado a partir de `cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-gnu`.

## 1. PDFium y librerías nativas embebidas

`pdfium.dll` se distribuye compilado desde `bblanchon/pdfium-binaries` (BSD-3-Clause para PDFium; MIT para los scripts de empaquetado de `pdfium-binaries`). Incluye avisos de las siguientes licencias en `licenses/`:

| Archivo | Componente / nota |
| :--- | :--- |
| `licenses/abseil.txt` | Incluido junto a PDFium |
| `licenses/agg23.txt` | Incluido junto a PDFium |
| `licenses/dragonbox-Apache2-LLVM.txt` | Incluido junto a PDFium |
| `licenses/dragonbox-Boost.txt` | Incluido junto a PDFium |
| `licenses/fast_float.txt` | Incluido junto a PDFium |
| `licenses/freetype.txt` | Incluido junto a PDFium |
| `licenses/harfbuzz.txt` | Incluido junto a PDFium |
| `licenses/highway.txt` | Incluido junto a PDFium |
| `licenses/icu.txt` | Incluido junto a PDFium |
| `licenses/lcms.txt` | Incluido junto a PDFium |
| `licenses/libjpeg_turbo.ijg` | Incluido junto a PDFium |
| `licenses/libjpeg_turbo.md` | Incluido junto a PDFium |
| `licenses/libopenjpeg.txt` | Incluido junto a PDFium |
| `licenses/libpng.txt` | Incluido junto a PDFium |
| `licenses/llvm-libc.txt` | Incluido junto a PDFium |
| `licenses/pdfium.txt` | Incluido junto a PDFium |
| `licenses/pdfium-binaries.txt` | Incluido junto a PDFium |
| `licenses/simdutf.txt` | Incluido junto a PDFium |
| `licenses/zlib.txt` | Incluido junto a PDFium |

## 2. Fuentes tipográficas embebidas (SIL OFL 1.1)

Todas las fuentes siguientes se embeben **sin modificar** bajo **SIL Open Font License 1.1**. En el caso de fuentes con *Reserved Font Name* (p. ej. Lora y Merriweather), no deben renombrarse ni redistribuirse modificadas bajo ese nombre reservado.

| Familia | Licencia | Aviso de copyright |
| :--- | :--- | :--- |
| Inter *(solo UI)* | `licenses/fonts/Inter-OFL.txt` (SIL OFL 1.1) | Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter). En disco sin modificar; al cargar la UI se enmascara en memoria el rango PUA (`U+E000..=U+F8FF`) para evitar colisiones con Phosphor. |
| JetBrainsMono | `licenses/fonts/JetBrainsMono-OFL.txt` (SIL OFL 1.1) | Copyright 2020 The JetBrains Mono Project Authors (https://github.com/JetBrains/JetBrainsMono) |
| Lora | `licenses/fonts/Lora-OFL.txt` (SIL OFL 1.1) | Copyright 2011 The Lora Project Authors (https://github.com/cyrealtype/Lora-Cyrillic), with Reserved Font Name "Lora". |
| Merriweather | `licenses/fonts/Merriweather-OFL.txt` (SIL OFL 1.1) | Copyright 2020 The Merriweather Project Authors (https://github.com/EbenSorkin/Merriweather4) with Reserved Font Name "Merriweather". |
| Montserrat | `licenses/fonts/Montserrat-OFL.txt` (SIL OFL 1.1) | Copyright 2024 The Montserrat.Git Project Authors (https://github.com/JulietaUla/Montserrat.git) |
| OpenSans | `licenses/fonts/OpenSans-OFL.txt` (SIL OFL 1.1) | Copyright 2020 The Open Sans Project Authors (https://github.com/googlefonts/opensans) |
| Poppins | `licenses/fonts/Poppins-OFL.txt` (SIL OFL 1.1) | Copyright 2020 The Poppins Project Authors (https://github.com/itfoundry/Poppins) |
| Roboto | `licenses/fonts/Roboto-OFL.txt` (SIL OFL 1.1) | Copyright 2011 The Roboto Project Authors (https://github.com/googlefonts/roboto-classic) |

## 3. Iconos

- **Phosphor Icons** (peso Regular) vía `egui-phosphor` — Licencia **MIT / Apache-2.0**.

## 4. Dependencias de Rust (323 crates en Windows x64)

Para dependencias con licencia dual o múltiple (p. ej. `MIT OR Apache-2.0`, `BSD-3-Clause OR Apache-2.0`, `Apache-2.0 / MIT / MPL-2.0` o `MIT OR Apache-2.0 OR Zlib`), Woffices Docs opta por la opción permisiva compatible con MIT (`MIT`, `Apache-2.0`, `BSD-3-Clause`, `CC0-1.0`, `ISC`, `Zlib`, `BSL-1.0`, `Unicode-3.0` o `OFL-1.1`).

| Crate | Versión | Licencia | Repositorio |
| :--- | :--- | :--- | :--- |
| ab_glyph | 0.2.32 | `Apache-2.0` | https://github.com/alexheretic/ab-glyph |
| ab_glyph_rasterizer | 0.1.10 | `Apache-2.0` | https://github.com/alexheretic/ab-glyph |
| accesskit | 0.16.3 | `MIT OR Apache-2.0` | https://github.com/AccessKit/accesskit |
| accesskit_consumer | 0.24.3 | `MIT OR Apache-2.0` | https://github.com/AccessKit/accesskit |
| accesskit_windows | 0.23.2 | `MIT OR Apache-2.0` | https://github.com/AccessKit/accesskit |
| accesskit_winit | 0.22.4 | `Apache-2.0` | https://github.com/AccessKit/accesskit |
| adler2 | 2.0.1 | `0BSD OR MIT OR Apache-2.0` | https://github.com/oyvindln/adler2 |
| ahash | 0.8.12 | `MIT OR Apache-2.0` | https://github.com/tkaitchuck/ahash |
| aho-corasick | 1.1.5 | `Unlicense OR MIT` | https://github.com/BurntSushi/aho-corasick |
| arboard | 3.7.0 | `MIT OR Apache-2.0` | https://github.com/1Password/arboard |
| arc-swap | 1.9.5 | `MIT OR Apache-2.0` | https://github.com/vorner/arc-swap |
| arrayvec | 0.7.8 | `MIT OR Apache-2.0` | https://github.com/bluss/arrayvec |
| ash | 0.38.0+1.3.281 | `MIT OR Apache-2.0` | https://github.com/ash-rs/ash |
| async-trait | 0.1.92 | `MIT OR Apache-2.0` | https://github.com/dtolnay/async-trait |
| autocfg | 1.5.1 | `Apache-2.0 OR MIT` | https://github.com/cuviper/autocfg |
| base64 | 0.23.1 | `MIT OR Apache-2.0` | https://github.com/marshallpierce/rust-base64 |
| bitflags | 2.13.2 | `MIT OR Apache-2.0` | https://github.com/bitflags/bitflags |
| bitpacking | 0.9.3 | `MIT` | https://github.com/quickwit-oss/bitpacking |
| bit-set | 0.6.0 | `MIT/Apache-2.0` | https://github.com/contain-rs/bit-set |
| bit-vec | 0.7.0 | `MIT/Apache-2.0` | https://github.com/contain-rs/bit-vec |
| blake3 | 1.8.9 | `CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception` | https://github.com/BLAKE3-team/BLAKE3 |
| block-buffer | 0.10.4 | `MIT OR Apache-2.0` | https://github.com/RustCrypto/utils |
| bon | 3.10.3 | `MIT OR Apache-2.0` | https://github.com/elastio/bon |
| bon-macros | 3.10.3 | `MIT OR Apache-2.0` | https://github.com/elastio/bon |
| bytemuck | 1.25.2 | `Zlib OR Apache-2.0 OR MIT` | https://github.com/Lokathor/bytemuck |
| bytemuck_derive | 1.12.1 | `Zlib OR Apache-2.0 OR MIT` | https://github.com/Lokathor/bytemuck |
| byteorder | 1.5.0 | `Unlicense OR MIT` | https://github.com/BurntSushi/byteorder |
| byteorder-lite | 0.1.0 | `Unlicense OR MIT` | https://github.com/image-rs/byteorder-lite |
| bytes | 1.12.2 | `MIT` | https://github.com/tokio-rs/bytes |
| cc | 1.11.2 | `MIT OR Apache-2.0` | https://github.com/rust-lang/cc-rs |
| census | 0.4.2 | `MIT` | https://github.com/quickwit-inc/census |
| cfg_aliases | 0.1.1 | `MIT` | https://github.com/katharostech/cfg_aliases |
| cfg_aliases | 0.2.2 | `MIT` | https://github.com/katharostech/cfg_aliases |
| cfg-if | 1.0.5 | `MIT OR Apache-2.0` | https://github.com/rust-lang/cfg-if |
| chrono | 0.4.45 | `MIT OR Apache-2.0` | https://github.com/chronotope/chrono |
| clipboard-win | 5.4.3 | `BSL-1.0` | https://github.com/DoumanAsh/clipboard-win |
| codespan-reporting | 0.11.1 | `Apache-2.0` | https://github.com/brendanzab/codespan |
| com | 0.6.0 | `MIT` | https://github.com/microsoft/com-rs |
| com_macros | 0.6.0 | `MIT` | https://github.com/microsoft/com-rs |
| com_macros_support | 0.6.0 | `MIT` | https://github.com/microsoft/com-rs |
| constant_time_eq | 0.6.2 | `CC0-1.0 OR MIT-0 OR Apache-2.0` | https://codeberg.org/cesarb/constant_time_eq |
| core_detect | 1.0.0 | `MIT/Apache-2.0` | https://github.com/thomcc/core_detect |
| cpufeatures | 0.3.1 | `MIT OR Apache-2.0` | https://github.com/RustCrypto/utils |
| crc32fast | 1.5.5 | `MIT OR Apache-2.0` | https://github.com/srijs/rust-crc32fast |
| crossbeam-channel | 0.5.17 | `MIT OR Apache-2.0` | https://github.com/crossbeam-rs/crossbeam |
| crossbeam-deque | 0.8.8 | `MIT OR Apache-2.0` | https://github.com/crossbeam-rs/crossbeam |
| crossbeam-epoch | 0.9.21 | `MIT OR Apache-2.0` | https://github.com/crossbeam-rs/crossbeam |
| crossbeam-utils | 0.8.23 | `MIT OR Apache-2.0` | https://github.com/crossbeam-rs/crossbeam |
| crunchy | 0.2.4 | `MIT` | https://github.com/eira-fransham/crunchy |
| crypto-common | 0.1.7 | `MIT OR Apache-2.0` | https://github.com/RustCrypto/traits |
| cursor-icon | 1.2.0 | `MIT OR Apache-2.0 OR Zlib` | https://github.com/rust-windowing/cursor-icon |
| darling | 0.24.1 | `MIT` | https://github.com/TedDriggs/darling |
| darling_core | 0.24.1 | `MIT` | https://github.com/TedDriggs/darling |
| darling_macro | 0.24.1 | `MIT` | https://github.com/TedDriggs/darling |
| datasketches | 0.5.0 | `Apache-2.0` | https://github.com/apache/datasketches-rust |
| deranged | 0.5.9 | `MIT OR Apache-2.0` | https://github.com/jhpratt/deranged |
| digest | 0.10.7 | `MIT OR Apache-2.0` | https://github.com/RustCrypto/traits |
| displaydoc | 0.2.7 | `MIT OR Apache-2.0` | https://github.com/yaahc/displaydoc |
| document-features | 0.2.12 | `MIT OR Apache-2.0` | https://github.com/slint-ui/document-features |
| downcast-rs | 2.0.2 | `MIT OR Apache-2.0` | https://github.com/marcianx/downcast-rs |
| dpi | 0.1.2 | `Apache-2.0 AND MIT` | https://github.com/rust-windowing/winit |
| ecolor | 0.29.1 | `MIT OR Apache-2.0` | https://github.com/emilk/egui |
| eframe | 0.29.1 | `MIT OR Apache-2.0` | https://github.com/emilk/egui/tree/master/crates/eframe |
| egui | 0.29.1 | `MIT OR Apache-2.0` | https://github.com/emilk/egui |
| egui_glow | 0.29.1 | `MIT OR Apache-2.0` | https://github.com/emilk/egui/tree/master/crates/egui_glow |
| egui-phosphor | 0.7.3 | `MIT OR Apache-2.0` | https://github.com/amPerl/egui-phosphor |
| egui-wgpu | 0.29.1 | `MIT OR Apache-2.0` | https://github.com/emilk/egui/tree/master/crates/egui-wgpu |
| egui-winit | 0.29.1 | `MIT OR Apache-2.0` | https://github.com/emilk/egui/tree/master/crates/egui-winit |
| either | 1.19.0 | `MIT OR Apache-2.0` | https://github.com/rayon-rs/either |
| emath | 0.29.1 | `MIT OR Apache-2.0` | https://github.com/emilk/egui/tree/master/crates/emath |
| encoding_rs | 0.8.44 | `(Apache-2.0 OR MIT) AND BSD-3-Clause` | https://github.com/hsivonen/encoding_rs |
| epaint | 0.29.1 | `MIT OR Apache-2.0` | https://github.com/emilk/egui/tree/master/crates/epaint |
| epaint_default_fonts | 0.29.1 | `(MIT OR Apache-2.0) AND OFL-1.1 AND LicenseRef-UFL-1.0` | https://github.com/emilk/egui/tree/master/crates/epaint_default_fonts |
| equivalent | 1.0.3 | `Apache-2.0 OR MIT` | https://github.com/indexmap-rs/equivalent |
| erased-serde | 0.4.12 | `MIT OR Apache-2.0` | https://github.com/dtolnay/erased-serde |
| error-code | 3.4.0 | `BSL-1.0` | https://github.com/DoumanAsh/error-code |
| fastdivide | 0.4.2 | `zlib-acknowledgement OR MIT` | https://github.com/fulmicoton/fastdivide |
| fastrand | 2.5.0 | `Apache-2.0 OR MIT` | https://github.com/smol-rs/fastrand |
| fdeflate | 0.3.7 | `MIT OR Apache-2.0` | https://github.com/image-rs/fdeflate |
| find-msvc-tools | 0.1.15 | `MIT OR Apache-2.0` | https://github.com/rust-lang/cc-rs |
| flate2 | 1.1.11 | `MIT OR Apache-2.0` | https://github.com/rust-lang/flate2-rs |
| fnv | 1.0.7 | `Apache-2.0 / MIT` | https://github.com/servo/rust-fnv |
| foldhash | 0.1.5 | `Zlib` | https://github.com/orlp/foldhash |
| foldhash | 0.2.0 | `Zlib` | https://github.com/orlp/foldhash |
| form_urlencoded | 1.2.2 | `MIT OR Apache-2.0` | https://github.com/servo/rust-url |
| frostem | 1.20260821.8 | `BSD-3-Clause` | https://github.com/Xuanwo/frostem |
| fs4 | 0.13.1 | `MIT OR Apache-2.0` | https://github.com/al8n/fs4-rs |
| futures-core | 0.3.34 | `MIT OR Apache-2.0` | https://github.com/rust-lang/futures-rs |
| futures-io | 0.3.34 | `MIT OR Apache-2.0` | https://github.com/rust-lang/futures-rs |
| futures-macro | 0.3.34 | `MIT OR Apache-2.0` | https://github.com/rust-lang/futures-rs |
| futures-sink | 0.3.34 | `MIT OR Apache-2.0` | https://github.com/rust-lang/futures-rs |
| futures-task | 0.3.34 | `MIT OR Apache-2.0` | https://github.com/rust-lang/futures-rs |
| futures-util | 0.3.34 | `MIT OR Apache-2.0` | https://github.com/rust-lang/futures-rs |
| generic-array | 0.14.7 | `MIT` | https://github.com/fizyk20/generic-array.git |
| getrandom | 0.3.4 | `MIT OR Apache-2.0` | https://github.com/rust-random/getrandom |
| getrandom | 0.4.3 | `MIT OR Apache-2.0` | https://github.com/rust-random/getrandom |
| gl_generator | 0.14.0 | `Apache-2.0` | https://github.com/brendanzab/gl-rs/ |
| glow | 0.13.1 | `MIT OR Apache-2.0 OR Zlib` | https://github.com/grovesNL/glow |
| glow | 0.14.2 | `MIT OR Apache-2.0 OR Zlib` | https://github.com/grovesNL/glow |
| glutin | 0.32.3 | `Apache-2.0` | https://github.com/rust-windowing/glutin |
| glutin_egl_sys | 0.7.1 | `Apache-2.0` | https://github.com/rust-windowing/glutin |
| glutin_wgl_sys | 0.6.1 | `Apache-2.0` | https://github.com/rust-windowing/glutin |
| glutin-winit | 0.5.0 | `MIT` | https://github.com/rust-windowing/glutin |
| gpu-alloc | 0.6.2 | `MIT OR Apache-2.0` | https://github.com/zakarumych/gpu-alloc |
| gpu-allocator | 0.26.0 | `MIT OR Apache-2.0` | https://github.com/Traverse-Research/gpu-allocator |
| gpu-alloc-types | 0.3.1 | `MIT OR Apache-2.0` | https://github.com/zakarumych/gpu-alloc |
| gpu-descriptor | 0.3.2 | `MIT OR Apache-2.0` | https://github.com/zakarumych/gpu-descriptor |
| gpu-descriptor-types | 0.2.0 | `MIT OR Apache-2.0` | https://github.com/zakarumych/gpu-descriptor |
| hashbrown | 0.15.5 | `MIT OR Apache-2.0` | https://github.com/rust-lang/hashbrown |
| hashbrown | 0.17.1 | `MIT OR Apache-2.0` | https://github.com/rust-lang/hashbrown |
| hassle-rs | 0.11.0 | `MIT` | https://github.com/Traverse-Research/hassle-rs |
| hexf-parse | 0.2.1 | `CC0-1.0` | https://github.com/lifthrasiir/hexf |
| htmlescape | 0.3.1 | `Apache-2.0 / MIT / MPL-2.0` | https://github.com/veddan/rust-htmlescape |
| icu_collections | 2.4.0 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| icu_locale_core | 2.4.0 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| icu_normalizer | 2.4.0 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| icu_normalizer_data | 2.4.0 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| icu_properties | 2.4.0 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| icu_properties_data | 2.4.0 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| icu_provider | 2.4.0 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| ident_case | 1.0.1 | `MIT/Apache-2.0` | https://github.com/TedDriggs/ident_case |
| idna | 1.1.0 | `MIT OR Apache-2.0` | https://github.com/servo/rust-url/ |
| idna_adapter | 1.2.2 | `Apache-2.0 OR MIT` | https://github.com/hsivonen/idna_adapter |
| image | 0.25.10 | `MIT OR Apache-2.0` | https://github.com/image-rs/image |
| immutable-chunkmap | 2.1.5 | `Apache-2.0 OR MIT` | https://github.com/estokes/immutable-chunkmap |
| indexmap | 2.14.2 | `Apache-2.0 OR MIT` | https://github.com/indexmap-rs/indexmap |
| inventory | 0.3.26 | `MIT OR Apache-2.0` | https://github.com/dtolnay/inventory |
| itertools | 0.14.0 | `MIT OR Apache-2.0` | https://github.com/rust-itertools/itertools |
| itertools | 0.15.0 | `MIT OR Apache-2.0` | https://github.com/rust-itertools/itertools |
| itoa | 1.0.19 | `MIT OR Apache-2.0` | https://github.com/dtolnay/itoa |
| jobserver | 0.1.35 | `MIT OR Apache-2.0` | https://github.com/rust-lang/jobserver-rs |
| khronos_api | 3.1.0 | `Apache-2.0` | https://github.com/brendanzab/gl-rs/ |
| khronos-egl | 6.0.0 | `MIT/Apache-2.0` | https://github.com/timothee-haudebourg/khronos-egl |
| levenshtein_automata | 0.2.1 | `MIT` | https://github.com/tantivy-search/levenshtein-automata |
| libc | 0.2.191 | `MIT OR Apache-2.0` | https://github.com/rust-lang/libc |
| libloading | 0.8.9 | `ISC` | https://github.com/nagisa/rust_libloading/ |
| libloading | 0.9.1 | `ISC` | https://github.com/nagisa/rust_libloading/ |
| litemap | 0.8.3 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| litrs | 1.0.1 | `MIT OR Apache-2.0` | https://github.com/LukasKalbertodt/litrs |
| lock_api | 0.4.14 | `MIT OR Apache-2.0` | https://github.com/Amanieu/parking_lot |
| log | 0.4.35 | `MIT OR Apache-2.0` | https://github.com/rust-lang/log |
| lopdf | 0.34.0 | `MIT` | https://github.com/J-F-Liu/lopdf.git |
| lru | 0.18.5 | `MIT` | https://github.com/jeromefroe/lru-rs.git |
| lz4_flex | 0.14.2 | `MIT` | https://github.com/pseitz/lz4_flex |
| maybe-owned | 0.3.4 | `MIT OR Apache-2.0` | https://github.com/rustonaut/maybe-owned |
| md-5 | 0.10.6 | `MIT OR Apache-2.0` | https://github.com/RustCrypto/hashes |
| measure_time | 0.9.0 | `MIT` | https://github.com/PSeitz/rust_measure_time |
| memchr | 2.8.3 | `Unlicense OR MIT` | https://github.com/BurntSushi/memchr |
| memmap2 | 0.9.12 | `MIT OR Apache-2.0` | https://github.com/RazrFalcon/memmap2-rs |
| memoffset | 0.9.1 | `MIT` | https://github.com/Gilnaa/memoffset |
| minimal-lexical | 0.2.1 | `MIT/Apache-2.0` | https://github.com/Alexhuszagh/minimal-lexical |
| miniz_oxide | 0.8.9 | `MIT OR Zlib OR Apache-2.0` | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| miniz_oxide | 0.9.1 | `MIT OR Zlib OR Apache-2.0` | https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide |
| moxcms | 0.8.1 | `BSD-3-Clause OR Apache-2.0` | https://github.com/awxkee/moxcms.git |
| multiversion_no_op | 1.0.0 | `Apache-2.0 OR MIT` | https://github.com/hsivonen/multiversion_no_op |
| murmurhash32 | 0.4.0 | `MIT` | https://github.com/quickwit-inc/murmurhash32 |
| naga | 22.1.0 | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu/tree/trunk/naga |
| nohash-hasher | 0.2.0 | `Apache-2.0 OR MIT` | https://github.com/paritytech/nohash-hasher |
| nom | 7.1.3 | `MIT` | https://github.com/Geal/nom |
| notify | 9.0.1 | `CC0-1.0` | https://github.com/notify-rs/notify.git |
| notify-types | 2.3.1 | `MIT OR Apache-2.0` | https://github.com/notify-rs/notify.git |
| num-conv | 0.2.2 | `MIT OR Apache-2.0` | https://github.com/jhpratt/num-conv |
| num-traits | 0.2.19 | `MIT OR Apache-2.0` | https://github.com/rust-num/num-traits |
| once_cell | 1.21.4 | `MIT OR Apache-2.0` | https://github.com/matklad/once_cell |
| oneshot | 0.1.13 | `MIT OR Apache-2.0` | https://github.com/faern/oneshot |
| ordered-float | 5.5.1 | `MIT` | https://github.com/reem/rust-ordered-float |
| owned_ttf_parser | 0.25.1 | `Apache-2.0` | https://github.com/alexheretic/owned-ttf-parser |
| ownedbytes | 0.9.0 | `MIT` | https://github.com/quickwit-oss/tantivy |
| parking_lot | 0.12.5 | `MIT OR Apache-2.0` | https://github.com/Amanieu/parking_lot |
| parking_lot_core | 0.9.12 | `MIT OR Apache-2.0` | https://github.com/Amanieu/parking_lot |
| paste | 1.0.15 | `MIT OR Apache-2.0` | https://github.com/dtolnay/paste |
| pdfium-render | 0.8.37 | `MIT OR Apache-2.0` | https://github.com/ajrcarey/pdfium-render |
| percent-encoding | 2.3.2 | `MIT OR Apache-2.0` | https://github.com/servo/rust-url/ |
| pin-project-lite | 0.2.18 | `Apache-2.0 OR MIT` | https://github.com/taiki-e/pin-project-lite |
| piston-float | 1.0.1 | `MIT` | https://github.com/pistondevelopers/float.git |
| pkg-config | 0.3.34 | `MIT OR Apache-2.0` | https://github.com/rust-lang/pkg-config-rs |
| png | 0.18.1 | `MIT OR Apache-2.0` | https://github.com/image-rs/image-png |
| potential_utf | 0.1.6 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| powerfmt | 0.2.1 | `MIT OR Apache-2.0` | https://github.com/jhpratt/powerfmt |
| ppv-lite86 | 0.2.21 | `MIT OR Apache-2.0` | https://github.com/cryptocorrosion/cryptocorrosion |
| presser | 0.3.1 | `MIT OR Apache-2.0` | https://github.com/EmbarkStudios/presser |
| prettyplease | 0.3.0 | `MIT OR Apache-2.0` | https://github.com/dtolnay/prettyplease |
| proc-macro2 | 1.0.107 | `MIT OR Apache-2.0` | https://github.com/dtolnay/proc-macro2 |
| profiling | 1.0.18 | `MIT OR Apache-2.0` | https://github.com/aclysma/profiling |
| pxfm | 0.1.30 | `BSD-3-Clause OR Apache-2.0` | https://github.com/awxkee/pxfm |
| quote | 1.0.47 | `MIT OR Apache-2.0` | https://github.com/dtolnay/quote |
| rand | 0.9.5 | `MIT OR Apache-2.0` | https://github.com/rust-random/rand |
| rand_chacha | 0.9.0 | `MIT OR Apache-2.0` | https://github.com/rust-random/rand |
| rand_core | 0.9.5 | `MIT OR Apache-2.0` | https://github.com/rust-random/rand |
| rangemap | 1.10.0 | `MIT/Apache-2.0` | https://github.com/jeffparsons/rangemap |
| raw-window-handle | 0.6.2 | `MIT OR Apache-2.0 OR Zlib` | https://github.com/rust-windowing/raw-window-handle |
| rayon | 1.12.0 | `MIT OR Apache-2.0` | https://github.com/rayon-rs/rayon |
| rayon-core | 1.13.0 | `MIT OR Apache-2.0` | https://github.com/rayon-rs/rayon |
| redb | 2.6.4 | `MIT OR Apache-2.0` | https://github.com/cberner/redb |
| regex | 1.13.2 | `MIT OR Apache-2.0` | https://github.com/rust-lang/regex |
| regex-automata | 0.4.19 | `MIT OR Apache-2.0` | https://github.com/rust-lang/regex |
| regex-syntax | 0.8.12 | `MIT OR Apache-2.0` | https://github.com/rust-lang/regex |
| renderdoc-sys | 1.1.0 | `MIT OR Apache-2.0` | https://github.com/ebkalderon/renderdoc-rs |
| rfd | 0.15.4 | `MIT` | https://github.com/PolyMeilex/rfd |
| rustc-hash | 1.1.0 | `Apache-2.0/MIT` | https://github.com/rust-lang-nursery/rustc-hash |
| rustc-hash | 2.1.3 | `Apache-2.0 OR MIT` | https://github.com/rust-lang/rustc-hash |
| rustversion | 1.0.23 | `MIT OR Apache-2.0` | https://github.com/dtolnay/rustversion |
| same-file | 1.0.6 | `Unlicense/MIT` | https://github.com/BurntSushi/same-file |
| scopeguard | 1.2.0 | `MIT OR Apache-2.0` | https://github.com/bluss/scopeguard |
| serde | 1.0.229 | `MIT OR Apache-2.0` | https://github.com/serde-rs/serde |
| serde_core | 1.0.229 | `MIT OR Apache-2.0` | https://github.com/serde-rs/serde |
| serde_derive | 1.0.229 | `MIT OR Apache-2.0` | https://github.com/serde-rs/serde |
| serde_json | 1.0.157 | `MIT OR Apache-2.0` | https://github.com/serde-rs/json |
| serde_spanned | 0.6.9 | `MIT OR Apache-2.0` | https://github.com/toml-rs/toml |
| serde_spanned | 1.1.3 | `MIT OR Apache-2.0` | https://github.com/toml-rs/toml |
| serde-tuple-vec-map | 1.0.1 | `MIT` | https://github.com/daboross/serde-tuple-vec-map/ |
| shlex | 2.0.1 | `MIT OR Apache-2.0` | https://github.com/comex/rust-shlex |
| simd-adler32 | 0.3.10 | `MIT` | https://github.com/mcountryman/simd-adler32 |
| simdutf8 | 0.1.5 | `MIT OR Apache-2.0` | https://github.com/rusticstuff/simdutf8 |
| sketches-ddsketch | 0.4.2 | `Apache-2.0` | https://github.com/mheffner/rust-sketches-ddsketch |
| slab | 0.4.12 | `MIT` | https://github.com/tokio-rs/slab |
| smallvec | 1.16.6 | `MIT OR Apache-2.0` | https://github.com/smallvec/smallvec |
| smol_str | 0.2.2 | `MIT OR Apache-2.0` | https://github.com/rust-analyzer/smol_str |
| spirv | 0.3.0+sdk-1.3.268.0 | `Apache-2.0` | https://github.com/gfx-rs/rspirv |
| stable_deref_trait | 1.2.1 | `MIT OR Apache-2.0` | https://github.com/storyyeller/stable_deref_trait |
| static_assertions | 1.1.0 | `MIT OR Apache-2.0` | https://github.com/nvzqz/static-assertions-rs |
| strsim | 0.11.1 | `MIT` | https://github.com/rapidfuzz/strsim-rs |
| syn | 1.0.109 | `MIT OR Apache-2.0` | https://github.com/dtolnay/syn |
| syn | 2.0.119 | `MIT OR Apache-2.0` | https://github.com/dtolnay/syn |
| syn | 3.0.10 | `MIT OR Apache-2.0` | https://github.com/dtolnay/syn |
| synstructure | 0.14.0 | `MIT` | https://github.com/mystor/synstructure |
| tantivy | 0.27.0 | `MIT` | https://github.com/quickwit-oss/tantivy |
| tantivy-bitpacker | 0.27.0 | `MIT` | https://github.com/quickwit-oss/tantivy |
| tantivy-columnar | 0.27.0 | `MIT` | https://github.com/quickwit-oss/tantivy |
| tantivy-common | 0.27.0 | `MIT` | https://github.com/quickwit-oss/tantivy |
| tantivy-fst | 0.5.0 | `Unlicense/MIT` | https://github.com/quickwit-inc/fst |
| tantivy-query-grammar | 0.27.0 | `MIT` | https://github.com/quickwit-oss/tantivy |
| tantivy-sstable | 0.27.0 | `MIT` | https://github.com/quickwit-oss/tantivy |
| tantivy-stacker | 0.27.0 | `MIT` | https://github.com/quickwit-oss/tantivy |
| tantivy-tokenizer-api | 0.7.0 | `MIT` | https://github.com/quickwit-oss/tantivy |
| tempfile | 3.27.0 | `MIT OR Apache-2.0` | https://github.com/Stebalien/tempfile |
| termcolor | 1.4.1 | `Unlicense OR MIT` | https://github.com/BurntSushi/termcolor |
| thiserror | 1.0.69 | `MIT OR Apache-2.0` | https://github.com/dtolnay/thiserror |
| thiserror | 2.0.21 | `MIT OR Apache-2.0` | https://github.com/dtolnay/thiserror |
| thiserror-impl | 1.0.69 | `MIT OR Apache-2.0` | https://github.com/dtolnay/thiserror |
| thiserror-impl | 2.0.21 | `MIT OR Apache-2.0` | https://github.com/dtolnay/thiserror |
| time | 0.3.55 | `MIT OR Apache-2.0` | https://github.com/time-rs/time |
| time-core | 0.1.9 | `MIT OR Apache-2.0` | https://github.com/time-rs/time |
| time-macros | 0.2.32 | `MIT OR Apache-2.0` | https://github.com/time-rs/time |
| tinystr | 0.8.5 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| toml | 0.8.23 | `MIT OR Apache-2.0` | https://github.com/toml-rs/toml |
| toml | 1.2.3+spec-1.1.0 | `MIT OR Apache-2.0` | https://github.com/toml-rs/toml |
| toml_datetime | 0.6.11 | `MIT OR Apache-2.0` | https://github.com/toml-rs/toml |
| toml_datetime | 1.1.3+spec-1.1.0 | `MIT OR Apache-2.0` | https://github.com/toml-rs/toml |
| toml_edit | 0.22.27 | `MIT OR Apache-2.0` | https://github.com/toml-rs/toml |
| toml_parser | 1.1.7+spec-1.1.0 | `MIT OR Apache-2.0` | https://github.com/toml-rs/toml |
| toml_write | 0.1.2 | `MIT OR Apache-2.0` | https://github.com/toml-rs/toml |
| toml_writer | 1.2.0+spec-1.1.0 | `MIT OR Apache-2.0` | https://github.com/toml-rs/toml |
| tracing | 0.1.44 | `MIT` | https://github.com/tokio-rs/tracing |
| tracing-attributes | 0.1.31 | `MIT` | https://github.com/tokio-rs/tracing |
| tracing-core | 0.1.36 | `MIT` | https://github.com/tokio-rs/tracing |
| ttf-parser | 0.25.1 | `MIT OR Apache-2.0` | https://github.com/harfbuzz/ttf-parser |
| typeid | 1.0.3 | `MIT OR Apache-2.0` | https://github.com/dtolnay/typeid |
| type-map | 0.5.1 | `MIT/Apache-2.0` | https://github.com/kardeiz/type-map |
| typenum | 1.20.1 | `MIT OR Apache-2.0` | https://github.com/paholg/typenum |
| typetag | 0.2.23 | `MIT OR Apache-2.0` | https://github.com/dtolnay/typetag |
| typetag-impl | 0.2.23 | `MIT OR Apache-2.0` | https://github.com/dtolnay/typetag |
| unicode-ident | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | https://github.com/dtolnay/unicode-ident |
| unicode-segmentation | 1.13.3 | `MIT OR Apache-2.0` | https://github.com/unicode-rs/unicode-segmentation |
| unicode-width | 0.1.14 | `MIT OR Apache-2.0` | https://github.com/unicode-rs/unicode-width |
| unicode-xid | 0.2.6 | `MIT OR Apache-2.0` | https://github.com/unicode-rs/unicode-xid |
| unwrap-infallible | 1.0.0 | `MIT OR Apache-2.0` | https://github.com/mzabaluev/unwrap-infallible |
| url | 2.5.8 | `MIT OR Apache-2.0` | https://github.com/servo/rust-url |
| utf_types | 1.0.0 | `Apache-2.0 OR MIT` | https://github.com/hsivonen/utf_types |
| utf16string | 0.2.0 | `MIT OR Apache-2.0` | https://github.com/getsentry/utf16string |
| utf8_iter | 1.1.0 | `Apache-2.0 OR MIT` | https://github.com/hsivonen/utf8_iter |
| utf8-ranges | 1.0.5 | `Unlicense/MIT` | https://github.com/BurntSushi/utf8-ranges |
| uuid | 1.29.3 | `Apache-2.0 OR MIT` | https://github.com/uuid-rs/uuid |
| vecmath | 1.0.0 | `MIT` | https://github.com/pistondevelopers/vecmath.git |
| version_check | 0.9.5 | `MIT/Apache-2.0` | https://github.com/SergioBenitez/version_check |
| walkdir | 2.5.0 | `Unlicense/MIT` | https://github.com/BurntSushi/walkdir |
| webbrowser | 1.2.7 | `MIT OR Apache-2.0` | https://github.com/amodm/webbrowser-rs |
| web-time | 1.1.0 | `MIT OR Apache-2.0` | https://github.com/daxpedda/web-time |
| weezl | 0.1.12 | `MIT OR Apache-2.0` | https://github.com/image-rs/weezl |
| wgpu | 22.1.0 | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu |
| wgpu-core | 22.1.0 | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu |
| wgpu-hal | 22.0.0 | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu |
| wgpu-types | 22.0.0 | `MIT OR Apache-2.0` | https://github.com/gfx-rs/wgpu |
| widestring | 1.2.1 | `MIT OR Apache-2.0` | https://github.com/VoidStarKat/widestring-rs |
| winapi | 0.3.9 | `MIT/Apache-2.0` | https://github.com/retep998/winapi-rs |
| winapi-util | 0.1.11 | `Unlicense OR MIT` | https://github.com/BurntSushi/winapi-util |
| winapi-x86_64-pc-windows-gnu | 0.4.0 | `MIT/Apache-2.0` | https://github.com/retep998/winapi-rs |
| windows | 0.52.0 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows | 0.58.0 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows_x86_64_gnu | 0.52.6 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows-core | 0.52.0 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows-core | 0.58.0 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows-implement | 0.58.0 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows-interface | 0.58.0 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows-link | 0.101.0 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows-link | 0.2.1 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows-result | 0.2.0 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows-strings | 0.1.0 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows-sys | 0.101.0 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows-sys | 0.52.0 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows-sys | 0.59.0 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows-sys | 0.61.2 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| windows-targets | 0.52.6 | `MIT OR Apache-2.0` | https://github.com/microsoft/windows-rs |
| winit | 0.30.13 | `Apache-2.0` | https://github.com/rust-windowing/winit |
| winnow | 0.7.15 | `MIT` | https://github.com/winnow-rs/winnow |
| winnow | 1.0.5 | `MIT` | https://github.com/winnow-rs/winnow |
| winreg | 0.56.0 | `MIT` | https://github.com/gentoo90/winreg-rs |
| winresource | 0.1.34 | `MIT` | https://github.com/BenjaminRi/winresource |
| writeable | 0.6.4 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| xml-rs | 0.8.29 | `MIT` | https://github.com/kornelski/xml-rs |
| xxhash-rust | 0.8.21 | `BSL-1.0` | https://github.com/DoumanAsh/xxhash-rust |
| yoke | 0.8.4 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| yoke-derive | 0.8.4 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| zerocopy | 0.8.63 | `BSD-2-Clause OR Apache-2.0 OR MIT` | https://github.com/google/zerocopy |
| zerofrom | 0.1.8 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| zerofrom-derive | 0.1.8 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| zerotrie | 0.2.5 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| zerovec | 0.11.9 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| zerovec-derive | 0.11.7 | `Unicode-3.0` | https://github.com/unicode-org/icu4x |
| zlib-rs | 0.6.8 | `Zlib` | https://github.com/trifectatechfoundation/zlib-rs |
| zmij | 1.0.23 | `MIT` | https://github.com/dtolnay/zmij |
| zune-core | 0.5.3 | `MIT OR Apache-2.0 OR Zlib` | https://github.com/etemesi254/zune-image |
| zune-jpeg | 0.5.15 | `MIT OR Apache-2.0 OR Zlib` | https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg |
