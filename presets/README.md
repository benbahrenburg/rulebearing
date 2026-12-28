# Presets

Bundled rule sets a config `extends` ([design § The native format](../docs/artifacts/design.md#the-native-format), [§ What stays honest across the boundary](../docs/artifacts/design.md#what-stays-honest-across-the-boundary), [FR-CFG-06](../docs/prd.md#fr-cfg-06), [FR-REACH-04](../docs/prd.md#fr-reach-04)). They are embedded in the binary at build time by `rb-config`.

| Preset | Content | Lands in |
| --- | --- | --- |
| `dependency-cruiser/configs/recommended`, `recommended-strict`, `recommended-warn-only` | dependency-cruiser 18.2.0's bundled presets, verbatim | Wave 1 |
| `rulebearing:typescript`, `rulebearing:dotnet`, `rulebearing:python`, `rulebearing:java` | per-language default excludes and orphan exclusions (and, for TypeScript, the npm and Node rules and resolver settings) | Waves 1 and 2, plan 0006 |
| `rulebearing:recommended` | composes the four per-language presets, with the union of their exclusions; a single-language repository writes `extends: [rulebearing:<language>, rulebearing:recommended]` | Waves 1 and 2 |
| `rulebearing:quality` | three quality guards that hold for any layout (folder cycles, hub modules, copyleft licences), off by default; what was measured to choose them is in [PRESET-DECISION.md](../cookbook/guards/PRESET-DECISION.md) ([ADR-0086](../docs/adr/0086-rulebearing-quality-is-an-opt-in-preset.md)) | Plan 0005 |
| `rulebearing:java-coding-rules` | ArchUnit's `GeneralCodingRules`, `DependencyRules` and `ProxyRules` as ten element rules over compiled Java (standard streams, generic exceptions, field injection, deprecated API, old date classes and so on), off by default; each selects every class, so none is vacuous on a build that has any | Plan 0006 |
| `rulebearing:nextjs`, `rulebearing:clean-architecture`, `rulebearing:django`, `rulebearing:fastapi`, `rulebearing:vertical-slices` | framework opinions, off by default, each documented in [frameworks/README.md](frameworks/README.md) | Wave 3 |
