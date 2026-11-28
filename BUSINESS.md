# Serv8:CSI - Business Requirements & Functionality

> Audience: product owners and business analysts. For architecture read
> `README.md`; for wire-level detail read `DESIGN.md`.

## 1. Business Purpose

Serv8:CSI turns improvement from an intention into a ranked, owned backlog.

- Repetitive manual work is found by analysis, not by memory.
- Every improvement has a named owner and an expected benefit before it is
  accepted.
- The weekly scan produces a concrete draft artefact, not a suggestion.
- Return on improvement is tracked against what was expected.

## 2. Business Scope (What the Service Provides)

| Capability | What the business gets |
|---|---|
| Improvement register | Entries with owner, expected benefit, expected and realised ROI, state |
| Optimisation scan | Weekly analysis of human-resolved tickets by action signature |
| Mechanical-work detection | Model classification of whether a repeated action can be automated |
| Draft artefacts | A draft runbook or agent skill produced from a finding |
| Promotion | A finding becomes an improvement entry through a decision |
| Evidence | Bounded evidence supporting each finding |

### What the service does NOT own (business boundary)

| Concern | Owner |
|---|---|
| Ticket history and resolution records | Serv8:Ticket |
| Model inference | Sentin8:AI |
| Agent capability and promotion | Serv8:Agent |
| WASM module execution | Sentin8:Func |

## 3. Business Capabilities

| Capability | Business rule |
|---|---|
| Register an improvement | An owner and an expected benefit are mandatory |
| Scan | Runs weekly over human-resolved tickets within a bounded window |
| Group | Actions are grouped by a stable signature, so recurrence increments rather than duplicates |
| Classify | Only mechanically repeatable work is proposed as automatable |
| Draft | A finding can produce a draft artefact for review |
| Promote | A finding becomes an improvement entry only through a decision |
| Measure | Realised ROI is recorded on completion |

## 4. Business Events (Outbound)

| Event | Fires when |
|---|---|
| `serv8:csi:improvement:registered` | An improvement entry is accepted |
| `serv8:csi:improvement:completed` | An improvement is delivered and measured |
| `serv8:csi:optimisation:found` | A new automatable pattern is found |

### Consumed

`serv8:ticket:incident:closed`, `serv8:change:change:completed`,
`sentin8:sys:service:updated`.

## 5. Business Rules & Invariants

1. An improvement entry requires an owner and an expected benefit.
2. The scan never writes another service's data.
3. A drafted artefact is a draft until promoted through the agent path.
4. A signature is unique per environment; recurrence increments the count.
5. Evidence holds summaries and counts, not ticket bodies.
6. Realised ROI is set only on completion.

## 6. Target-User Roles & Use Cases

| Role | Use case |
|---|---|
| Continual improvement lead | Review findings, promote the best, own the register |
| Process owner | Owns improvements for their process |
| Optimization agent | Run the weekly scan and draft artifacts |
| Executive | Review the improvement ROI trend |

## 7. KPIs / Success Criteria

| KPI | Target |
|---|---|
| Human-resolved tickets scanned weekly | 100 percent of the window |
| Findings promoted to improvements | Increasing trend |
| Register entries with an owner and expected benefit | 100 percent |
| Duplicate findings for the same pattern | Zero |
| Automation rate increase per quarter | Increasing trend |

## 8. Dependencies & Reliance on Other Services

| Dependency | Reliance | Degradation |
|---|---|---|
| Serv8:Ticket | Human-resolved ticket read | Scan skipped and recorded; next week recomputes |
| Sentin8:AI | Mechanical-work classification and drafting | No findings; scan recorded as degraded |
| Serv8:Agent | Promotion of a drafted skill into a capability | Drafts wait for promotion |
| Sentin8:Cron | Weekly schedule | Manual scan runs remain possible |

## 9. Acceptance Criteria

1. The weekly scan reads human-resolved tickets and groups them by signature.
2. A repeated pattern above threshold produces a finding.
3. Re-running the scan does not duplicate a finding.
4. A finding can be promoted into an improvement entry with an owner and benefit.
5. An improvement entry without an owner is refused.
6. A drafted artefact is not active until promoted.

## 10. Open Business Questions

- How to measure realised return per improvement class.
- Where a draft skill lives before acceptance.
- How to rank findings with equal counts.
