# An archive import is decided as a whole by the tenant repositories before any write

* Status: accepted
* Deciders: FAR
* Date: 2026-12-19

## Context

The zip archive API ([#30147](https://issues.rudder.io/issues/30147)) exported and imported with a system context: a token restricted to some tenants exported every object, and imported techniques, directives, groups, rules and categories with no tenant check.

An import writes many objects of several kinds, and some of them are containers of others (technique categories, active techniques, group and rule categories). Checking each object when it is written refuses the import halfway: the objects written before the refused one stay. A check of the whole archive done by the archive service, before writing, would apply the tenant law a second time next to `TenantCheckLogic` and the tenant proxies ([`28945-tenant-filtering-repository-proxies`](28945-tenant-filtering-repository-proxies.md)), and the two copies would drift.

## Decision

The export reads in the caller's query context, through the tenant proxies: an object requested by id that the caller can not see is "not found", a dependency it can not see is left out, a group lists its members the caller sees ([`30394-group-members-and-tenants`](30394-group-members-and-tenants.md)).

The import runs in the caller's change context, in two phases: it decides every object of the archive, then writes them if none is refused. A refusal does not stop the decision phase: the import fails with the list of every refused object, and writes nothing.

A decision is the authorization part of a tenant-scoped write, without the write:

* `TenantCheckLogic` gives `decideSave`, `decideSaveAndMove` and `decideUpdateAndMove`, which return the object with the tag the law gives it, or the refusal. The matching `manage*` operations run their action on that same decision, so a decision and its write apply one law;
* each tenant proxy and tenant technique writer implements a `*WriteDecider` trait (`repository/WriteDeciders.scala`) with the lookups it does for the write: the stored object read with the system context, the container read with the actor's context. Only the tenant implementations exist, and the archive service takes each repository as `Wo* & *WriteDecider`, so it can not be wired to a raw repository;
* a container that the same archive creates does not exist yet when it is decided: the archive service passes it as `pending`, a `DestinationContainer` with the tag it will be written with. A destination is looked up in the stored containers first, then in `pending`; a destination in neither is refused.

An object identical to the stored one as the actor sees it is not a write: it is left out of both phases and needs no write access, so an account can import back its own export. Tags are compared reduced to the tenants the actor sees, on both sides, because an export reduces them. The members of a group are compared by the group proxy (`keepsStoredMembers`), as its write would store them, so an archive made before #30394 is not a change for nodes its groups no longer hold. An object the actor can not read is never found identical, so an import does not tell the content of the objects it can not see.

The objects of an archive are written through the tenant repositories and the tenant technique writers, techniques as their raw files (`TechniqueWriter.writeTechniqueFiles`). A technique declares its tag in its files, so a declared tag that the law would change is refused instead of being written with another tag. The archive holds no tag for a group category: a created one gets the tenants the actor may write, an updated one keeps its stored tag.

## Consequences

* The tenant law of a write has one implementation, used by the API, the UI and the import. A new kind of object in archives needs a decider on its tenant repository; the archive service decides no write itself.
* The write phase goes through the `manage*` operations, which decide again: a change between the two phases (another user's write, a tag change) can refuse a write after earlier ones succeeded. The import is not a transaction; the decision phase makes such a failure a race, not the normal way an import is refused.
* An import costs one more read of each stored object and container than its writes.
* The raw repositories are no longer used by archive import and export.
