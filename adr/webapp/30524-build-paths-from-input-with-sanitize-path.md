# Build file paths from input with sanitizePath

* Status: accepted
* Deciders: FAR
* Date: 2027-01-01

## Context

Rudder must be resistant to path traversal for any file paths from values that come from outside: category, ID and version of a technique, name of an uploaded file, campaign ID, name of an inventory. A security function is only useful if the simplest way to call it is the right one, but we had two overloaded versions of `FileUtils.sanitizePath(baseFolder, paths*)` with different semantics.

## Decision

`FileUtils.sanitizePath(baseFolder, paths*)` is the only way to get a file from a base directory and an input. It has no variant.

What it does:

* **Split on `/`**: each argument can be a name or a path, and callers neither join nor split, so that is valid: `sanitizePath(techniquesDir, "ncf_techniques/web", techniqueId.serialize)`.
* **Leading, trailing and repeated `/` are ignored**, so an absolute path is read from the base, and `/` is the base itself.
* **An empty argument, `.`, `..`, `\` and NUL are errors**. `..` is refused even when the path stays in the base. An empty argument is a missing value, and ignoring it would designate the parent directory.
* **Check the real path**: symlinks are resolved in the base and in the file, up to the deepest ancestor that exists, and the result must be in the base. The check on names can't see links, so both checks are needed. A link whose target is in the base is accepted, and the base or the file may not exist yet.
* **Refuse a link that can't be resolved**: a dangling link or a loop is an error. Writing to a dangling link creates its target, which can be anywhere.
* **Fail in the error channel**: an invalid name and a file out of the base are `SecurityError`. A link that can't be resolved and a name that the file system can't encode are `SystemError`.

What callers do:

* **Put in the base all the directories that don't come from an input**: `repository / "techniques"`, not `repository`. The function only guarantees that the file is in the base, so with `repository` a link could lead from `techniques` to another directory of the repository.
* **Use the returned file as is**: it is the real path. To add another input to it, call `sanitizePath` again with that file as the base.

## Consequences

* We don't have the knowledge that each part of the argument is a unique directory or file, by design of the API. If you need that, check the value with `isPathElement` first.
* A dangling link is listed by the file manager but can't be deleted from it. It has to be removed on the server or in git.
* Since the returned file is the real path, deleting a link that leads into the base deletes its target.
* `/` gives the base directory. A caller for which this is dangerous, like a deletion, has to refuse it.
* The check is done once, before the file is used. It doesn't protect from someone who can change the directory between the two, nor from hard links, which have no target to resolve. Both need write access to the directory on the server.
* Other characters are accepted in names, newlines included: a log or a command that uses a name has to escape it.
* Nothing enforces the use of `sanitizePath`: a path can still be built by concatenation, and review is the only safeguard.
