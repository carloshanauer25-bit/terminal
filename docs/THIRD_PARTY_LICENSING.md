# Third-party licensing and branding

This repository is currently evaluating TUIOS at the pinned upstream revision
`82999090e0b950f1cbe608835a666e4199b97cf6` from
https://github.com/Gaurav-Gosain/tuios.

## Current status

- The compatibility workflow checks out upstream TUIOS into a temporary CI
  directory. It does not copy upstream source into this repository or ship an
  upstream binary.
- The product is not affiliated with, endorsed by, or an official distribution
  of TUIOS.
- If TUIOS code or binaries are incorporated into a Terminal Desktop release,
  the release must include the upstream `LICENSE` and `NOTICE` files, plus
  any additional notices/licenses required by the exact components included.
- Keep upstream source changes isolated and documented. Preserve copyright
  notices in copied source files and retain license texts in distributions.
- Do not use TUIOS logos, mascots, product artwork, or branding as Terminal
  Desktop branding without separate permission. The MIT license grants
  copyright permissions, not trademark rights.

## Upstream license review

The pinned TUIOS repository declares the MIT License, copyright (c) 2025
Gaurav Gosain. Its terms permit use, copying, modification, merging,
publication, distribution, sublicensing, and sale, provided the copyright and
permission notice is included in copies or substantial portions of the
software. It is provided "AS IS", without warranties or liability.

The upstream `NOTICE` also identifies code adapted from:

- **Kero** — MIT License, copyright (c) 2026 EGOIST. The notice identifies
  service integration files and awake-hold implementations.
- **go-devicons** — MIT License, copyright (c) 2025 Emmanuel Pilande. The
  notice identifies the sidebar icon tables and lookup.

The native `cmd/guios` application has its own `LICENSE.kero` and `NOTICE`
because it began as a fork of Kero (upstream commit
`db00f287eb7da9fffd9793c6cd81fe7fd26d1302`). If we reuse or bundle that
application, these component-specific files must be reviewed and preserved
too. Do not assume the root TUIOS notice alone covers every GUIOS file.


For the native GUI client, upstream's `cmd/guios/NOTICE` separately records:

- **Kero** (MIT, EGOIST) as the original GUI app codebase; preserve
  `cmd/guios/LICENSE.kero` and its component notice if reusing this code.
- **MyGo** (MIT, EGOIST) and **libghostty-vt** (MIT) as included/linked
  components.
- **JetBrains Mono Nerd Font Mono** under SIL Open Font License 1.1; preserve
  its OFL text and font-specific notices if redistributing the font files.
- Bundled icon sets with different terms: Framework7 Icons (MIT), Meteor
  Icons (MIT), Octicons (MIT), Lucide (ISC), Simple Icons (CC0, while the
  underlying brand logos remain their owners' trademarks), and Pierre Icons
  (MIT). Preserve each set's applicable license and attribution files.

These are the upstream GUIOS notice disclosures, not a completed audit of
all GUIOS2 assets or every transitive module. We must inspect the exact GUI
client variant and files selected for our build before shipping.

## Dependency audit still required before shipping

The upstream `go.mod` contains a large direct and transitive dependency graph.
The MIT root license does not replace the licenses of those dependencies.
Before the first public binary or source bundle, generate a license inventory
for the exact build targets and shipped components, review every dependency
license and embedded asset/font/icon, and ship the resulting notices. Re-run
that audit when dependencies or build tags change.

This document is an engineering compliance checklist, not legal advice or a
guarantee against claims. For a commercial release, have a qualified lawyer
review the final source tree, dependency inventory, product name, trademarks,
and distribution model.
