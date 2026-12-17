# The members of a group are the nodes its tenants can see

* Status: accepted
* Deciders: FAR
* Date: 2026-12-14

## Context

The tag of a group says who sees and writes the group. Nothing tied its member list (`serverList`) to that tag: an actor who sees several tenants (an administrator, a user of tenants A and B) can put a node of tenant B in a group of tenant A, and a change of the tenant of a node or of the tag of a group leaves members outside the tenants of the group. Dynamic groups were already computed under the scope of the group (`DynGroupUpdaterService.computeDynGroup`, see [`28945-tenant-enforcement-at-policy-generation`](28945-tenant-enforcement-at-policy-generation.md)), static groups were not.

The consumers of groups disagreed on such members:

* policy generation filters the targeted nodes by the tenants of the rule only, so an untagged rule on a group of tenant A configured its node of tenant B;
* the LDAP repository filtered the members by the caller in `getNodeGroupOpt` only, so the API listed a group with members that a read of the same group did not return;
* a restricted actor sees part of the members only, and a write of the list it saw removed the others ([#30394](https://issues.rudder.io/issues/30394)).

## Decision

We define `members` of a group as the nodes of its stored list that are accepted, that its own tenants can see, and that the caller can see. Then, the group tenant proxies, `RoTenantNodeGroupRepo` and `WoTenantNodeGroupRepo`, hold two invariants:

* a group that comes out of the repository holds only its `members`;
* a group written through the repository is stored with only its `members`, whatever the actor can see: every write (`create`, `update`, `restore`, `updateSystemGroup`, `updateDynGroupNodes`, `updateDiffNodes`) drops the ids that are not accepted nodes its tenants can see. 

"The tenants of an object can see a node" is one law, `TenantReach` (`tenants/TenantReach.scala`): an object without tag or `Open` reaches every node. It depends on the object and on the node, not on the actor nor on the status of the tenant feature. Policy generation (`RuleValService`: targets, directives, nodes of a rule), the application status of a rule (`RuleApplicationStatusService`), the computation of a dynamic group (`DynGroupUpdaterService.computeDynGroup`, the query runs with the grant `TenantReach.asReadGrant` of the group) and the group proxies all use it.

On top of it, an actor only adds or removes the members it can see: on update and on restore, the members it can not see are kept from the stored group (`WoTenantNodeGroupRepo.replaceVisible`). This holds for dynamic groups too, because the proxy can not tell a list computed from the query from a submitted one (an archive import submits its own); the next dynamic group update replaces the list as a whole. It holds for restore because a restore is not admin-only: the rollback of a single item to an event log (`ItemRollbackRepositoryImpl`) runs with the user's context.

`findGroupWithAnyMember` and `findGroupWithAllMember` search the stored list, so that the deletion or the refusal of a node removes it from every group that stores it.

The LDAP repositories stay tenant-agnostic, as [`28945-tenant-filtering-repository-proxies`](28945-tenant-filtering-repository-proxies.md) requires; `RoLDAPNodeGroupRepository` no longer depends on the node repository. Every service reads and writes groups through the proxies, the system ones with the system context. On 2026-12-14 the raw group storage (`groupRead.storage`, `groupWrite.storage` in `RudderConfig`) has three users: `WoLDAPNodeGroupRepository` itself, `WoTenantNodeGroupRepo` to read the stored group (the law and the members it keeps need the stored state), and `WoLDAPRuleRepository`, which receives it and does not use it.

## Known exception: restoring the group library from a git archive

`ImportGroupLibraryImpl` (`LDAPSwapGroupLibrary.scala`) restores the whole group library from a git archive by swapping the LDAP subtree: it writes the entries directly, through no repository, so the write invariant does not hold for it. Its architecture, an atomic replacement of the whole library by a past state, can not be reconciled with tenants in a correct way. It stays as a system operation for backup and restoration of a backup, documented as such, and only an administrator may run it: on top of the `administration_write` right, `ItemArchiveManagerImpl` refuses every archive import and rollback to an actor without access to all tenants (`TenantCheckLogic.checkAdmin`). This holds because every caller passes the change context of the user asking for the operation: the archive API and page, and the rollback of the whole configuration to an event log (`ModificationService`), which ran it with a system context before. 
It is not a flow for users: the flow for users to move configuration is the archive import and export ([#30147](https://issues.rudder.io/issues/30147)), which goes through the tenant repositories. A group restored that way may store nodes its tenants can not see; reads do not return them, and the next write of the group drops them.

## Consequences

* A node in a group whose tenants can not see it is not a member: it no longer gets the directives of the rules on that group. This is a behaviour change for the changelog.
* Generation, compliance and the API now agree on the members of a group, since they all read them through the same proxy.
* The members of a group read by a restricted actor depend on that actor; a service that needs every member reads with the system context.
* A group imported from an archive loses the ids of nodes not accepted on this server.
