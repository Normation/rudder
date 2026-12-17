# Scheduled directive compliance records the occurrence it refers to

* Status: proposed (written for implementation review)
* Deciders: FAR
* Date: 2026-12-17

## Context

Users need to know when the last execution of a scheduled feature started, whatever triggered it: a recurrent occurrence of its schedule or an on-demand run (first consumer: the security benchmark header, #30417). Compliance already records when its data was collected (`DirectiveStatusReport.agentRunTime`, ADR [28181 compliance](28181-compliance-for-scheduled-directives.md)), not the occurrence window that run belonged to.

The two kinds of occurrences differ in origin and lifecycle:

| aspect | recurrent occurrence | on-demand occurrence |
|---|---|---|
| origin | derived from the schedule recurrence | a "run now" request |
| event id sent to agents | derived from schedule id + window start (`DirectiveScheduleEvents.eventId`) | random, stored (`DirectiveScheduleOneShot.eventId`) |
| storage | none; the campaign engine keeps one campaign event per occurrence | in the campaign details until it expires, then pruned |
| schedule disabled | none | emitted |
| recomputable afterwards | while the recurrence is unchanged | no, once pruned |

Neither kind can be rebuilt reliably after the fact on the schedule side. Compliance computation is the one place where both kinds are known together and exactly: node expected reports carry the schedule as generated for the node configuration the agent ran (`JsonDirectiveSchedule`: recurrence `s`, horizon `d`, on-demand windows `os`).

## Decision

### Occurrence model

`ScheduleOccurrence(eventId, kind, window)` in `com.normation.rudder.schedule`, with `ScheduleOccurrenceKind` an enumeratum ADT (`recurrent`, `on-demand`) since it is serialized. The kind is serialized with its enumeratum entry name. The event id is the one sent to agents: `DirectiveScheduleEvents.eventId(scheduleId, window)` for a recurrent occurrence, the stored id for an on-demand one.

`ScheduleOccurrences.at(scheduleId, schedule, recurrentWindows, t)` is the single function that answers, for a run time `t`:

* **current**: the occurrence containing `t`. An on-demand occurrence wins over a recurrent one covering the same instant (same precedence as the "run now" deduplication and the benchmark execution window);
* **last closed**: the most recent occurrence closed at `t`, of either kind. A recurrent one counts only if its event was generated (start before the horizon `d`).

Recurrent windows exist only when the schedule is enabled. A current recurrent window counts whether or not its event was generated, which keeps rule 5 of the 28181 decision table unchanged.

`ScheduleOccurrences.next(scheduleId, schedule, t)` gives the first occurrence starting after `t`, with the same precedence. Together with `at`, it is the only place that merges the two kinds: consumers displaying the current or next window (the security benchmark execution window) use them instead of their own merge.

### Compliance

`DirectiveStatusReport` gains `occurrence: Option[ScheduleOccurrence]`: the occurrence its status refers to. Values per rule of the 28181 decision table:

| situation | `agentRunTime` | `occurrence` |
|---|---|---|
| rule 1, reports in the run | run time | current occurrence at the run time, none if the run is outside every window (agent ignoring schedules) |
| keep previous compliance | previous | previous |
| pending | none | none |
| rule 10, missing | none | the last closed occurrence, the one that went by without execution |

`DirectiveStatusReport.merge` keeps the occurrence with the most recent window start, consistently with `agentRunTime` (most recent wins). Directives without schedule have no occurrence.

`agentRunTime` and `occurrence` are mandatory parameters of `DirectiveStatusReport`; the default only exists on the JSON type, for data serialized before.

`DirectiveStatusReport.lastUpdate(ruleRunTime)` is the single definition of when the data of a status was collected: `agentRunTime`, else the rule run time, only when the status holds results. A status made only of pending, missing or no-answer values never gets a run time. Before this decision, a kept `missing` status got the rule run time of the previous run as `agentRunTime`, so it looked like a fresh result.

Serialization in `nodelastcompliance`: field `occ` of the directive status, `{"id": <event id>, "k": "recurrent" | "on-demand", "s": <start>, "e": <end>}`, omitted when absent. Compliance stored before this decision has no `occ` and gets one at the next run reporting in a window, or at the next missed window.

### Upgrade and stored compliance

Stored compliance (`nodelastcompliance`, one JSON document per node) needs no migration: `occ` is an additive field. A directive status without `occ` means "no schedule information": the occurrence is unknown, never inferred. Inferring it from `art` and the recurrence would be a guess: the recurrence may have changed, and expired on-demand windows are pruned.

| stored status | after upgrade |
|---|---|
| before 9.2: no `art`, no `occ` | decided as before; with results, dated by the rule run (`lastUpdate`), then kept with that date; no occurrence |
| 9.2: `art`, no `occ` | decided as before; kept with its `art`; no occurrence |
| 9.2: kept `missing` with an `art` | `art` ignored, since a status without results has no date (`lastUpdate`); missing again with the missed occurrence at the next run |
| any, `occ` unreadable (malformed, kind unknown to this version) | read as without `occ`; the rest of the document is read as stored |

A status gets its occurrence at the next run reporting in a window, or at the next missed window: within one recurrence period for a recurrent schedule, at the next on-demand run for a schedule that only runs on demand. Compliance decisions never read the occurrence, so none of these cases changes a compliance status.

An unreadable `occ` is read as absent instead of failing because one document that fails to parse fails the load of the compliance of every node (`JsonRaw.parseAllPar`). Older versions ignore `occ` (the JSON decoders accept unknown fields), so a downgrade reads the new documents.

Consumers state the unknown case: the security benchmark header counts the nodes with results and no occurrence. The reason is logged at start, once per schedule, after the stored compliance is loaded (`UnknownScheduleOccurrences`, logger `directive-schedule`, info level): stored compliance has no schedule id, so a directive counts when the current expected reports of the node give it a schedule. Logging at start and not on each read bounds the log to one line per schedule and per start until the statuses heal.

## Alternatives

* History of occurrences in the schedule campaign details (keep expired on-demand windows). Rejected: generic only if recurrent occurrences are stored too, which duplicates the campaign engine events and writes the campaign file (one git commit) at each occurrence of each schedule.
* On-demand runs as campaign events. Rejected: the engine runs one event chain per campaign (a terminal event bootstraps the next recurrent occurrence, so an on-demand event would fork a second chain), skips events of disabled campaigns (the "on demand only" mode), and has no field for the kind (schema change).

## Consequences

* The start date of the last execution is per node and per directive, for both kinds, in the same field; a consumer aggregates it over its nodes like `agentRunTime` (security benchmarks: oldest and newest).
* A "missing" status says which window was missed.
* Occurrence windows are computed for scheduled directives that report too, once per scheduled directive and per run (a few date computations in the schedule time zone); directives without schedule are not affected.
* The compliance REST API does not expose the occurrence yet.
