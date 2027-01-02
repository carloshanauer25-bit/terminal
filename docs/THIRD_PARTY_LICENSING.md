# Third-party licensing

The current TUIOS-based engine is derived from the pinned upstream source:

- Repository: https://github.com/Gaurav-Gosain/tuios
- Commit: `82999090e0b950f1cbe608835a666e4199b97cf6`
- Root license: MIT
- Copyright: Gaurav Gosain

## MIT obligations

The MIT license permits use, copying, modification, merging, publication, distribution, sublicensing, and sale. Copies or substantial portions must include the upstream copyright and permission notice. The license provides the software "AS IS", without warranties or liability.

We may maintain and distribute our own derivative, including commercially, provided we satisfy the notice requirement and the licenses of all included dependencies and assets. MIT does not grant upstream trademark rights. Our final product must have its own brand identity and must not imply that it is an official TUIOS release or is endorsed by the upstream maintainer.

## Upstream third-party notices

The pinned upstream root `NOTICE` identifies code adapted from:

- **Kero** — MIT License, copyright (c) 2026 EGOIST. The notice identifies service integration and awake-hold implementations.
- **go-devicons** — MIT License, copyright (c) 2025 Emmanuel Pilande. The notice identifies sidebar icon tables and lookup.

Preserve the upstream `LICENSE` and `NOTICE` files when redistributing the TUIOS-derived engine. Preserve relevant per-file copyright headers and any component-level license files in paths we actually reuse.

## Dependency and asset audit before release

The root MIT license does not relicense TUIOS's direct or transitive dependencies. Before shipping source bundles or binaries:

1. Generate a machine-readable license inventory for the exact TUIOS CLI build and all bundled components.
2. Review direct and transitive Go module licenses, embedded assets, fonts, and icon sets.
3. Include all required license texts and notices in the distribution.
4. Repeat the audit when the pinned TUIOS commit, Go module graph, build tags, assets, or bundled components change.
5. Keep our own code's license and the upstream-derived portions clearly documented.

GUIOS and GUIOS2 are not part of our planned product and are not being built or bundled. Their separate Kero/MyGo/font/icon attribution inventory is therefore not a dependency list for this product.

This is an engineering compliance checklist, not legal advice or a guarantee against claims. A qualified lawyer should review the final source tree, dependency inventory, branding, and distribution model before commercial release.
