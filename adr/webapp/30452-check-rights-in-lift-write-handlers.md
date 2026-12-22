# Check rights on the server in every Lift handler that writes

* Status: accepted
* Deciders: FAR
* Date: 2026-12-22

## Context

Our Spring Security configuration checks nothing on Lift's ajax endpoints: they live under `/lift/`, which falls in the `/**` `permitAll` rule of `applicationContext-security.xml`. A Lift function registered in a session therefore runs as soon as a request of that session sends its id, and the Scala code of the function is the only authorization. Lift runs the function with the request variables of the page render, so `CurrentUser` inside a callback is the user who loaded the page.

Rights are checked at the edge, so a Lift snippet is the only place where a UI write can be refused.

Security audits advice to harden that part like done in [#30452](https://issues.rudder.io/issues/30452).

## Decision

* **Server-side check**: a Lift function that writes is either registered only for a user who has the right, or checks the right when it runs.
**`CurrentUser` read on the Lift request thread**: `guard` reads the rights from `CurrentUser` before the action runs and never inside a ZIO effect, where [ADR 28452](28452-avoid-currentuser-for-querycontext-in-lift-snippets.md) shows that the lookup finds no user. The actor named in the refusal log comes from the caller's `QueryContext`, so a snippet that uses `guard` gets it through `SecureDispatchSnippet`, as ADR 28452 prescribes.
* **Check in the function that writes**: when several handlers reach the same write function, the check goes in that function, and the function is private when only its own class calls it. 
* **Display only is not security**: a `lift:authz` inside a component template, a disabled input and a flag passed to Elm or JavaScript decide what the user sees and never authorize. A `lift:authz` placed around a `data-lift` element prevents the snippet from running, so it counts as a check at construction.
* **Write right of the matching REST endpoint**: the handler checks the same right as the API endpoint that does the same write. `AuthorizedAjax.WriteRight` (`AuthorizationType & ActionType.Write`) makes the compiler refuse a read right. 
* **Favour Write over Edit right**: new checks do not use `Edit` rights, which are being dropped in favour of read and write only.
* **Write flags computed on the server**: an Elm application initialized by a Lift snippet gets its `hasWriteRights` flag from `CurrentUser.checkRights` on that same right, instead of a `<lift:authz>` script setting a global variable. [ADR 28702](28702-elm-init-authz.md) remains the target for new applications: Elm initialized without Lift, authorization from the REST API responses.

## Consequences

* `AuthorizedAjax.ifAllowed(right)(xml)` builds the handlers only when the right is granted; `AuthorizedAjax.guard(right)(action)` runs the action only when it is granted, otherwise logs the refusal and displays an error notification. Since the callback runs with the render-time user, both checks give the same answer for a given handler.
* `ModificationValidationPopup.onSubmit` is called by its button and directly by `DirectiveEditForm` when there is no warning to show, so it carries the guard.
* A refused call writes nothing and produces no event log. It logs a warning on `application.authentication` with the user and the missing right, and the user gets an error notification.
* The agent schedule of a node now requires `node_write` (the template checked `administration_write`), the global compliance mode `administration_write` (it checked `node_write`), and enabling or disabling a technique from the directive page `technique_write`, as in the API.
* Nothing enforces the rule mechanically: a new handler can still be written without a check, and review is the only safeguard.
