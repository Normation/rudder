# 200 — Persistence: repositories

Every piece of persisted data goes through a repository, which is the *single
point of change* for that data. Nothing else reads or writes the underlying store
(LDAP, git, DB, files) directly.

## Shape of a repository

- A trait (the port) declares the API in domain terms, returning `IOResult[...]`
  for every operation (all persistence is effectful — see [`300`](300-effects-zio-ioresult.md)).
- One or more `*Impl` adapters implement it against a concrete store.
- It is wired by constructor in `RudderConfig` (see [`102`](102-traits-and-dependency-injection.md)).

```scala
trait PropertiesRepository {
  def getNodeProps(nodeId: NodeId)(using qc: QueryContext): IOResult[Option[ResolvedNodePropertyHierarchy]]
  def saveNodeProps(props: Map[NodeId, ResolvedNodePropertyHierarchy]): IOResult[Unit]
  def deleteNode(nodeId: NodeId): IOResult[Unit]
}
```

## API speaks the domain, not the storage

- Inputs and outputs are typed domain objects, never raw rows/JSON/LDAP entries.
- Parsing storage → domain and serializing domain → storage happens *inside* the impl.
  Callers never see the wire/storage format.
- Security context (e.g. `QueryContext` carrying tenant scoping) is part of the
  signature where access must be restricted (see [`600`](600-security-in-depth.md)).

## The repository owns the consistency of its data

A developer who writes a service must not have to remember a rule of the data: every path
to the storage goes through the repository, and the repository enforces the rule.

- **Each write enforces all the invariants itself.** The check is a private method of the
  implementation. A `checkXxx(id): IOResult[Unit]` in the trait means that callers have to
  think of it.
- **A service calls the repository first, then runs its other effects** (groups, files,
  hooks, notifications). This includes the objects that the repository does not know: it
  is the one that says so.
- **Other effects use what the repository returned**, not the identifier received as input.
  When it knows no such object, there is nothing to return, but it has accepted the ID.
- **When an effect must come before the write** (a pre-deletion hook), the repository or
  the domain law returns a decision, and the effect runs from that decision. In 9.2 and
  later, `TenantCheckLogic.decideDelete` does that.

```scala
// no: the next service that deletes a node will miss the check
for {
  _ <- nodeFactRepo.checkId(id)
  _ <- cleanUpGroups(id)
  _ <- nodeFactRepo.delete(id)
} yield ()

// yes: `delete` refuses the ID, and nothing else runs
for {
  deleted <- nodeFactRepo.delete(id)
  _       <- cleanUpGroups(deleted)
} yield ()
```

Origin: a node ID that differs only by case from a known one is refused by
`CoreNodeFactRepository`. The removal of a node ran its clean-up actions for an ID that the
repository did not know, without asking it, so removing `ROOT` deleted the system rules of
`root` (#30469).

## Split read and write at the interface (`Ro*` / `Wo*`)

Separate read-only and write-only operations into distinct traits, prefixed
`Ro`/`Wo` — e.g. `RoNodeGroupRepository` (reads) and `WoNodeGroupRepository` (writes).

- **Why:** it's design hygiene. Splitting forces you to think about the *real scope of
  access* a caller needs, and lets you hand a component read-only capability without
  also granting writes (defense in depth, see [`600`](600-security-in-depth.md)).
- **The more complex / sensitive the data, the more this matters.** For a trivial
  store a single trait is fine; for a central aggregate, split it.
- This is *not* full CQRS. There's no separate read/write model or eventual
  consistency. The same `*Impl` typically implements both traits (and the write
  impl usually needs read access anyway).

```scala
trait RoNodeGroupRepository { def get(id: NodeGroupId): IOResult[Option[NodeGroup]]; /* ... */ }
trait WoNodeGroupRepository { def update(g: NodeGroup): IOResult[Unit];             /* ... */ }
class NodeGroupRepositoryImpl(...) extends RoNodeGroupRepository with WoNodeGroupRepository { ... }
```

## Optional dedicated persistence layer

A repository may directly contain its storage logic. When the complexity warrants it,
it can instead delegate to a dedicated persistence/storage layer — e.g.
`NodeFactRepository` is backed by a separate `NodeFactStorage`
(`rudder-core/.../facts/nodes/`). This split is optional: introduce it only when
the storage concerns are genuinely complex enough to earn the extra indirection.
Default to the simpler single-trait repository.

## Do / don't

- **Do** funnel all reads/writes of a given dataset through its one repository.
- **Do** return `IOResult[Option[A]]` for "maybe absent", `IOResult[A]` for
  "must exist or fail", `IOResult[Unit]` for writes.
- **Don't** scatter store access across services. If two places touch the same data
  directly, one of them should be calling the repository instead.
- **Don't** leak storage types (LDAP entries, SQL rows, JSON) out of the impl.

Schema and data migrations are not done here ad hoc — the app migrates itself at
startup through the bootstrap-checks pipeline (self-managed integrity, async where
possible). See [`104`](104-bootstrap-and-migrations.md).
