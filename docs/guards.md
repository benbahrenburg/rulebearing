# Guards

Recipes for the guards a team writes by hand, each one a fixture that CI runs with the same commands you run. Copy a block, change the paths, and run the commands under [Prove the rule](#prove-the-rule).

Every YAML block below but [the first](#the-file) is a byte copy of `cookbook/guards/<slug>/rulebearing.yaml`, or of one rule of it, and `cargo xtask lint` fails when one differs ([ADR-0023](adr/0023-documentation-link-and-lint-gates.md)). Each fixture's README says what its graph holds and what each failure exits with ([cookbook/README.md](../cookbook/README.md)).

## The file

One native file groups rules by family. Every dependency-cruiser key keeps its name and its meaning. Each key is in [config.md](config.md).

```yaml skeleton
$schema: https://benbahrenburg.github.io/rulebearing/schema/config-v1.json
extends: rulebearing:recommended # quality rules, every one with a fix
defines: {} # values read from JSON, used as ${name} in any pattern
languages:
  typescript: { tsConfig: { fileName: tsconfig.json } }
rules:
  dependencies: # dependency-cruiser's rule set, whole
    forbidden: [] # an edge or a module that matches is a violation
    allowed: [] # an edge no entry covers is a violation
    required: [] # a module that does not import, or reach, a target is a violation
  layers: [] # shorthand: one forbidden rule per lower-to-higher pair
  independence: [] # shorthand: one $1 fence between sibling folders
  ratchets: [] # a count of edges that may only fall, against a budget file
  elements: [] # ArchUnitNET's select, where and should
  slices: [] # notDependOnEachOther, beFreeOfCycles
  diagrams: [] # adhereTo: a PlantUML component diagram
options:
  doNotFollow: { path: node_modules }
  knownViolations: [] # the baseline; each entry carries expires and owner
allowEmpty: [] # rules allowed to match nothing, by name
```

`rulebearing config convert` moves a dependency-cruiser file to this format without loss. The other direction prints what it dropped.

| Exit code | Meaning ([ADR-0008](adr/0008-exit-code-contract.md)) |
| --- | --- |
| 0 to 255 | The count of errors from a gating reporter: error-severity violations, expired rules and baseline entries, and exceeded ratchets ([ADR-0030](adr/0030-the-reporter-decides-the-error-count-exit.md)) |
| 2 | Also: the run cannot be trusted, such as a vacuous rule or a missing budget |
| 3 | The configuration is invalid, such as an unknown key, a missing decision token or a name in `allowEmpty` that is no rule |

## Anatomy of a rule

Every family shares the same metadata. This is the rule from [`no-circular`](../cookbook/guards/no-circular/README.md):

```yaml guard=no-circular#no-circular
      - name: no-circular
        comment: "A module on a cycle cannot be changed, tested or moved on its own. plan:0005-guard-catalogue"
        fix: "Break the cycle: move the shared code into a module both sides import, or invert one edge behind an interface. Type-only imports do not count."
        severity: error
        from: {}
        to:
          circular: true
          viaOnly: { dependencyTypesNot: [type-only] }
        examples:
          forbidden: ["src/order/order.ts -> src/order/order.ts"]
          allowed: ["src/main.ts -> src/order/order.ts"]
```

| Field | What it does |
| --- | --- |
| `name` | Stable and kebab-case. The baseline and the violation id key on it |
| `comment` | The why, with a decision token, `adr:NNNN` or `plan:<slug>`. `--require-comment-token` makes a rule without one exit 3 |
| `fix` | The imperative to follow when the rule fires |
| `severity` | `error` counts toward the exit code; `warn` and `info` are reported; `ignore` is silent |
| `from`, `to` | Matchers on the resolved path and on the module's and the edge's facts |
| `examples` | Edges `rulebearing test` builds into a synthetic graph, so a rule's pattern is tested like code. Each is one plain edge between two local modules, so a rule about a licence, a package type, instability or a count of dependents carries only `allowed` ones |

`owner`, `expires` and `allowEmpty` appear in [Budgets and exceptions](#budgets-and-exceptions).

## Guard catalogue

| You want to guard | Rule shape | Proven by |
| --- | --- | --- |
| No import cycles, ignoring type-only edges | `to.circular` with `viaOnly` | [`no-circular`](../cookbook/guards/no-circular/README.md) |
| No cycles between folders | `scope: folder` with `to.circular` | [`no-folder-cycles`](../cookbook/guards/no-folder-cycles/README.md) |
| No dead modules | `from.orphan` with entry points excluded | [`no-orphans`](../cookbook/guards/no-orphans/README.md) |
| No import that resolves to nothing | `to.couldNotResolve` | [`not-to-unresolvable`](../cookbook/guards/not-to-unresolvable/README.md) |
| Tests never leak into production | `from.pathNot` and `to.path` lists | [`production-never-imports-tests`](../cookbook/guards/production-never-imports-tests/README.md) |
| Dev-only packages never leak into production | `to.dependencyTypes: [npm-dev]` | [`production-never-uses-dev-dependencies`](../cookbook/guards/production-never-uses-dev-dependencies/README.md) |
| No copyleft licence | `to.license` | [`no-copyleft-in-product`](../cookbook/guards/no-copyleft-in-product/README.md) |
| No stable code leaning on unstable code | `to.moreUnstable` | [`stable-never-depends-on-unstable`](../cookbook/guards/stable-never-depends-on-unstable/README.md) |
| No hub module | `module.numberOfDependentsMoreThan` | [`no-hub-modules`](../cookbook/guards/no-hub-modules/README.md) |
| No shared module with one user | `module.numberOfDependentsLessThan` | [`shared-means-shared`](../cookbook/guards/shared-means-shared/README.md) |
| Layering | `rules.layers`, highest to lowest | [`layers-clean`](../cookbook/guards/layers-clean/README.md) |
| Features and apps stay independent | `rules.independence`, and `$1` in longhand | [`independence-features`](../cookbook/guards/independence-features/README.md) |
| Packages are entered through their index | `$2` and `pathNot` | [`packages-entered-through-index`](../cookbook/guards/packages-entered-through-index/README.md) |
| Client code never imports server code | `$1` and `dependencyTypesNot` | [`ui-never-imports-server`](../cookbook/guards/ui-never-imports-server/README.md) |
| Every route reaches the auth check | `required` with `to.reachable` | [`routes-reach-the-auth-guard`](../cookbook/guards/routes-reach-the-auth-guard/README.md) |
| Every feature hands over its index | `required` with `$1` in `to` | [`features-register-their-public-api`](../cookbook/guards/features-register-their-public-api/README.md) |
| Visibility and sealing | `beInternal`, `beSealed` | [`handlers-are-internal-and-sealed`](../cookbook/guards/handlers-are-internal-and-sealed/README.md) |
| Naming and placement | `areAssignableTo`, `haveNameEndingWith` | [`controllers-are-named-and-placed`](../cookbook/guards/controllers-are-named-and-placed/README.md) |
| Return types | `declaredInTypesThat`, `notHaveReturnType` | [`endpoints-do-not-return-http-response-message`](../cookbook/guards/endpoints-do-not-return-http-response-message/README.md) |
| Immutability | `beImmutable` | [`domain-entities-are-immutable`](../cookbook/guards/domain-entities-are-immutable/README.md) |
| Function names | `haveNameMatching` | [`public-python-functions-are-snake-case`](../cookbook/guards/public-python-functions-are-snake-case/README.md) |
| Bounded contexts stay apart | `rules.slices` over namespaces | [`slices-bounded-contexts`](../cookbook/guards/slices-bounded-contexts/README.md) |
| The same for folders | `rules.slices` over paths, `segments` | [`slices-web-features`](../cookbook/guards/slices-web-features/README.md) |
| The code matches its diagram | `rules.diagrams` | [`diagram-components`](../cookbook/guards/diagram-components/README.md) |
| A count that may only fall | `rules.ratchets` with a budget file | [`ratchet-routes-via-service`](../cookbook/guards/ratchet-routes-via-service/README.md) |
| Accept today's findings, with a deadline | `options.knownViolations` with `expires` | [`baseline-known-violations`](../cookbook/guards/baseline-known-violations/README.md) |
| A temporary rule | `expires` and `owner` | [`expiring-exception-rule`](../cookbook/guards/expiring-exception-rule/README.md) |
| A named exception list kept out of the regex | `defines` from JSON, `${name}` | [`defines-exception-list`](../cookbook/guards/defines-exception-list/README.md) |
| A rule ahead of its first match | `allowEmpty` on the rule | [`allow-empty-by-rule`](../cookbook/guards/allow-empty-by-rule/README.md) |
| The same, for a rule in a dependency-cruiser file | the top-level `allowEmpty` list | [`allow-empty-by-list`](../cookbook/guards/allow-empty-by-list/README.md) |

## Code quality guards

Facts about the graph itself. `rulebearing:recommended` already has a rule for cycles, dead modules and unresolved imports. Three more need no path of yours, and `extends: [rulebearing:recommended, rulebearing:quality]` turns them on: folder cycles, hub modules and copyleft licences ([ADR-0086](adr/0086-rulebearing-quality-is-an-opt-in-preset.md)). The rest name your folders, so copy them and set the paths.

### No cycles, and type-only edges do not count

`viaOnly` requires every edge of the cycle to be other than type-only, so a cycle closed only through `import type` does not fire. Written as `to: { circular: true, dependencyTypesNot: [type-only] }`, the filter applies only to the reported edge. Proven by [`no-circular`](../cookbook/guards/no-circular/README.md).

```yaml guard=no-circular
rules:
  dependencies:
    forbidden:
      - name: no-circular
        comment: "A module on a cycle cannot be changed, tested or moved on its own. plan:0005-guard-catalogue"
        fix: "Break the cycle: move the shared code into a module both sides import, or invert one edge behind an interface. Type-only imports do not count."
        severity: error
        from: {}
        to:
          circular: true
          viaOnly: { dependencyTypesNot: [type-only] }
        examples:
          forbidden: ["src/order/order.ts -> src/order/order.ts"]
          allowed: ["src/main.ts -> src/order/order.ts"]
```

### No cycles between folders

`scope: folder` applies the rule to folders instead of files, so it finds a cycle that no file is on. Proven by [`no-folder-cycles`](../cookbook/guards/no-folder-cycles/README.md).

```yaml guard=no-folder-cycles
rules:
  dependencies:
    forbidden:
      - name: no-folder-cycles
        comment: "Folders are the units people reason about; a cycle between them hides behind file-level green. plan:0005-guard-catalogue"
        fix: "Move the file that closes the folder cycle into the folder it really belongs to."
        severity: warn
        scope: folder
        from: { path: "^src/" }
        to: { circular: true }
        examples:
          allowed: ["src/orders/api.ts -> src/users/names.ts"]
```

### No dead modules

An orphan imports nothing and nothing imports it. Entry points and configuration files are orphans by design, so the rule excludes them by path. Proven by [`no-orphans`](../cookbook/guards/no-orphans/README.md).

```yaml guard=no-orphans
rules:
  dependencies:
    forbidden:
      - name: no-orphans
        comment: "A module nothing imports and that imports nothing is usually dead code. plan:0005-guard-catalogue"
        fix: "Delete the module, import it from where it belongs, or add its path to this rule's from.pathNot if it is an entry point."
        severity: warn
        from:
          orphan: true
          pathNot:
            - "(^|/)\\.[^/]+\\.(js|cjs|mjs|ts|cts|mts|json)$" # dotfiles
            - "\\.d\\.(c|m)?ts$" # type declarations
            - "(^|/)(page|layout|route|loading|error)\\.tsx?$" # framework entry files by convention
            - "(^|/)(vite|vitest|eslint|prettier|next)\\.config\\.(js|cjs|mjs|ts)$"
        to: {}
        examples:
          allowed: ["src/main.ts -> src/orders/total.ts"]
```

### No import that resolves to nothing

Proven by [`not-to-unresolvable`](../cookbook/guards/not-to-unresolvable/README.md).

```yaml guard=not-to-unresolvable
rules:
  dependencies:
    forbidden:
      - name: not-to-unresolvable
        comment: "An import that resolves to nothing fails at run time or hides a missing package. plan:0005-guard-catalogue"
        fix: "Fix the specifier, or add the package to package.json; for a path alias, check tsConfig and enhancedResolveOptions."
        severity: error
        from: {}
        to: { couldNotResolve: true }
        examples:
          allowed: ["src/main.ts -> src/orders/total.ts"]
```

### Tests and dev-only packages stay out of production

Two edges to forbid: production code that imports a test helper, and production code that imports a package only `devDependencies` lists. Matchers read the resolved path, so a path alias does not avoid the fence. Proven by [`production-never-imports-tests`](../cookbook/guards/production-never-imports-tests/README.md) and [`production-never-uses-dev-dependencies`](../cookbook/guards/production-never-uses-dev-dependencies/README.md).

```yaml guard=production-never-imports-tests
rules:
  dependencies:
    forbidden:
      - name: production-never-imports-tests
        comment: "A test helper in a production bundle ships mocks and fixtures to users. plan:0005-guard-catalogue"
        fix: "Move the shared helper into src/ as ordinary code, or keep the import inside the test tree."
        severity: error
        from: { path: "^src/", pathNot: ["\\.(test|spec)\\.[jt]sx?$", "(^|/)__tests__/", "(^|/)test-utils/"] }
        to: { path: ["\\.(test|spec)\\.[jt]sx?$", "(^|/)__tests__/", "(^|/)test-utils/", "(^|/)__mocks__/"] }
        examples:
          forbidden: ["src/orders/service.ts -> src/orders/__tests__/fixtures.ts"]
          allowed: ["src/orders/service.test.ts -> src/orders/__tests__/fixtures.ts"]
```

```yaml guard=production-never-uses-dev-dependencies
rules:
  dependencies:
    forbidden:
      - name: production-never-uses-dev-dependencies
        comment: "A devDependency is absent from a production install. plan:0005-guard-catalogue"
        fix: "Move the package to dependencies in package.json, or move the import into test or build code."
        severity: error
        from: { path: "^src/", pathNot: ["\\.(test|spec)\\.[jt]sx?$", "(^|/)__tests__/"] }
        to: { dependencyTypes: [npm-dev], dependencyTypesNot: [type-only] }
        examples:
          allowed: ["src/orders/service.ts -> src/orders/total.ts"]
```

### No copyleft licence in the product

`license` matches the licence each package declares. Proven by [`no-copyleft-in-product`](../cookbook/guards/no-copyleft-in-product/README.md).

```yaml guard=no-copyleft-in-product
rules:
  dependencies:
    forbidden:
      - name: no-copyleft-in-product
        comment: "The product is distributed under MIT; a copyleft dependency changes that. adr:0019"
        fix: "Replace the package with an MIT, BSD or Apache-2.0 alternative, or keep it in tooling that is never shipped."
        severity: error
        from: { path: "^(apps|packages)/", pathNot: "^packages/tooling/" }
        to: { license: "(GPL|AGPL|LGPL|SSPL)" }
        examples:
          allowed: ["packages/tooling/src/report.ts -> node_modules/copyleft-chart/index.js"]
```

### Stable code does not depend on unstable code

Instability is the outgoing share of a module's edges. `moreUnstable` flags an import of something less stable than the importer. Proven by [`stable-never-depends-on-unstable`](../cookbook/guards/stable-never-depends-on-unstable/README.md).

```yaml guard=stable-never-depends-on-unstable
rules:
  dependencies:
    forbidden:
      - name: stable-never-depends-on-unstable
        comment: "A stable package pulled toward an unstable one inherits its churn. plan:0005-guard-catalogue"
        fix: "Invert the edge behind an interface in the stable package, or move the volatile code up."
        severity: warn
        from: { path: "^packages/(core|domain)/" }
        to: { moreUnstable: true, dependencyTypesNot: [type-only] }
        examples:
          allowed: ["packages/core/src/order.ts -> packages/core/src/money.ts"]
```

### No hubs, and shared code is shared

A rule on `module` counts who imports it. Proven by [`no-hub-modules`](../cookbook/guards/no-hub-modules/README.md) and [`shared-means-shared`](../cookbook/guards/shared-means-shared/README.md).

```yaml guard=no-hub-modules
rules:
  dependencies:
    forbidden:
      - name: no-hub-modules
        comment: "A module with more than 40 dependents is a hidden global. plan:0005-guard-catalogue"
        fix: "Split the module by the concerns its importers use, so each importer depends on one of them."
        severity: warn
        from: {}
        module: { path: "^src/", pathNot: "(^|/)index\\.ts$", numberOfDependentsMoreThan: 40 }
        examples:
          allowed: ["src/features/feature-01.ts -> src/lib/util.ts"]
```

```yaml guard=shared-means-shared
rules:
  dependencies:
    forbidden:
      - name: shared-means-shared
        comment: "Code under shared/ with one importer belongs beside that importer. plan:0005-guard-catalogue"
        fix: "Move the module into the folder of its only importer, or delete it."
        severity: warn
        from: {}
        module: { path: "^src/shared/", numberOfDependentsLessThan: 2 }
        examples:
          forbidden: ["src/shared/format-money.ts -> src/money/currency.ts"]
          allowed: ["src/orders/page.ts -> src/money/currency.ts"]
```

## Convention guards

Where code may live and what it may know about.

### Layers

A lower layer never depends on a higher one. The entry becomes one `forbidden` rule per pair, named by layer number, such as `clean:3-to-1`. `rulebearing config expand` prints them. Proven by [`layers-clean`](../cookbook/guards/layers-clean/README.md).

```yaml guard=layers-clean
rules:
  layers:
    - name: clean
      comment: "Clean architecture: web calls application, application calls domain, never the reverse. plan:0005-guard-catalogue"
      fix: "Depend inward. Put the interface in the lower layer and the implementation in the higher one."
      severity: error
      layers:
        - "^src/web/"
        - "^src/application/"
        - "^src/domain/"
```

### Independence

The shorthand takes a pattern with one capturing group that names the unit. The longhand covers what the shorthand cannot, here an exception list from JSON. Proven by [`independence-features`](../cookbook/guards/independence-features/README.md).

```yaml guard=independence-features
defines:
  legacyApps: { fromJson: eng/legacy-apps.json, select: "apps[*].name" } # joined with | by default
rules:
  independence:
    - name: features-are-independent
      comment: "A feature talks to another feature through packages/, never by import. plan:0005-guard-catalogue"
      fix: "Move the shared code into packages/, or expose it from the feature's public API and register it there."
      severity: error
      pattern: "^apps/web/src/features/([^/]+)/"
  dependencies:
    forbidden:
      - name: no-app-to-app
        comment: "Apps share only packages/ and HTTP; the legacy apps are exempt until their split lands. plan:0005-guard-catalogue"
        fix: "Call the other app over its API, or move the shared code into packages/."
        severity: error
        from: { path: "^apps/([^/]+)/", pathNot: "^apps/(${legacyApps})/" }
        to: { path: "^apps/([^/]+)/", pathNot: "^apps/$1/" }
        examples:
          forbidden: ["apps/web/src/a.ts -> apps/admin/src/b.ts"]
          allowed: ["apps/web/src/a.ts -> apps/web/src/b.ts", "apps/intranet/src/a.ts -> apps/web/src/b.ts"]
```

### Packages are entered through their index

The engine is linear-time and refuses lookaround with exit 3, so the exclusion is a `pathNot` ([ADR-0016](adr/0016-linear-time-regex-and-strict-compat.md)). `$2` keeps a package's own imports legal. Proven by [`packages-entered-through-index`](../cookbook/guards/packages-entered-through-index/README.md).

```yaml guard=packages-entered-through-index
rules:
  dependencies:
    forbidden:
      - name: packages-are-entered-through-index
        comment: "A package's public API is its src/index.ts; deep imports freeze its file layout. plan:0005-guard-catalogue"
        fix: "Export the symbol from the package's src/index.ts and import it from the package name."
        severity: error
        from: { path: "^(apps|packages)/([^/]+)/" }
        to:
          path: "^packages/([^/]+)/src/"
          pathNot:
            - "^packages/$2/" # a package may import its own files
            - "^packages/[^/]+/src/index\\.ts$" # the public entry point
        examples:
          forbidden: ["apps/web/src/form.ts -> packages/ui/src/button/button.ts"]
          allowed:
            - "apps/web/src/page.ts -> packages/ui/src/index.ts"
            - "packages/ui/src/index.ts -> packages/ui/src/button/button.ts"
```

### Client code never imports server code

A type-only import is allowed, because it ships no code. Proven by [`ui-never-imports-server`](../cookbook/guards/ui-never-imports-server/README.md).

```yaml guard=ui-never-imports-server
rules:
  dependencies:
    forbidden:
      - name: ui-never-imports-server
        comment: "Client components must not bundle server code or secrets. plan:0005-guard-catalogue"
        fix: "Call the server through a route handler or a server action; import only types from the server tree."
        severity: error
        from: { path: "^apps/([^/]+)/src/(components|app/.*/client)/" }
        to: { path: "^apps/$1/src/server/", dependencyTypesNot: [type-only] }
        examples:
          forbidden: ["apps/web/src/components/order-list.tsx -> apps/web/src/server/db.ts"]
          allowed: ["apps/web/src/app/orders/page.tsx -> apps/web/src/server/orders.ts"]
```

### Every route reaches the auth check

A `required` rule flags a module that does not import a target. With `reachable: true`, any chain of imports is enough. Proven by [`routes-reach-the-auth-guard`](../cookbook/guards/routes-reach-the-auth-guard/README.md).

```yaml guard=routes-reach-the-auth-guard
rules:
  dependencies:
    required:
      - name: routes-reach-the-auth-guard
        comment: "Every API route is authenticated; an unguarded route is the one that leaks. plan:0005-guard-catalogue"
        fix: "Wrap the handler in withAuth from src/server/auth/guard.ts, or import a middleware that does."
        severity: error
        module: { path: "^apps/web/src/app/api/.*/route\\.ts$", pathNot: "^apps/web/src/app/api/(health|public)/" }
        to: { path: "^apps/web/src/server/auth/guard\\.ts$", reachable: true }
        examples:
          forbidden: ["apps/web/src/app/api/users/route.ts -> apps/web/src/server/users.ts"]
          allowed: ["apps/web/src/app/api/orders/route.ts -> apps/web/src/server/auth/guard.ts"]
```

### Every feature hands over its index

`$1` in `to` is the feature that `module` captured. Proven by [`features-register-their-public-api`](../cookbook/guards/features-register-their-public-api/README.md).

```yaml guard=features-register-their-public-api
rules:
  dependencies:
    required:
      - name: features-register-their-public-api
        comment: "A feature hands the app its index and nothing else; a feature without one has no public API to fence. plan:0005-guard-catalogue"
        fix: "Add an index.ts to the feature's folder, export its entry points there, and import only that from register.ts."
        severity: error
        module: { path: "^apps/web/src/features/([^/]+)/register\\.ts$" }
        to: { path: "^apps/web/src/features/$1/index\\.ts$" }
        examples:
          forbidden: ["apps/web/src/features/orders/register.ts -> apps/web/src/features/orders/orders.ts"]
          allowed: ["apps/web/src/features/cart/register.ts -> apps/web/src/features/cart/index.ts"]
```

## Element, slice and diagram guards

Rules about types, members and functions, in ArchUnitNET's vocabulary. The [generated reference](reference/element-rules.md) lists every key and which language answers it. A key that a language cannot answer exits 3 and names the rule ([ADR-0014](adr/0014-no-invented-cross-language-edges.md)). These families have no `examples`; run them over a graph to see them fire.

### Handlers are internal and sealed

`all`, `any` and `not` combine predicates. Proven by [`handlers-are-internal-and-sealed`](../cookbook/guards/handlers-are-internal-and-sealed/README.md).

```yaml guard=handlers-are-internal-and-sealed
rules:
  elements:
    - name: handlers-are-internal-and-sealed
      comment: "A handler is reached through the mediator, never referenced directly. plan:0005-guard-catalogue"
      fix: "Mark the handler internal sealed. Nothing outside the Application project may name it."
      severity: error
      select:
        kind: class
        where:
          all:
            - haveNameEndingWith: Handler
            - resideInNamespaceMatching: "^Shop\\.Application\\."
            - not: { areAbstract: true }
      should: { all: [{ beInternal: true }, { beSealed: true }] }
      because: "a handler is an implementation detail of the Application project"
```

### Controllers are named and placed

`areAssignableTo` matches a base class or an interface by its full name, also when it is in a package. Proven by [`controllers-are-named-and-placed`](../cookbook/guards/controllers-are-named-and-placed/README.md).

```yaml guard=controllers-are-named-and-placed
rules:
  elements:
    - name: controllers-are-named-and-placed
      comment: "A controller outside Shop.Web.Controllers is not picked up by the route convention. plan:0005-guard-catalogue"
      fix: "Rename the class to end in Controller and move it under Shop.Web.Controllers."
      severity: error
      select: { kind: class, where: { areAssignableTo: "Microsoft.AspNetCore.Mvc.ControllerBase" } }
      should:
        all:
          - haveNameEndingWith: Controller
          - resideInNamespaceMatching: "^Shop\\.Web\\.Controllers"
```

### Endpoints keep to the return types you allow

`declaredInTypesThat` takes a selector of its own. Proven by [`endpoints-do-not-return-http-response-message`](../cookbook/guards/endpoints-do-not-return-http-response-message/README.md).

```yaml guard=endpoints-do-not-return-http-response-message
rules:
  elements:
    - name: endpoints-do-not-return-http-response-message
      comment: "HttpResponseMessage bypasses the result filters. plan:0005-guard-catalogue"
      fix: "Return IResult or ActionResult and let the filters shape the response."
      severity: error
      select:
        kind: method
        where:
          all:
            - declaredInTypesThat: { kind: type, where: { resideInNamespaceMatching: "^Shop\\.Api\\.Endpoints" } }
            - arePublic: true
      should: { notHaveReturnType: ["System.Net.Http.HttpResponseMessage"] }
```

### Entities are immutable

A property must be get-only or init-only. A private setter fails too. Proven by [`domain-entities-are-immutable`](../cookbook/guards/domain-entities-are-immutable/README.md).

```yaml guard=domain-entities-are-immutable
rules:
  elements:
    - name: domain-entities-are-immutable
      comment: "An entity mutated from outside the aggregate skips its invariants. plan:0005-guard-catalogue"
      fix: "Make each property get-only or init-only and each field readonly, and return a new entity from a method that changes one."
      severity: error
      select: { kind: class, where: { resideInNamespaceMatching: "^Shop\\.Domain\\.Entities" } }
      should: { beImmutable: true }
```

### Public Python functions are snake case

In Python, `arePublic` reads the leading underscore. In TypeScript it reads `export`. Proven by [`public-python-functions-are-snake-case`](../cookbook/guards/public-python-functions-are-snake-case/README.md).

```yaml guard=public-python-functions-are-snake-case
rules:
  elements:
    - name: public-python-functions-are-snake-case
      comment: "PEP 8 names for the public surface of the service. plan:0005-guard-catalogue"
      fix: "Rename the function to snake_case, or prefix it with an underscore if it is private."
      severity: error
      select: { kind: function, where: { all: [{ resideInNamespaceMatching: "^svc\\.api\\." }, { arePublic: true }] } }
      should: { haveNameMatching: "^[a-z][a-z0-9_]*$" }
```

### Bounded contexts stay apart

`(*)` captures the name of the slice from the namespace. `ignore` takes that name. Proven by [`slices-bounded-contexts`](../cookbook/guards/slices-bounded-contexts/README.md).

```yaml guard=slices-bounded-contexts
rules:
  slices:
    - name: bounded-contexts-do-not-know-each-other
      comment: "Modular monolith: each context owns its data and talks through the shared kernel. plan:0005-guard-catalogue"
      fix: "Publish an event or a shared-kernel interface instead of referencing the other context."
      severity: error
      matching: "Shop.(*)"
      should: [notDependOnEachOther, beFreeOfCycles]
      ignore: [SharedKernel] # the name (*) captures, not the namespace
```

### The same rule for front-end folders

A path pattern slices TypeScript modules. `segments: 1` makes the folder the slice. Proven by [`slices-web-features`](../cookbook/guards/slices-web-features/README.md).

```yaml guard=slices-web-features
rules:
  slices:
    - name: web-features-are-slices
      comment: "The same rule for the TypeScript front end. plan:0005-guard-catalogue"
      fix: "Move the shared code into packages/."
      severity: error
      matching: "apps/web/src/features/(*)/"
      segments: 1 # the feature's folder; without it each file is its own slice
      should: notDependOnEachOther
```

### The code matches the component diagram

Each component's stereotype is a namespace pattern. A dependency the diagram does not draw is a violation. Proven by [`diagram-components`](../cookbook/guards/diagram-components/README.md).

```yaml guard=diagram-components
rules:
  diagrams:
    - name: matches-the-context-diagram
      comment: "docs/components.puml is the reviewed picture; code follows it. plan:0005-guard-catalogue"
      fix: "Either remove the dependency or change the diagram in the same pull request, with the reason."
      severity: error
      select: { kind: type, where: { resideInAssemblyMatching: "^Shop\\." } }
      adhereTo: docs/components.puml
```

## Budgets and exceptions

The guards that keep the other guards honest over time. Each refuses the cheapest path to green: a ceiling cannot be raised, a baseline entry expires, and an exception has a date and an owner.

### A ratchet: a count that may only fall

Counts the direct edges that match `from` and `to`, with `$1` captures, and compares the count with the ceiling in the budget file, `{ "ceiling": 2 }`. An exceeded ratchet is one error and a missing budget exits 2 ([ADR-0029](adr/0029-ratchets-enforced-by-cruise-and-reported-in-the-summary.md)). `rulebearing count --write` lowers the ceiling to the current count and refuses to raise it. Proven by [`ratchet-routes-via-service`](../cookbook/guards/ratchet-routes-via-service/README.md).

```yaml guard=ratchet-routes-via-service
rules:
  ratchets:
    - name: routes-via-service
      comment: "Route files reach the database through the service layer; the direct edges are being retired. adr:0029"
      fix: "Move the query into apps/<app>/src/server/services and call it from the route."
      owner: "@web-platform"
      from: { path: "^apps/([^/]+)/src/app/.*/(page|route)\\.tsx?$" }
      to: { path: "^apps/$1/src/(server|domain)/" }
      budget: budget.json
```

### A baseline: accept today's findings, each with a deadline

A known finding is reported at severity `ignore`. An entry past its date stops applying, so its finding is an error again and the expired entry is one more ([ADR-0031](adr/0031-a-saved-result-carries-what-the-exit-code-counts.md)). An entry in dependency-cruiser's shape needs `type`, because dependency-cruiser's matching compares it. An id survives an unrelated edit ([ADR-0015](adr/0015-stable-violation-id.md)). Proven by [`baseline-known-violations`](../cookbook/guards/baseline-known-violations/README.md).

```yaml guard=baseline-known-violations
rules:
  dependencies:
    forbidden:
      - name: ui-never-imports-server
        comment: "Server code in a page ships secrets and database clients to the browser. plan:0005-guard-catalogue"
        fix: "Call the server code through a route or a server action; do not import it from a page."
        severity: error
        from: { path: "^apps/[^/]+/src/app/" }
        to: { path: "^apps/[^/]+/src/server/" }
        examples:
          forbidden: ["apps/web/src/app/orders/page.tsx -> apps/web/src/server/db.ts"]
          allowed: ["apps/web/src/app/orders/page.tsx -> apps/web/src/lib/format.ts"]
options:
  knownViolations:
    - id: RB-40dba9c6
      rule: { name: ui-never-imports-server, severity: error }
      expires: 2099-12-31
      owner: "@orders-team"
    - from: apps/web/src/app/users/page.tsx
      to: apps/web/src/server/auth.ts
      type: dependency
      rule: { name: ui-never-imports-server, severity: error }
```

### A temporary rule

`expires` puts a date on a rule and `owner` says who answers for it. The day after the date, the rule is one error from a gating reporter ([ADR-0030](adr/0030-the-reporter-decides-the-error-count-exit.md)). Proven by [`expiring-exception-rule`](../cookbook/guards/expiring-exception-rule/README.md).

```yaml guard=expiring-exception-rule
rules:
  dependencies:
    forbidden:
      - name: no-legacy-http-client
        comment: "The legacy client is being retired; this rule goes when its last caller does. plan:0005-guard-catalogue"
        fix: "Use packages/http instead of packages/legacy-http."
        severity: error
        owner: "@web-platform"
        expires: 2099-12-31
        from: { path: "^packages/", pathNot: "^packages/legacy-http/" }
        to: { path: "^packages/legacy-http/" }
        examples:
          forbidden: ["packages/orders/src/index.ts -> packages/legacy-http/src/index.ts"]
          allowed: ["packages/orders/src/index.ts -> packages/http/src/index.ts"]
```

### An exception list kept out of the regex

`defines` keeps the list in a JSON file with its own owner and review. `rulebearing config expand` prints the substituted alternation. A file that does not exist is a configuration error, exit 3. Proven by [`defines-exception-list`](../cookbook/guards/defines-exception-list/README.md).

```yaml guard=defines-exception-list
defines:
  migratingPackages: { fromJson: eng/migration.json, select: "packages[*]", joinWith: "|" }
rules:
  dependencies:
    forbidden:
      - name: no-legacy-http-client-except-migrating
        comment: "The legacy client is retired; the packages still migrating are listed in JSON with an owner's review. plan:0005-guard-catalogue"
        fix: "Use packages/http; add the package to eng/migration.json only with the owner's review."
        severity: error
        owner: "@web-platform"
        from: { path: "^packages/", pathNot: ["^packages/(${migratingPackages})/", "^packages/legacy-http/"] }
        to: { path: "^packages/legacy-http/" }
        examples:
          forbidden: ["packages/search/src/index.ts -> packages/legacy-http/src/index.ts"]
          allowed: ["packages/billing/src/index.ts -> packages/legacy-http/src/index.ts"]
```

### A rule ahead of its first match

`allowEmpty: true` excuses one rule from liveness. The same rule without it is vacuous and exits 2 ([ADR-0007](adr/0007-vacuous-rules-fail-by-default.md)). Proven by [`allow-empty-by-rule`](../cookbook/guards/allow-empty-by-rule/README.md).

```yaml guard=allow-empty-by-rule
rules:
  dependencies:
    forbidden:
      - name: plugins-stay-apart
        comment: "Plugins are independent; the first one lands next sprint, so this rule matches nothing yet. plan:0005-guard-catalogue"
        fix: "Talk to another plugin through the host API."
        severity: error
        from: { path: "^plugins/([^/]+)/" }
        to: { path: "^plugins/([^/]+)/", pathNot: "^plugins/$1/" }
        allowEmpty: true
        examples:
          forbidden: ["plugins/a/index.ts -> plugins/b/index.ts"]
          allowed: ["plugins/a/index.ts -> plugins/a/util.ts"]
```

### The same excuse for a rule in a dependency-cruiser file

dependency-cruiser's schema refuses `allowEmpty` on a rule, so the native file names it in a top-level list. A name that is no rule exits 3, so an exception cannot outlive its rule ([ADR-0032](adr/0032-liveness-follows-the-configuration-format.md)). The native entry adds `fix` and `examples`, which the dependency-cruiser file cannot hold either. Proven by [`allow-empty-by-list`](../cookbook/guards/allow-empty-by-list/README.md).

```yaml guard=allow-empty-by-list
extends: ./.dependency-cruiser.json
allowEmpty: [plugins-stay-apart]
rules:
  dependencies:
    forbidden:
      - name: plugins-stay-apart
        fix: "Talk to another plugin through the host API."
        examples:
          forbidden: ["plugins/a/index.ts -> plugins/b/index.ts"]
          allowed: ["plugins/a/index.ts -> plugins/a/util.ts"]
```

## Which recipe proves which attribute

| Attribute of a dependency rule | Recipe |
| --- | --- |
| `circular`, `viaOnly` | [`no-circular`](../cookbook/guards/no-circular/README.md) |
| `scope: folder` | [`no-folder-cycles`](../cookbook/guards/no-folder-cycles/README.md) |
| `orphan` | [`no-orphans`](../cookbook/guards/no-orphans/README.md) |
| `couldNotResolve` | [`not-to-unresolvable`](../cookbook/guards/not-to-unresolvable/README.md) |
| `dependencyTypes` | [`production-never-uses-dev-dependencies`](../cookbook/guards/production-never-uses-dev-dependencies/README.md) |
| `dependencyTypesNot` | [`production-never-uses-dev-dependencies`](../cookbook/guards/production-never-uses-dev-dependencies/README.md), [`ui-never-imports-server`](../cookbook/guards/ui-never-imports-server/README.md), [`stable-never-depends-on-unstable`](../cookbook/guards/stable-never-depends-on-unstable/README.md) |
| `license` | [`no-copyleft-in-product`](../cookbook/guards/no-copyleft-in-product/README.md) |
| `moreUnstable` | [`stable-never-depends-on-unstable`](../cookbook/guards/stable-never-depends-on-unstable/README.md) |
| `numberOfDependentsMoreThan` | [`no-hub-modules`](../cookbook/guards/no-hub-modules/README.md) |
| `numberOfDependentsLessThan` | [`shared-means-shared`](../cookbook/guards/shared-means-shared/README.md) |
| `reachable` | [`routes-reach-the-auth-guard`](../cookbook/guards/routes-reach-the-auth-guard/README.md) |
| `$1` | [`independence-features`](../cookbook/guards/independence-features/README.md), [`ui-never-imports-server`](../cookbook/guards/ui-never-imports-server/README.md), [`features-register-their-public-api`](../cookbook/guards/features-register-their-public-api/README.md) |
| `$2` | [`packages-entered-through-index`](../cookbook/guards/packages-entered-through-index/README.md) |
| `pathNot` in place of lookaround | [`packages-entered-through-index`](../cookbook/guards/packages-entered-through-index/README.md) |

## Prove the rule

A rule is code. These commands are its tests, its linter and its documentation.

| Command | Answers |
| --- | --- |
| `rulebearing test` | Does each rule flag its `examples.forbidden` edges and pass its `examples.allowed` ones? |
| `rulebearing config lint --graph <graph>` | Can a rule never match? Is it shadowed by an earlier one? Is a `fix` missing, or a restatement of the name? With `--require-comment-token`, is a decision token missing? |
| `rulebearing explain <rule>` | The rule in a sentence, its reason and fix, and the first edges it matched |
| `rulebearing rules --json` | Every rule with its family, severity and how many modules each side matched |
| `rulebearing cruise --require-comment-token -T err-long` | The gate itself. Every finding prints the rule's `fix` |

## Before you merge a rule

- The `comment` says why and carries `adr:NNNN` or `plan:<slug>`.
- The `fix` is an imperative someone can follow without opening the rule.
- `examples.forbidden` and `examples.allowed` are present, as far as one edge can show the rule, and `rulebearing test` is green. Ratchets, shorthands, and element, slice and diagram rules have no `examples`; `rulebearing count` shows what a ratchet counts.
- `rulebearing rules --json` shows a match on the `from` side, or the rule has `allowEmpty` with the reason in its `comment`.
- `rulebearing config lint` reports nothing.
- A temporary rule or baseline entry has `owner` and `expires`.
- No ratchet ceiling was raised, and no `pathNot` was widened to get green without a decision recorded.
- The rule uses `pathNot` rather than lookaround, and captures rather than duplicated literals.
