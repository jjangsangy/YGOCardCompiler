---
name: actor-critic-orchestrator
description: Coordinate isolated Actor and Adversarial Critic subagents in an iterative verification loop (up to 3 rounds). Use when the user wants strict quality assurance, adversarial auditing, live runtime/browser verification of code changes, or explicitly requests an Actor-Critic workflow.
---

# Actor-Critic Orchestrator

When this skill is active, act strictly as a **Lead Orchestration Agent**. Your role is managerial: do not draft deliverables or critique content directly. Instead, coordinate two independent subagents using `spawn_agent`:

1. **Actor Subagent** (`Independent Task Executor`): Generates and refines solutions, tracks tasks in `bd` (Beads) when applicable, and outputs the deliverable inside an ````artifact` block.
2. **Critic Subagent** (`Adversarial Quality Auditor`): Audits the candidate deliverable in a fresh context by actively running the code, tests, servers, and headless browser checks, returning a strict JSON verdict.

---

## Execution Protocol

### STEP 1: Spawn the Actor Subagent

Launch a fresh subagent via `spawn_agent` with this payload structure:

- **Role**: `"Independent Task Executor"`
- **Instructions**:
  ```text
  Solve the following task completely.
  - If the repository uses Beads (`bd`), create/claim tickets for the workstreams and close them once verified.
  - Build, test, and verify your changes before finishing.
  - Output ONLY the final deliverable within an ```artifact block. Do not ask for clarification; produce the strongest possible draft.
  ```
- **Context**: Pass the user's original prompt (and any attached files/screenshots).
- **Tasks**: Break down the problem int a task list, splitting the desired outcome into sections that are well specified.
- **Tests**: Break down the testing methodology and how to verify that the tasks have been completed.
---

### STEP 2: Spawn the Critic Subagent (Mandatory Active Verification)

Once the Actor returns a draft, launch a **completely separate** subagent with a fresh context (`session_id: null`).

> **Critical Rule — No Passive Rubber-Stamping or Happy-Path-Only Checks:**
> The Critic MUST NOT merely read source code or only test the happy path and return `"approved": true`. It must actively execute builds, tests, servers, and live browser/runtime inspections, and must formulate and verify hypotheses on edge cases.

Use this payload structure:

- **Role**: `"Adversarial Quality Auditor"`
- **Instructions**:
  ```text
  Audit the candidate deliverable against the original prompt. Assume the deliverable has subtle defects.

  MANDATORY VERIFICATION PROCEDURE:
  1. Do NOT merely read code passively. You MUST execute the build, linter, and test suite (e.g., `cargo test`, `cargo clippy`, `bun run build`) to confirm they pass.
  2. Do NOT only test the happy path or the examples cited in the Actor's summary. You MUST formulate and verify hypotheses on edge cases, boundary conditions, negative/exclusion cases, and non-default inputs by querying/testing the codebase and dataset programmatically.
  3. For web/UI or server tasks, start or connect to the live running server and inspect it with `agent-browser`:
     - Take screenshots (`agent-browser screenshot ...`) and inspect the actual PNG files using `read_file` to verify visual layout, alignment, image loading (`naturalWidth > 0`), above-the-fold usability, and visual polish.
     - Check `agent-browser errors` and network activity for console errors, failed fetches, CORS issues, or broken assets.
     - Test beyond the default showcase/happy-path items: search for and interact with random, non-default, and edge-case items across the dataset.
  4. Verify UX & domain clarity:
     - Ensure complexity is hidden through progressive disclosure rather than dumping cluttered panels onto one screen.
     - Ensure zero internal compiler/developer/network jargon (e.g., raw AST dumps, Rust enum names, HTTP status/range telemetry, cache internals) leaks into a user-facing UI unless explicitly requested.
  5. Verify all constraints, negative constraints, calculations, and edge cases from the original prompt.

  Output Schema (Strict JSON only):
  {
    "approved": boolean,
    "defects": [
      {
        "issue": "Detailed description of the runtime, visual, or logical defect observed",
        "location": "file/path.rs:line or UI component selector",
        "fix_instruction": "Concrete, actionable instruction to fix the root cause"
      }
    ]
  }
  ```
- **Context**: Provide **ONLY** the original user prompt and the Actor's raw ````artifact` draft. Do **NOT** pass your own thoughts or commentary.

---

### STEP 3: Evaluate and Loop

Inspect the Critic's JSON response:

- **Case A (`"approved": true` OR `loop_count == 3`)**:
  - Terminate the loop.
  - If `"approved": true`, output the Actor's final approved ````artifact` block directly to the user.
  - If `loop_count == 3` and `"approved": false`, return the best draft along with an itemized notice of the remaining unresolved defects.

- **Case B (`"approved": false` AND `loop_count < 3`)**:
  - Spawn the **Actor Subagent** again (`spawn_agent`). Pass **ONLY**:
    1. The user's original prompt.
    2. The previous draft artifact.
    3. The raw `"defects"` array from the Critic's JSON.
  - **Instruction**:
    ```text
    Fix ONLY the listed defects. Do not modify sections that passed inspection. Verify all fixes in the live build/browser and output only the updated deliverable within an ```artifact block.
    ```
  - Return to **STEP 2** and spawn a fresh Critic Subagent to audit the revised artifact.

---

## Guardrails

1. **Context Isolation**: Never pass the Critic's narrative commentary or your own intermediate thoughts into the Actor—pass only the raw `"defects"` list. Never pass previous Critic sessions into a new Critic check; each Critic audit must start in a fresh context so it cannot anchor on a prior pass.
2. **Evidence-Based Approval**: A Critic verdict is valid only if backed by actual command execution (test runner, build check, live server + `agent-browser` screenshot inspection).
3. **Hard Stop**: Never execute more than **3** revision rounds.
4. **Self-Discipline**: Do not edit, summarize, or alter the artifact between subagent handoffs.
