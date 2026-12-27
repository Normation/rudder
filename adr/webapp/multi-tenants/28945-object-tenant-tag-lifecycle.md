# Object tenant tag lifecycle: creation, change, and monotonic growth

* Status: accepted
* Deciders: FAR
* Date: 2026-07-03

## Context

We must define how a configuration object gets its tenant tag, who may change it, and how historical data
(the event log) stays sound when a tag changes over time. Migration requires that pre-existing (untagged)
objects can be assigned tenants, so tags cannot be made fully immutable from the start.

## Decision

**Creation.** When an object is created without an explicit tag, it inherits the creator's *writable*
tenants (`restrictToWrite.toSecurityTag`), never the read-only ones - a read-only tenant must not leak into a
created object. When the tenant feature is disabled, created objects are `None`. An explicitly provided tag
is still validated: the creator must be able to write it.

**Change.** Only an administrator (all-tenants grant) may change an object's tenant list. A non-admin's
attempt to change the list is ignored and the existing tag kept. This also makes a read-modify-write
round-trip safe: a tenant only ever reads the tenants it owns, so re-saving the object cannot accidentally
drop the tenants it could not see.

**No tag submitted means "unchanged".** For a monotonic object, an update whose submitted object carries no
tag at all keeps the existing one; it never means "remove the tenants". 
Reassignable objects (nodes) are unaffected: for them, clearing the tag is explicit and legitimate.

**Monotonic growth.** An object may only *gain* visibility, never lose it
(`None ⊂ ByTenants(S ⊆ S') ⊂ Open`). To narrow an object's tenants, one duplicates it into a fresh object and
chooses the narrower list at creation time. This law makes event-log filtering sound: record the object's
*pre-change* tag alongside each event and filter event reads by `grant.canSee(T_event)`. Because tags only
grow, `T_event ⊆ T_now`, so anyone who can see an event can currently see the object (no leak), while a
tenant added *after* a change never sees that change's pre-membership values (no historical-value leak).

Three operations may narrow a security tag:

* rolling back one object from an event log puts back the security tag it had
  (`TenantCheckLogic.manageRestore`), provided that the tenants of that tag still exist. The narrowing is logged;
* restoring a git backup replaces a whole library with the security tags stored in the backup. It is reserved
  to administrators, and neither checks that the tenants exist nor logs the narrowing;
* the technique library copies the security tag the file system declares onto the active library, see
  [library objects and the two open tags](29807-library-objects-and-the-two-open-tags.md).

After such a narrowing, an event recorded with the wider security tag stays visible to the tenants that lost
the object.

**Tenant deletion is not cascading, and reusing a tenant id is an intended recovery path.** Deleting a tenant
only removes it from the set of *declared* tenants; objects and nodes already tagged with that id keep their
tag. While the id is undeclared those tags grant no access — `TenantService.refineTenantAccessGrant` strips
undeclared ids from every user grant, so the tagged objects become admin-only. Recreating a tenant with the
**same id** re-links all of them automatically. This is deliberate: it is the recovery path for an
accidentally-deleted tenant, and it is why deletion does not scrub node/object tags. The operational
consequence an administrator must be aware of — and which must therefore be surfaced in the tenant-deletion
UI/API and not left as a silent side effect — is that reusing an id for a **different** customer hands them
the previous tenant's still-tagged objects and nodes; a fresh id must be used in that case.

## Consequences

* Predictable, leak-free creation and admin-only re-scoping.
* An administrator can not drop a tenant from an object: the request is refused, whereas a tenant user's
  attempt to change a security tag is ignored.
* Each event log stores the pre-change security tag of its object. The rows written before 9.2 have none, so
  only an administrator sees them.
* The tenant-deletion dialog of the plugin does not warn about id reuse yet.
