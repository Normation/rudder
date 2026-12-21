# Scheduled directive compliance records the occurrence it refers to

* Status: proposed (written for implementation review)
* Deciders: FAR
* Date: 2026-12-17
* Extends: [28181 compliance for scheduled directives](28181-compliance-for-scheduled-directives.md)

## Context

A scheduled directive runs once per occurrence of its schedule. An occurrence is a time window plus the event id sent to agents, of one of two kinds: recurrent, derived from the schedule recurrence, or on-demand, created by a "run now" request. Users need the start date of the last execution, whatever its kind (first consumer: the security benchmark header, #30417).

Compliance stores when the data of a scheduled directive was collected (the agent run time), not the occurrence that run belonged to, and the schedule side cannot rebuild it afterwards: an expired on-demand occurrence is deleted from the schedule, and a recurrent one can be recomputed only while the recurrence is unchanged. Compliance computation knows both kinds exactly, because the node expected reports carry the schedule as generated for the configuration the agent ran.

## Decision

Each directive status in compliance (`DirectiveStatusReport`) gets an optional occurrence: event id, kind, start, end. A directive without schedule has none.

| directive status after a run | occurrence |
|---|---|
| reports received | the occurrence containing the run time; none if the run is outside every window (an agent that ignores schedules) |
| no reports, previous compliance kept (a window is open, or the last one was honoured) | the previous one |
| pending | none |
| missing (a whole window went by without execution) | the missed occurrence: the last one closed before the run |

When an on-demand and a recurrent occurrence overlap, the on-demand one wins. A recurrent window past the generation horizon never had an event sent to agents, so it cannot be the missed occurrence. `ScheduleOccurrences` is the only code that merges the two kinds; compliance and the benchmark execution window both use it. Merging two statuses of the same directive keeps the occurrence with the most recent start, like the run time.

A status without results (pending, missing, no answer) has no collection date. Before this decision, a kept missing status was dated by the previous run and looked like a fresh result.

Storage: field `occ` of the directive status in `nodelastcompliance`, `{"id": <event id>, "k": "recurrent" | "on-demand", "s": <start>, "e": <end>}`, omitted when absent.

### Grace of a closed window (rule 9 of 28181)

Rule 9 compared the window start with the begin date of the current node configuration. Two consequences: an on-demand window starts at the request, before the configuration carrying its event, so it was never missing (pending forever without previous results, older results kept otherwise); and any change of the node configuration after a recurrent window start excused that window.

The node expected reports carry, per node, since when its configurations carry what the agent needs (`ScheduleSince`), each date being the begin date of the first configuration of the uninterrupted chain carrying:

* the directive in the rule, with the same schedule id and the same schedule enabled flag;
* the on-demand event, by event id.

Generation carries the dates over from the current configuration of the node and starts them at the generation time otherwise. Rule 9 gives grace to a recurrent window starting before the directive date, and to an on-demand window ending at or before the later of the directive and event dates.

Storage: fields `sd` (`[{"rid", "did", "s"}]`) and `so` (`{<event id>: <date>}`) of the node configuration in `nodeconfigurations`, omitted when empty.

## Upgrade

`occ` is an additive field: no migration, and older versions ignore it on downgrade. Compliance decisions never read the occurrence, so the upgrade changes no compliance status.

* **absent `occ`**: occurrence unknown, never inferred from the run date, since the recurrence may have changed and expired on-demand windows are gone. The status gets one at the next run in a window or the next missed window, so within one recurrence period, or at the next "run now" for a schedule that only runs on demand;
* **unreadable `occ`** (malformed, kind unknown to this version): read as absent, because one unparsable document fails the compliance load of every node;
* **display**: consumers show the unknown case (benchmark header: "run window unknown for N nodes"), and the cause is logged at start, once per schedule (logger `directive-schedule`);
* **configuration without `sd`/`so`**: carries everything since its own begin date, the former rule 9 date, so compliance does not change until the next generation of the node; that generation carries this date over.

## Alternatives

* **Keep expired occurrences in the schedule**: generic only if recurrent occurrences are stored too, which duplicates the campaign engine events and commits the campaign file to git at every occurrence of every schedule.
* **On-demand runs as campaign events**: the campaign engine runs one event chain per campaign, skips disabled campaigns (the "on demand only" mode), and has no field for the kind.

## Consequences

* The start of the last execution is available per node and per directive, for both kinds, in one field; consumers aggregate it over nodes like the run time (benchmarks: oldest and newest);
* a missing status names the window that was missed;
* a "run now" without results on a running node becomes missing when its window closes;
* generation reads the current expected reports of updated nodes with schedules (from the expected reports cache) to carry the dates over;
* each run computes the occurrence of each scheduled directive (a few date computations); unscheduled directives are unaffected;
* the compliance REST API does not expose the occurrence yet.
