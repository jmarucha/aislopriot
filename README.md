# aislopriot

**aislopriot** is an unofficial Rust + `egui` (`eframe`) fork/port of [GNOME AisleRiot](https://gitlab.gnome.org/GNOME/aisleriot), featuring over 80 solitaire card games powered by the original AisleRiot Scheme game definitions (`games/*.scm`) running on the embedded [s7 Scheme](https://ccrma.stanford.edu/software/snd/snd/s7.html) interpreter.

The original C/GTK UI has been removed and replaced with a standalone Rust/`egui` frontend.

## Screenshots

![aislopriot screenshot 1](data/screenshots/screen1.png)
![aislopriot screenshot 2](data/screenshots/screen2.png)

## Building & Running

```bash
cargo run --release
```

To run tests:

```bash
cargo test
```

## License & Attribution

**aislopriot** as a whole is licensed under the **GNU General Public License v3.0 or later (GPL-3.0-or-later)**. See [LICENSE](LICENSE) / [COPYING.GPL3](COPYING.GPL3) and [COPYING.README](COPYING.README) for details.

- **Original GNOME AisleRiot** (game scripts in `games/`, icons in `data/icons/`, original design):
  Copyright © the GNOME AisleRiot authors (see [AUTHORS](AUTHORS)), licensed under **GPL-3.0-or-later**.
  Upstream: <https://gitlab.gnome.org/GNOME/aisleriot>
- **Card Decks (`cards/`)**:
  Licensed under GPL-3.0-or-later, LGPL-3.0-or-later, CC0, CC-BY 3.0/4.0, OFL 1.1, DejaVu, and Public Domain. See individual `cards/README.*` files and the `COPYING.*` files in the repository root for full copyright notices and attribution.
- **s7 Scheme (`csrc/s7.c`, `csrc/s7.h`)**:
  Copyright © Bill Schottstaedt and contributors, licensed under **0BSD**.
