# Enforcing the tenant boundary at policy generation

* Status: accepted
* Deciders: FAR
* Date: 2026-07-03

## Context

A tenant tag on a configuration object is a *visibility* filter. The dangerous part is *effect*: a rule
owned by a tenant must not generate policy on another tenant's nodes, nor apply another tenant's directives.
Rule targets (`AllTarget`, groups) and dynamic-group membership can otherwise cross tenant lines even when
the rule itself is only visible to its tenant. Policy generation runs as a system operation (it fetches all
objects), so the read-time tenant filtering does not apply there.

## Decision

Convert a rule's `SecurityTag` into a reach (`TenantReach`: `None`/`Open` → `All`; `ByTenants(ts)` → a read
grant on `ts`) and enforce, when a rule is resolved to nodes during generation:

* **node level (load-bearing):** keep only the targeted nodes whose `security` the rule reaches. This
  is a monotonic clamp on the fully-resolved node set, so it contains any composite target
  (union/intersection/exclusion) and any node wrongly present in a group's `serverList`.
* **target level:** drop simple targets the rule cannot see: groups of other tenants and untagged groups. The
  special targets (`AllTarget` etc.) are `open-ro` since
  [ADR 29807](29807-library-objects-and-the-two-open-tags.md), so a tenant rule can use them. The web interface
  and the API save the targets of a rule as one composite target, which this filter does not look into: only the
  node level limits the targets of these rules.
* **directive level:** drop directives the rule does not share a tenant with.

Dynamic-group membership is computed under the **group's own** tenant scope, so a group only ever contains
nodes its tenants can see, regardless of who triggers the update.

Untagged/admin objects map to the `All` reach, so admin rules and non-tenant deployments are unaffected.

## Consequences

* The node-level filter is the actual guarantee; the target- and directive-level filters add consistency.
* For a tenant rule, `AllTarget` means "all the nodes of my tenants".
* The `NodeFact`-derived data needed at generation (is-policy-server + tenant tag) travels as a single
  `NodeSecurityInfo` per node rather than as two parallel maps.
* The "applied" status of a rule (`RuleApplicationStatusService`) uses the same node-level filter, so it agrees
  with generation on the nodes of a rule.
