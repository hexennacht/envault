# envault

CLI and TUI tool for encrypted environment secret management with schema enforcement.

## Agent skills

### Issue tracker

Local markdown issue tracker under `.scratch/`. See `docs/agents/issue-tracker.md`.

### Domain docs

Single-context layout (`docs/SPEC.md`, `docs/adr/`). See `docs/agents/domain.md`.

## Rules

- Always do Formal Verification using Bend for:
  - Write laws for what ever task that need code changes and should never break
  - You should parallelize everything you want running fast

When using Bend:
- run `bend guide` to learn it
- use `LAWS.bend` to keep important rules
- run `bend PROOF.bend` before committing
- parallelize the code whenever possible

https://bend-lang.com/
