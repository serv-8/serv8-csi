# Serv8:CSI - Continual Service Improvement Service

**Website: [serv.sentin8.dev](https://serv.sentin8.dev/)** - the product pages, the design of record per service, and the security model.

## Summary

Serv8:CSI implements CSI. It holds the improvement register with owners and
expected return, and runs the weekly optimisation analysis over human-resolved
tickets that proposes the next automation candidate as a draft runbook or agent
skill.

## Motivation

Automation candidates are usually found by whoever happens to notice a pattern.
That is not a process. A weekly scan over human-resolved tickets makes repetition
measurable, ranks it by frequency, and produces a concrete draft that can be
promoted - which turns "we should automate more" into a ranked backlog with an
owner.

## Architecture & High-Level Design

```mermaid
graph TD
    TKT["Serv8:Ticket (human-resolved)"] -->|"weekly read"| SCAN["optimisation scan"]
    SCAN --> SIG["action signatures"]
    SIG -->|"repetition threshold"| AI["model classification"]
    AI --> FIND["optimisation finding"]
    FIND -->|"promotion decision"| REG["improvement entry<br/>owner + expected benefit"]
    REG --> DRAFT["draft runbook / agent skill"]
    DRAFT -->|"agent promotion path"| AGT["Serv8:Agent"]
```

## Key Traits and Data Structures

- `ImprovementEntry`: title, owner, expected benefit, expected and realised ROI,
  state.
- `OptimisationFinding`: an action signature, occurrence count, mechanical flag,
  proposed skill reference, state.
- `FindingEvidence`: bounded evidence - signatures and counts, not ticket bodies.

## Rationale, Trade-offs, and Alternatives

**Why the register rejects ownerless entries.** An improvement register without an
owner is a wish list. Refusing the write at the API boundary is the only version
that stays a plan.

**Why findings carry a signature.** Without a stable signature the weekly scan
produces the same candidate every week as a new item, and the register drowns. A
signature makes re-occurrence an increment on an existing finding, which is also
what makes ranking meaningful.

**Why the scan drafts rather than deploys.** A generated skill that activates
itself is an unreviewed code path in production. Drafting puts the artefact in
front of the promotion process that already governs agent capability.

## Internal Implementation & Invariants

- An improvement entry requires an owner and an expected benefit.
- The scan writes only its own schema.
- A drafted skill is a draft; activation goes through `serv8-agent`.
- Signature is unique per environment.
- Evidence carries summaries, not full ticket text.
- Realised ROI is set only on completion.

## Development

```bash
make build
make enroll
```

## Unresolved Questions / Future Designs

- How realised return is measured per improvement class.
- Whether a draft skill is created in Sentin8:Func directly or held as an artefact.
- Ranking when several findings share an occurrence count.
