# Remove the `open-rw` tag

* Status: accepted
* Deciders: FAR
* Date: 2026-12-21

## Context

[ADR 29807](29807-library-objects-and-the-two-open-tags.md) split the open tag in two: `open-ro` (everybody sees, only an administrator changes) and `open-rw` (everybody sees, anybody with a write grant changes). `open-rw` was kept for collaborative objects, such as a technique template that every participant clones before use.

An `open-rw` object that feeds policy generation (rule, directive, technique, group, global parameter, campaign) takes effect on the nodes of every tenant, and any tenant writer can change it. A zoneA writer can add its own directive to an `open-rw` rule and target `special:all`: its code then runs as root on the nodes of every tenant. Keeping the tag safe would take a per-type capability that refuses it on effectful objects, or a clamp of the object's reach to the writer's tenants: a second write law for a case no user needs today.

Rudder 9.2.0 to 9.2.2 accept `open-rw` through the API and the technique editor, so it can be stored in LDAP, in jsonb columns, in the configuration repository and in archives.

## Decision

`open-ro` is the only open tag. A user with a tenant grant cannot change an open object; only an administrator (all-tenants grant) can.

* A stored `open-rw` is read as `open-ro`, like the 9.2 beta `open`, and is never written again. Visibility is unchanged, so the monotonic-growth law and the event logs already recorded still hold; only the write right narrows, to administrators. The value is rewritten `open-ro` on the next save of the object.
* An API payload carrying `open-rw` is read the same way, with no error. One codec serves storage and API input, and several decoders (campaigns, properties, technique YAML import) serve both; the tag has no known use, so a client relying on it is unlikely and still gets the safer value.
* rudderc accepts `security: open-rw` in `technique.yml` as a deprecated spelling of `open-ro`: it compiles to `<open-ro/>` with a warning, so a technique written with a 9.2.0 to 9.2.2 editor still compiles after the upgrade.

## Consequences

* The cross-tenant code execution through an `open-rw` object is no longer possible.
* An object an administrator tagged `open-rw` keeps its visibility, but tenant users lose the right to change or delete it.
* A client sending `open-rw` gets `open-ro` back, without an error. The changelog and the upgrade notes state it.
* Until the next save, `open-rw` can remain in storage: the SQL tenant filter keeps matching it as an open tag.
* Collaborative objects have no replacement. Bringing them back needs a write law where the object's effect never exceeds the writer's tenants.
