# 301 — Error model: `RudderError`

All failures flow through one error channel: `RudderError`. This lets modules
compose seamlessly (`IOResult`/`PureResult` both fail with `RudderError`). Each
*module* still defines its own domain error subtype for meaningful semantics.

## Nominal cases, errors, defects

The classification is
[principle 9](../rudder-principles/SKILL.md#9-classify-outcomes-deliberately-nominal--error--defect)
(source: the talk "Systematic error management in application", DevoxxFR 2021,
F. Armand). In Scala:

- **nominal**: in the success type, an `Option` or an ADT; `getUser(id): IOResult[Option[User]]`
  answers "no such user" with `None`;
- **error**: a `RudderError` in the error channel of `PureResult`/`IOResult`;
- **defect**: not in any type; the program stops (below).

The boundary between error and defect is chosen per sub-system. A JVM
`SecurityException` is an expected error inside the JS engine
(`execScript(js): IOResult[String]`, user-supplied scripts) and a defect everywhere else.

### Handling defects: crash, don't catch

- Don't wrap out-of-model `Throwable`s into the error channel to "keep going".
  `IOResult.attempt` is for recoverable exceptions (DB/FS/network) → `SystemError`.
  It is not for fatal `Error`s like `OutOfMemoryError`: those are defects that must
  kill the app (a global `Thread.setDefaultUncaughtExceptionHandler` logs and cleans up
  before exit).
- For a ZIO defect that genuinely can't be handled, fail fast (`.orDie`) rather than
  inventing a bogus nominal/error value.

## The base trait (`utils/.../ZioCommons.scala`, `object errors`)

```scala
trait RudderError {
  def msg: String                                   // what went wrong
  def fullMsg: String = getClass.getSimpleName + ": " + msg
}
```

## Built-in errors

- `SystemError(msg, cause: Throwable)` — produced by `IOResult.attempt`; wraps a thrown
  exception with a readable, trimmed stack (only `com.normation` frames).
- `Unexpected(msg)` — "I wasn't expecting that value".
- `Inconsistency(msg)` — a business-logic inconsistency. `Either[String, _].toIO`
  becomes an `Inconsistency`.
- `Chained(hint, cause)` — adds context while preserving the underlying error.
- `Accumulated(NonEmptyList[E])` — many errors at once (e.g. validating a collection);
  has `.deduplicate`.
- `SecurityError` (trait) — a failure caused by a security concern; prints as
  `SecurityError: …` (see [`600`](600-security-in-depth.md)).

## One common super-trait — on purpose

We use a single `RudderError` super-trait for the whole app rather than separate,
unrelated error hierarchies per sub-system. This is a deliberate choice:

- it lets the compiler automatically categorize results — no boilerplate
  transformers to map between error types at every call;
- shared tooling (`Chained`, `SystemError`, `notOptional`, `chainError`, `accumulate`)
  works on *all* errors, written once;
- in practice `Chained` is enough for trans-system cases, and the rare specific need is
  a cheap ad-hoc combinator.

So: don't introduce a parallel error hierarchy with no common supertype. Define
domain subtypes *of* `RudderError`. (If Rudder were split into separately-compiled
services, a shared error lib would be the equivalent.)

## Define a domain error per module

A bounded context defines its own subtype(s) so callers can pattern-match meaningfully:

```scala
sealed trait CampaignError extends RudderError
object CampaignError {
  final case class NotFound(id: CampaignId) extends CampaignError { def msg = s"Campaign '${id.value}' not found" }
  final case class Invalid(msg: String)     extends CampaignError
}
```

Keep it small and specific; don't invent a subtype for every line. Reuse
`Inconsistency`/`Unexpected` for one-off generic cases.

## Who reads the message

Principle 9 names three audiences; in Rudder each has its usual channel:

- **end users**: parse and validation errors (`201`), naming the offending value and
  what to give instead;
- **ops**: `SystemError` from `IOResult.attempt`, with enough to fix the environment
  (path, host, connection);
- **developers**: defects, with the stack and the state needed to fix the model.

When an error crosses a sub-system boundary, add a hint with `chainError` rather than
leaking a raw lower-level cause.

## Adding context: `chainError`

Wrap an error with a hint as it bubbles up, instead of constructing strings by hand:

```scala
repo.load(id).chainError(s"Error while loading rule '${id.value}'")   // on ZIO and on Either
```

This yields a `Chained` whose `fullMsg` reads `hint; cause was: <cause.fullMsg>`.

## Accumulating errors

When processing many items and you want *all* failures, not the first, use the
accumulation helpers in `object errors`:

```scala
items.accumulate(parseOne)        // Iterable[A] => IOResult[List[B]], errors -> Accumulated
results.accumulate                // Iterable[PureResult[A]] => PureResult[List[A]]
```

This is how "parse, don't validate" surfaces every problem at once
(see [`201`](201-parse-dont-validate.md)).

## Guidance

- **Fail with a value, don't throw.** Throwing is only for the inside of
  `IOResult.attempt`, which converts a *recoverable* exception to `SystemError`.
- Operators read `fullMsg`.
- Add context with `chainError` rather than rebuilding messages.
- Don't over-model: a couple of domain subtypes per context is plenty.
- **Keep good error handling on the path of least resistance.** If it isn't easy and
  boilerplate-free, it won't be done consistently — that's why the combinators in
  `object errors` exist; prefer them (and add small ones) over ad-hoc handling.
