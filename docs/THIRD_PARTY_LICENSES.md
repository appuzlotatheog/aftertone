# Third-party software

The lockfiles record exact direct and transitive dependency versions. Preserve the selected dependencies’ notices in distribution.

| Dependency | License families |
| --- | --- |
| Tauri, Wry, Tao, React, Vite, Zustand | Tauri stack MIT / Apache-2.0; React, Vite, Zustand MIT |
| CPAL, Rodio, Symphonia | CPAL Apache-2.0; Rodio MIT / Apache-2.0; Symphonia MPL-2.0 |
| rusqlite, SQLite, reqwest, Lofty | rusqlite MIT; SQLite public domain; reqwest and Lofty MIT / Apache-2.0 |
| Lucide and Inter | Lucide ISC; Inter SIL Open Font License 1.1 |
| Nicotine+ | GPL-3.0-or-later, separately installed |
| Aftertone Nicotine+ observer | GPL-3.0-or-later |

No Nicotine+ code or client binaries are bundled. The small optional Python observer uses the upstream public plugin hook and is distributed under GPL-3.0-or-later. Keep the provided source and license text with it. Original synthetic fixtures are available for reproducing this project’s tests.
