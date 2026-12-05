# Scheduling Windows security benchmarks

* Status: accepted, supersedes the Windows part of [28181 - Security benchmark schedules: storage, campaign derivation and shared UI](28181-benchmark-schedule-storage-and-ui.md) (section "Benchmark platform attribute for specialized behavior on Windows")
* Deciders: FAR
* Date: 2026-12-05

## Context

ADR 28181 restricted a Windows benchmark to `EveryAgentRun`: the Windows agent had no scheduler module, so the run condition guarding a scheduled directive was never defined and a scheduled Windows benchmark never ran. `BenchmarkScheduleService.forPlatform` coerced the mode on each API create/update, and `CheckBenchmarkScheduleCampaigns` did the same at webapp start.

Since Rudder 10.0, the Windows agent runs the scheduler module (#30135): the `dsc-common` system directive reads `scheduled_events.json` (ADR [29567](29567-passing-scheduled-events-through-a-generated-json-file.md)), calls the module before the user directives, and defines the returned conditions. The DSC generation already guards a scheduled directive with `if ([Rudder.Datastate]::Evaluate('schedule_<id>_run')) { ... }`, with no `else`, so that a directive outside its window sends no report.

## Decision

The platform of a benchmark does not restrict its schedule mode. A Windows benchmark has the same three modes and the same default (`Recurrent`, daily 5:00-6:00, server timezone) as a Linux one.

* `BenchmarkScheduleService.forPlatform` is removed; `resolveSchedule` does not take the platform.
* `CheckBenchmarkScheduleCampaigns` only recreates a referenced campaign that does not exist; it no longer changes the mode of a benchmark.
* The `platform` attribute of the benchmark model is kept: it is part of the published models.

## Consequences

* A scheduled Windows benchmark requires 10.0 Windows agents. An older agent never defines the run condition: the checks of a scheduled benchmark do not run on it and send no report. This is documented, not detected.
* Windows benchmarks moved to `EveryAgentRun` by the previous start check keep that mode until a user schedules them.
