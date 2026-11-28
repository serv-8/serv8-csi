# Serv8:CSI - Detailed Design Document

> Audience: maintainers and reviewers modifying Continual Service Improvement.
> For the vertical context read `../DESIGN.md`; for business functionality read
> `BUSINESS.md`.

## 1. Scope & Context

Serv8:CSI owns the improvement register and the weekly optimisation analysis of
human-resolved tickets that proposes the next automation candidate.

**Owns:** `csi` schema - `improvement_entries`, `optimisation_findings`,
`finding_evidence`, `outbox`, `audit_journal`.

**Does not own:** the ticket history it analyses (`serv8:ticket`, read through
the public API), the runbook or agent skill it drafts (written into
`sentin8-ai` or `sentin8-func` through their APIs), the process owner record it
references (`serv8:agent`).

### System context

```mermaid
graph TD
    subgraph s8["serv8"]
        CSI["Serv8:CSI"]
        TKT["Serv8:Ticket"]
        CHG["Serv8:Change"]
        OPS["Serv8:Ops"]
        AGT["Serv8:Agent"]
    end
    subgraph plat["platform"]
        AI["Sentin8:AI"]
        FUNC["Sentin8:Func"]
        BUS["Sentin8:Bus"]
        CRON["Sentin8:Cron"]
        BFF["Sentin8:BFF"]
        SYS["Sentin8:Sys"]
    end
    LEAD["Improvement lead ·<br/>process owner"]

    LEAD -->|"user token via BFF"| BFF
    BFF --> CSI
    AI -->|"M2M: draft runbook/skill"| CSI
    CSI -->|"public API: human-resolved tickets"| TKT
    CSI -->|"public API: change outcomes"| CHG
    CRON -->|"weekly optimisation scan"| AI
    BUS -->|"incident closed, change completed,<br/>report published"| CSI
    CSI -->|"outbox -> produce"| BUS
    CSI -->|"draft skill"| FUNC
    CSI -->|"POST /v1/audit"| SYS
```

### Container view

```mermaid
graph TD
    subgraph api["API layer"]
        A1["/v1/improvements"]
        A2["/v1/findings"]
        A3["/v1/findings/{id}/draft"]
        A4["/v1/internal/scan"]
        A5["/v1/admin/*"]
    end
    subgraph dom["Domain layer"]
        D1["register guard<br/>(owner + benefit required)"]
        D2["ROI tracking"]
        D3["repetition analysis"]
        D4["draft artefact generation"]
    end
    subgraph store["Storage"]
        DB[("csi schema")]
        OB["csi.outbox"]
        AJ["csi.audit_journal"]
    end
    subgraph workers["Workers"]
        SCN["weekly scan job"]
        EVT["ticket/change consumer"]
        REL["outbox relay"]
        AU["audit pusher"]
    end
    A1 & A2 & A3 & A4 & A5 --> D1 & D2 & D3 & D4
    D1 & D2 & D3 & D4 --> DB
    D1 --> OB
    D3 --> OB
    SCN --> DB
    EVT --> DB
    REL --> OB
    AU --> AJ
```

## 2. Runtime Architecture

### Weekly optimisation scan

```mermaid
sequenceDiagram
    autonumber
    participant CRON as Sentin8:Cron
    participant CSI as Serv8:CSI
    participant TKT as Serv8:Ticket
    participant AI as Sentin8:AI
    participant AGT as Serv8:Agent
    participant DB as csi schema
    participant BUS as Sentin8:Bus

    CRON->>CSI: POST /v1/internal/scan (weekly)
    CSI->>TKT: M2M GET /v1/incidents?closed_by=human&window=7d
    TKT-->>CSI: human-resolved tickets
    CSI->>CSI: normalise + group by action signature
    loop groups above repetition threshold
        CSI->>AI: ai_infer classify whether mechanical
        AI->>AGT: gate evaluate {risk_class: draft_only}
        AGT-->>AI: allow (draft)
        AI-->>CSI: {mechanical: bool, proposed_skill}
        alt mechanical
            CSI->>DB: INSERT optimisation_findings
            CSI->>DB: INSERT finding_evidence
            CSI->>BUS: outbox serv8:csi:optimisation:found
        end
    end
```

### Improvement lifecycle

```mermaid
stateDiagram-v2
    [*] --> proposed
    proposed --> accepted: improvement lead accepts (owner + benefit set)
    proposed --> rejected: not pursued
    accepted --> in_progress: work started
    in_progress --> completed: delivered and measured
    in_progress --> abandoned: dropped with reason
    completed --> [*]
    rejected --> [*]
    abandoned --> [*]
```

## 3. Data Model

```mermaid
erDiagram
    IMPROVEMENT_ENTRIES ||--o{ FINDING_EVIDENCE : "supported by"
    OPTIMISATION_FINDINGS ||--o{ FINDING_EVIDENCE : "supported by"
    OPTIMISATION_FINDINGS }o--o| IMPROVEMENT_ENTRIES : "promoted to"

    IMPROVEMENT_ENTRIES {
        uuid id PK
        text title
        text state "proposed|accepted|in_progress|completed|rejected|abandoned"
        text owner_sub
        uuid process_id
        text expected_benefit
        numeric expected_roi
        numeric realised_roi
        text source "manual|optimisation"
        uuid finding_id FK
        uuid env_id
    }
    OPTIMISATION_FINDINGS {
        uuid id PK
        text signature
        int occurrence_count
        boolean mechanical
        text proposed_skill_ref
        text state "new|promoted|dismissed"
        uuid env_id
    }
    FINDING_EVIDENCE {
        uuid id PK
        uuid finding_id FK
        uuid improvement_id FK
        text kind "ticket_cluster|metric|model_rationale"
        jsonb payload
        uuid env_id
    }
```

| Table | RLS | Notes |
|---|---|---|
| `improvement_entries` | env-scoped | `owner_sub` and `expected_benefit` are non-nullable; the guard is also enforced at write |
| `optimisation_findings` | env-scoped | `signature` is a stable hash of the action pattern, so the same pattern does not produce a new finding weekly |
| `finding_evidence` | env-scoped | Bounded payload; ticket bodies are summarised, not stored in full |

## 4. API Surface

| Method | Path | Audience | Authorization | Emits |
|---|---|---|---|---|
| GET | `/v1/improvements` / `/{id}` | user | `serv8:csi:improvement:read` | - |
| POST | `/v1/improvements` | improvement lead | `serv8:csi:improvement:write` | `improvement:registered` |
| POST | `/v1/improvements/{id}/accept` | improvement lead | `serv8:csi:improvement:write` | - |
| POST | `/v1/improvements/{id}/complete` | improvement lead | `serv8:csi:improvement:write` | `improvement:completed` |
| GET | `/v1/findings` | user | `serv8:csi:finding:read` | - |
| POST | `/v1/findings/{id}/promote` | improvement lead | `serv8:csi:finding:promote` | `improvement:registered` |
| POST | `/v1/findings/{id}/draft` | M2M (optimisation agent) | `serv8:csi:finding:draft` | - |
| POST | `/v1/internal/scan` | Cron | `serv8:csi:internal:scan` | `optimisation:found` |
| GET | `/v1/admin/ui/{page}` | Dash | `serv8:csi:admin:ui:read` | - |

## 5. Cross-Cutting Concerns

- **Register discipline.** An improvement entry without an owner and an expected
  benefit is refused at the API boundary, so the register never accumulates
  orphan ideas. This is a stated business invariant.
- **Analysis reads, never writes.** The scan reads tickets through the ticket
  service's public API. It does not touch the ticket schema and it does not
  modify any ticket.
- **Drafting, not deploying.** A proposed skill is drafted into `sentin8-func` or
  `sentin8-ai` as a draft artefact; it is not activated. Activation is the
  agent-promotion path owned by `serv8:agent`.
- **Evidence minimisation.** Evidence payloads carry signatures and counts, not
  full ticket text, keeping personal data out of the improvement register.
- **Audit.** Register acceptance, completion, and finding promotion are audited.

## 6. Failure Modes & Recovery

```mermaid
flowchart TD
    A["weekly scan"] --> B{"ticket API available?"}
    B -->|no| C["scan skipped, recorded;<br/>next week recomputes"]
    B -->|yes| D["group by signature"]
    D --> E{"model available?"}
    E -->|no| F["mechanical=false for all<br/>no findings; scan recorded as degraded"]
    E -->|yes| G["findings"]
    G --> H{"signature already exists?"}
    H -->|yes| I["update occurrence_count<br/>no duplicate finding"]
    H -->|no| J["new finding + event"]
```

- **Model unavailable.** The scan records a degraded run and produces no
  findings; it never marks everything mechanical.
- **Duplicate signatures.** Re-occurrence updates the existing finding's count,
  which is what makes the finding's ranking meaningful over time.
- **Promotion of a dismissed finding.** A dismissed signature stays dismissed;
  the scan records the new occurrences against it without re-proposing.

## 7. Concurrency & Performance Model

- Capped pool of 3.
- One scan at a time (single-flight on the period).
- `optimisation_findings.signature` unique per env.
- The ticket read is paginated with a bounded window; the scan is a batch job,
  not a request-path operation.

## 8. Invariants, Insecure-Defaults Rejected, Unsafe Rationale

1. An improvement entry requires a named owner and an expected benefit.
2. The scan never writes to another service's domain.
3. A drafted skill is a draft; activation is the promotion path in
   `serv8:agent`.
4. `signature` is unique per env; re-occurrence updates a counter.
5. Evidence stores summaries and counts, never full ticket bodies.
6. `realised_roi` is only set on `completed`.

No `unsafe`.

## 9. Testing Strategy

| Layer | Covers |
|---|---|
| Unit | Register guard, signature hashing, ROI state rules, promotion transitions |
| Integration | Scan single-flight, signature dedupe, RLS, degraded scan handling |
| Drift | Table parity; states match the design |
| E2E | Close human tickets, run a scan, promote a finding to an improvement, complete it with a realised ROI |

## 10. Open Questions

- How `realised_roi` is measured per improvement class; the platform does not
  collect the same metric for every class.
- Whether a proposed skill should be created directly in `sentin8-func` as a
  draft module or held here as an artefact until accepted.
- Ranking of findings when several share an occurrence count.
