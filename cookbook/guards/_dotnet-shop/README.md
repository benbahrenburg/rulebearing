# The sample .NET solution

Source for the graphs of the element, slice and diagram recipes. [`extract.sh`](../extract.sh) builds each project and extracts its assembly; the graphs are committed in the fixtures, so running a recipe needs no .NET SDK.

- Plan: [plan 0005, Step 8](../../../docs/plans/implemented/0005-guard-catalogue.md#step-8-the-element-slice-and-diagram-recipes-5d-after-wave-2s-engine)
- Decision: [ADR-0011](../../../docs/adr/0011-read-dotnet-assemblies-not-source.md)

| Project | Recipe |
| --- | --- |
| `Shop.Application` | [`handlers-are-internal-and-sealed`](../handlers-are-internal-and-sealed/README.md) |
| `Shop.Web` | [`controllers-are-named-and-placed`](../controllers-are-named-and-placed/README.md) |
| `Shop.Api` | [`endpoints-do-not-return-http-response-message`](../endpoints-do-not-return-http-response-message/README.md) |
| `Shop.Domain` | [`domain-entities-are-immutable`](../domain-entities-are-immutable/README.md) |
| `Shop.Modules` | [`slices-bounded-contexts`](../slices-bounded-contexts/README.md), [`diagram-components`](../diagram-components/README.md) |

The plan names ArchUnitNET's `TestAssembly` as the source. It declares no handler, controller, endpoint or entity, so every recipe over it would be vacuous. This solution is original and MIT. It breaks each rule once on purpose, so it is in neither `Rulebearing.slnx` nor the C# lint.
